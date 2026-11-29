use crate::config::validate_test_backend_url;
use crate::outbox::{
    DraftAttachmentReservation, MailTransport, OutboundDraftPayload, RemoteDraftHandle,
    TransportError,
};
use crate::storage::StoredAuthSession;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

const EMAIL_LINK_ID_HEADER: &str = "X-Email-Link-Id";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenPairResponse {
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroApiTokenResponse {
    pub macro_api_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserMeResponse {
    pub user_id: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

/// HTTPS client strictly using `rustls` (TLS 1.2/1.3 + Mozilla/WebPKI root certificates).
/// Never disables certificate or hostname validation.
#[derive(Clone)]
pub struct MacroTestBackendClient {
    base_url: String,
    agent: ureq::Agent,
}

impl MacroTestBackendClient {
    pub fn new(raw_base_url: &str) -> Result<Self, String> {
        let base_url = validate_test_backend_url(raw_base_url)?;
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .timeout_write(Duration::from_secs(30))
            .user_agent("MacroWin7Preview/0.1.0 (Windows NT 6.1; Win64; x64)")
            .build();
        Ok(Self { base_url, agent })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn check_health(&self) -> Result<String, String> {
        let url = format!("{}/_healthz", self.base_url);
        let resp = self
            .agent
            .get(&url)
            .call()
            .map_err(|e| format_ureq_error("测试后端健康检查", e))?;
        let text = resp.into_string().unwrap_or_else(|_| "ok".to_string());
        Ok(text.trim().to_string())
    }

    pub fn login_password(&self, email: &str, password: &str) -> Result<StoredAuthSession, String> {
        let url = format!("{}/auth/login/password", self.base_url);
        let resp = self
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .send_json(json!({
                "email": email.trim(),
                "password": password,
            }))
            .map_err(|e| format_ureq_error("账号密码登录", e))?;
        let tokens: TokenPairResponse = resp
            .into_json()
            .map_err(|e| format!("解析登录令牌失败：{}", e))?;
        self.build_session_from_tokens(tokens, Some(email.trim().to_string()))
    }

    pub fn redeem_session_code(&self, session_code: &str) -> Result<StoredAuthSession, String> {
        let code = session_code.trim();
        if code.is_empty() {
            return Err("授权会话码不能为空。".to_string());
        }
        let url = format!("{}/auth/session/login/{}", self.base_url, urlencoding_segment(code));
        let resp = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .call()
            .map_err(|e| format_ureq_error("浏览器授权码兑换", e))?;
        let tokens: TokenPairResponse = resp
            .into_json()
            .map_err(|e| format!("解析会话令牌失败：{}", e))?;
        self.build_session_from_tokens(tokens, None)
    }

    pub fn refresh_session(&self, current: &StoredAuthSession) -> Result<StoredAuthSession, String> {
        let url = format!("{}/auth/jwt/refresh", self.base_url);
        let resp = self
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", current.access_token))
            .set("x-macro-refresh-token", &current.refresh_token)
            .send_string("")
            .map_err(|e| format_ureq_error("刷新登录令牌", e))?;
        let tokens: TokenPairResponse = resp
            .into_json()
            .map_err(|e| format!("解析刷新令牌失败：{}", e))?;
        Ok(StoredAuthSession {
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            user_id: current.user_id.clone(),
            email: current.email.clone(),
        })
    }

    pub fn exchange_macro_api_token(&self, session: &StoredAuthSession) -> Result<String, String> {
        let url = format!("{}/auth/jwt/macro_api_token", self.base_url);
        let resp = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", session.access_token))
            .call()
            .map_err(|e| format_ureq_error("获取 API 访问令牌", e))?;
        let data: MacroApiTokenResponse = resp
            .into_json()
            .map_err(|e| format!("解析 API 访问令牌失败：{}", e))?;
        Ok(data.macro_api_token)
    }

    fn build_session_from_tokens(
        &self,
        tokens: TokenPairResponse,
        fallback_email: Option<String>,
    ) -> Result<StoredAuthSession, String> {
        let temp_session = StoredAuthSession {
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            user_id: String::new(),
            email: fallback_email.clone().unwrap_or_default(),
        };
        let api_token = self.exchange_macro_api_token(&temp_session)?;
        let me_url = format!("{}/auth/user/me", self.base_url);
        let me_resp = self
            .agent
            .get(&me_url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token))
            .call()
            .map_err(|e| format_ureq_error("查询当前账号信息", e))?;
        let me: UserMeResponse = me_resp
            .into_json()
            .map_err(|e| format!("解析账号信息失败：{}", e))?;

        let detected_email = self
            .list_links(&api_token)
            .ok()
            .and_then(|links| {
                links
                    .iter()
                    .find_map(|item| item.get("email_address").and_then(|v| v.as_str()).map(String::from))
            })
            .or(fallback_email)
            .unwrap_or_else(|| me.user_id.clone());

        Ok(StoredAuthSession {
            access_token: temp_session.access_token,
            refresh_token: temp_session.refresh_token,
            user_id: me.user_id,
            email: detected_email,
        })
    }

    pub fn list_links(&self, api_token: &str) -> Result<Vec<Value>, String> {
        let url = format!("{}/email/links", self.base_url);
        let resp = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token))
            .call()
            .map_err(|e| format_ureq_error("获取邮箱账号列表", e))?;
        let body: Value = resp
            .into_json()
            .map_err(|e| format!("解析邮箱列表失败：{}", e))?;
        Ok(body
            .get("links")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default())
    }

    pub fn list_threads(
        &self,
        api_token: &str,
        link_id: Option<&str>,
        view: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<Value, String> {
        let safe_view = if view.trim().is_empty() { "inbox" } else { view.trim() };
        let mut url = format!(
            "{}/email/threads/previews/cursor/{}?limit={}",
            self.base_url,
            urlencoding_segment(safe_view),
            limit.clamp(1, 100)
        );
        if let Some(cur) = cursor.filter(|c| !c.trim().is_empty()) {
            url.push_str(&format!("&cursor={}", urlencoding_segment(cur)));
        }
        let mut req = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .call()
            .map_err(|e| format_ureq_error("拉取邮件列表", e))?;
        resp.into_json().map_err(|e| format!("解析邮件列表失败：{}", e))
    }

    pub fn get_thread_messages_detailed(
        &self,
        api_token: &str,
        link_id: Option<&str>,
        thread_id: &str,
    ) -> Result<Vec<Value>, String> {
        let url = format!(
            "{}/email/threads/{}/messages?limit=50",
            self.base_url,
            urlencoding_segment(thread_id)
        );
        let mut req = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .call()
            .map_err(|e| format_ureq_error("读取会话消息列表", e))?;
        let parsed_list: Vec<Value> = resp
            .into_json()
            .map_err(|e| format!("解析会话消息失败：{}", e))?;

        let mut detailed = Vec::with_capacity(parsed_list.len());
        for item in parsed_list {
            if let Some(msg_id) = item.get("db_id").and_then(|v| v.as_str()) {
                if let Ok(full_msg) = self.get_single_message(api_token, link_id, msg_id) {
                    detailed.push(full_msg);
                    continue;
                }
            }
            detailed.push(item);
        }
        let _ = self.mark_thread_seen(api_token, link_id, thread_id);
        Ok(detailed)
    }

    pub fn get_single_message(
        &self,
        api_token: &str,
        link_id: Option<&str>,
        message_id: &str,
    ) -> Result<Value, String> {
        let url = format!(
            "{}/email/messages/{}",
            self.base_url,
            urlencoding_segment(message_id)
        );
        let mut req = self
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .call()
            .map_err(|e| format_ureq_error("读取单封邮件正文", e))?;
        resp.into_json().map_err(|e| format!("解析单封邮件失败：{}", e))
    }

    pub fn mark_thread_seen(
        &self,
        api_token: &str,
        link_id: Option<&str>,
        thread_id: &str,
    ) -> Result<(), String> {
        let url = format!(
            "{}/email/threads/{}/seen",
            self.base_url,
            urlencoding_segment(thread_id)
        );
        let mut req = self
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let _ = req.send_string("");
        Ok(())
    }

    pub fn download_attachment(
        &self,
        api_token: &str,
        link_id: Option<&str>,
        attachment_id: &str,
        dest_path: &Path,
    ) -> Result<u64, String> {
        let meta_url = format!(
            "{}/email/attachments/{}",
            self.base_url,
            urlencoding_segment(attachment_id)
        );
        let mut req = self
            .agent
            .get(&meta_url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .call()
            .map_err(|e| format_ureq_error("查询附件下载信息", e))?;
        let body: Value = resp
            .into_json()
            .map_err(|e| format!("解析附件元数据失败：{}", e))?;
        let att = body.get("attachment").unwrap_or(&body);

        if let Some(data_url) = att.get("data_url").and_then(|v| v.as_str()) {
            if let Some(b64_part) = data_url.split(',').nth(1) {
                let raw = STANDARD
                    .decode(b64_part.trim())
                    .or_else(|_| URL_SAFE_NO_PAD.decode(b64_part.trim()))
                    .map_err(|e| format!("解码内联附件内容失败：{}", e))?;
                crate::storage::atomic_write_bytes(dest_path, &raw)?;
                return Ok(raw.len() as u64);
            }
            if data_url.starts_with("https://") || data_url.starts_with("http://") {
                return self.stream_url_to_file(data_url, Some(api_token), dest_path);
            }
        }

        if let Some(sfs_id) = att.get("sfs_id").and_then(|v| v.as_str()) {
            let file_url = format!("{}/static-file/file/{}", self.base_url, urlencoding_segment(sfs_id));
            return self.stream_url_to_file(&file_url, Some(api_token), dest_path);
        }

        if let Some(ref_url) = att.get("reference_url").and_then(|v| v.as_str()) {
            return Err(format!("该附件为外部云引用链接，请在浏览器查看：{}", ref_url));
        }

        Err("服务端未返回可下载的附件内容地址。".to_string())
    }

    fn stream_url_to_file(
        &self,
        url: &str,
        bearer: Option<&str>,
        dest_path: &Path,
    ) -> Result<u64, String> {
        let mut req = self.agent.get(url);
        if let Some(tok) = bearer {
            req = req.set("Authorization", &format!("Bearer {}", tok));
        }
        let resp = req
            .call()
            .map_err(|e| format_ureq_error("下载附件文件流", e))?;
        let mut bytes = Vec::new();
        resp.into_reader()
            .take(100 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("读取附件数据流失败：{}", e))?;
        crate::storage::atomic_write_bytes(dest_path, &bytes)?;
        Ok(bytes.len() as u64)
    }
}

pub struct AuthenticatedMailTransport<'a> {
    pub client: &'a MacroTestBackendClient,
    pub api_token: &'a str,
}

impl<'a> MailTransport for AuthenticatedMailTransport<'a> {
    fn upsert_remote_draft(
        &self,
        link_id: Option<&str>,
        payload: &OutboundDraftPayload,
        existing_draft_id: Option<&str>,
        draft_generation: i32,
    ) -> Result<RemoteDraftHandle, TransportError> {
        let draft_json = build_api_draft_input(payload, existing_draft_id, draft_generation);
        let url = format!("{}/email/drafts", self.client.base_url());
        let mut req = self
            .client
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", self.api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .send_json(json!({ "draft": draft_json }))
            .map_err(classify_ureq_transport_error)?;
        let body: Value = resp
            .into_json()
            .map_err(|e| TransportError::Transient(format!("解析远端草稿响应失败：{}", e)))?;
        let draft_obj = body.get("draft").unwrap_or(&body);
        let db_id = draft_obj
            .get("db_id")
            .and_then(|v| v.as_str())
            .ok_or_else(|| TransportError::Transient("远端草稿未返回 db_id".to_string()))?
            .to_string();
        let next_gen = draft_obj
            .get("draft_generation")
            .and_then(|v| v.as_i64())
            .unwrap_or((draft_generation + 1) as i64) as i32;
        Ok(RemoteDraftHandle {
            draft_id: db_id,
            draft_generation: next_gen,
        })
    }

    fn reserve_draft_attachment(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
        draft_generation: i32,
        file_name: &str,
        size: u64,
        sha256_hex: &str,
        upload_id: &str,
    ) -> Result<DraftAttachmentReservation, TransportError> {
        let url = format!(
            "{}/email/drafts/{}/attachments?draft_generation={}",
            self.client.base_url(),
            urlencoding_segment(draft_id),
            draft_generation
        );
        let mut req = self
            .client
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", self.api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        let resp = req
            .send_json(json!({
                "file_name": file_name,
                "size": size as i32,
                "sha": sha256_hex,
                "upload_id": upload_id,
            }))
            .map_err(classify_ureq_transport_error)?;
        let body: Value = resp
            .into_json()
            .map_err(|e| TransportError::Transient(format!("解析附件预约响应失败：{}", e)))?;
        Ok(DraftAttachmentReservation {
            attachment_id: body
                .get("attachment_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| TransportError::Transient("缺少 attachment_id".to_string()))?
                .to_string(),
            upload_url: body
                .get("upload_url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| TransportError::Transient("缺少 upload_url".to_string()))?
                .to_string(),
            content_type: body
                .get("content_type")
                .and_then(|v| v.as_str())
                .unwrap_or("application/octet-stream")
                .to_string(),
        })
    }

    fn upload_attachment_bytes(
        &self,
        upload_url: &str,
        content_type: &str,
        local_path: &Path,
    ) -> Result<(), TransportError> {
        let bytes = fs::read(local_path).map_err(|e| {
            TransportError::Permanent(format!("读取本地附件 {} 失败：{}", local_path.display(), e))
        })?;
        let target_url = if upload_url.starts_with('/') {
            format!("{}{}", self.client.base_url(), upload_url)
        } else {
            upload_url.to_string()
        };
        self.client
            .agent
            .put(&target_url)
            .set("Content-Type", content_type)
            .send_bytes(&bytes)
            .map_err(classify_ureq_transport_error)?;
        Ok(())
    }

    fn complete_draft_attachment(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
        draft_generation: i32,
        attachment_id: &str,
    ) -> Result<(), TransportError> {
        let url = format!(
            "{}/email/drafts/{}/attachments/{}/complete?draft_generation={}",
            self.client.base_url(),
            urlencoding_segment(draft_id),
            urlencoding_segment(attachment_id),
            draft_generation
        );
        let mut req = self
            .client
            .agent
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        req.send_string("").map_err(classify_ureq_transport_error)?;
        Ok(())
    }

    fn check_draft_already_sent(
        &self,
        link_id: Option<&str>,
        draft_id: &str,
    ) -> Result<bool, TransportError> {
        let url = format!(
            "{}/email/messages/{}",
            self.client.base_url(),
            urlencoding_segment(draft_id)
        );
        let mut req = self
            .client
            .agent
            .get(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", self.api_token));
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        match req.call() {
            Ok(resp) => {
                let body: Value = resp
                    .into_json()
                    .map_err(|e| TransportError::Transient(e.to_string()))?;
                Ok(body.get("is_sent").and_then(|v| v.as_bool()).unwrap_or(false))
            }
            Err(ureq::Error::Status(404, _)) => Ok(false),
            Err(err) => Err(classify_ureq_transport_error(err)),
        }
    }

    fn send_message(
        &self,
        link_id: Option<&str>,
        payload: &OutboundDraftPayload,
        draft_id: Option<&str>,
        draft_generation: i32,
        client_send_id: &str,
    ) -> Result<String, TransportError> {
        let msg_json = build_api_draft_input(payload, draft_id, draft_generation);
        let url = format!("{}/email/messages", self.client.base_url());
        let mut req = self
            .client
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .set("Authorization", &format!("Bearer {}", self.api_token))
            .set("Idempotency-Key", client_send_id);
        if let Some(lid) = link_id.filter(|s| !s.is_empty()) {
            req = req.set(EMAIL_LINK_ID_HEADER, lid);
        }
        match req.send_json(json!({ "message": msg_json })) {
            Ok(resp) => {
                let body: Value = resp
                    .into_json()
                    .map_err(|e| TransportError::Transient(format!("解析发信响应失败：{}", e)))?;
                let remote_id = body
                    .get("message")
                    .and_then(|m| m.get("db_id"))
                    .and_then(|v| v.as_str())
                    .or_else(|| draft_id)
                    .unwrap_or(client_send_id)
                    .to_string();
                Ok(remote_id)
            }
            Err(ureq::Error::Status(code, resp)) => {
                let raw_err = resp.into_string().unwrap_or_default();
                if raw_err.contains("DRAFT_ALREADY_SENT") {
                    return Ok(draft_id.unwrap_or(client_send_id).to_string());
                }
                if (400..500).contains(&code) && code != 408 && code != 429 {
                    Err(TransportError::Permanent(format!(
                        "服务端拒绝发送 (HTTP {})：{}",
                        code,
                        extract_api_error_text(&raw_err)
                    )))
                } else {
                    Err(TransportError::Transient(format!(
                        "服务端暂时不可用 (HTTP {})：{}",
                        code,
                        extract_api_error_text(&raw_err)
                    )))
                }
            }
            Err(ureq::Error::Transport(tp)) => {
                Err(TransportError::Transient(format!("网络连接中断：{}", tp)))
            }
        }
    }
}

pub fn compute_file_sha256_and_size(path: &Path) -> Result<(String, u64), String> {
    let mut file = fs::File::open(path)
        .map_err(|e| format!("无法打开附件文件 {}：{}", path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buf = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取附件文件失败：{}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    let hex_digest = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect::<String>();
    Ok((hex_digest, total))
}

fn build_api_draft_input(
    payload: &OutboundDraftPayload,
    db_id: Option<&str>,
    draft_generation: i32,
) -> Value {
    let to_contacts = parse_recipient_list(&payload.to);
    let cc_contacts = parse_recipient_list(&payload.cc);
    let bcc_contacts = parse_recipient_list(&payload.bcc);
    let html_escaped = plain_text_to_safe_html(&payload.body_text);
    // OpenAPI contract: `body_html` must be URL_SAFE_NO_PAD base64 encoded.
    let encoded_html = URL_SAFE_NO_PAD.encode(html_escaped.as_bytes());

    let mut obj = json!({
        "subject": payload.subject,
        "body_text": payload.body_text,
        "body_html": encoded_html,
        "to": to_contacts,
        "cc": if cc_contacts.is_empty() { Value::Null } else { Value::Array(cc_contacts) },
        "bcc": if bcc_contacts.is_empty() { Value::Null } else { Value::Array(bcc_contacts) },
        "draft_generation": draft_generation,
    });
    if let Some(id) = db_id.filter(|s| !s.is_empty()) {
        obj["db_id"] = Value::String(id.to_string());
    }
    if let Some(rep) = payload.replying_to_id.as_deref().filter(|s| !s.is_empty()) {
        obj["replying_to_id"] = Value::String(rep.to_string());
    }
    if let Some(tid) = payload.thread_db_id.as_deref().filter(|s| !s.is_empty()) {
        obj["thread_db_id"] = Value::String(tid.to_string());
    }
    obj
}

fn parse_recipient_list(raw: &str) -> Vec<Value> {
    raw.split(|c| c == ',' || c == ';' || c == '，' || c == '；')
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(|entry| {
            if let (Some(lt), Some(gt)) = (entry.find('<'), entry.rfind('>')) {
                if lt < gt {
                    let name = entry[..lt].trim().trim_matches('"');
                    let email = entry[lt + 1..gt].trim();
                    return json!({
                        "email": email,
                        "name": if name.is_empty() { Value::Null } else { Value::String(name.to_string()) }
                    });
                }
            }
            json!({ "email": entry, "name": Value::Null })
        })
        .collect()
}

fn plain_text_to_safe_html(text: &str) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "<br>");
    format!("<div dir=\"auto\">{}</div>", escaped)
}

fn urlencoding_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

fn extract_api_error_text(raw: &str) -> String {
    if let Ok(val) = serde_json::from_str::<Value>(raw) {
        if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
            return msg.to_string();
        }
        if let Some(err) = val.get("error").and_then(|v| v.as_str()) {
            return err.to_string();
        }
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "未知服务端错误".to_string()
    } else {
        trimmed.chars().take(180).collect()
    }
}

fn format_ureq_error(action: &str, err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            format!("{}失败 (HTTP {})：{}", action, code, extract_api_error_text(&body))
        }
        ureq::Error::Transport(tp) => format!("{}失败（网络连接或 TLS 校验异常）：{}", action, tp),
    }
}

fn classify_ureq_transport_error(err: ureq::Error) -> TransportError {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let detail = format!("HTTP {}：{}", code, extract_api_error_text(&body));
            if (400..500).contains(&code) && code != 408 && code != 429 {
                TransportError::Permanent(detail)
            } else {
                TransportError::Transient(detail)
            }
        }
        ureq::Error::Transport(tp) => TransportError::Transient(format!("网络中断：{}", tp)),
    }
}
