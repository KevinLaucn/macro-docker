use crate::config::{
    validate_test_backend_url, APP_ID, APP_NAME, APP_VERSION, PROTOCOL_SCHEME,
};
use crate::mail_client::{
    compute_file_sha256_and_size, AuthenticatedMailTransport, MacroTestBackendClient,
};
use crate::outbox::{
    LocalDraft, OutboundDraftPayload, OutboxCoordinator, StagedAttachment,
};
use crate::storage::{AppPersistentState, IsolatedStorage};
use crate::win32_security::{register_custom_protocol_hkcu, windows_version_summary};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct IpcRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize)]
pub struct IpcResponse {
    pub id: String,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct AppController {
    pub storage: IsolatedStorage,
    pub state: Mutex<AppPersistentState>,
    pub webview_version: Mutex<String>,
    pub pending_oauth_state: Mutex<Option<String>>,
}

impl AppController {
    pub fn new(storage: IsolatedStorage, initial_state: AppPersistentState) -> Arc<Self> {
        Arc::new(Self {
            storage,
            state: Mutex::new(initial_state),
            webview_version: Mutex::new("检测中".to_string()),
            pending_oauth_state: Mutex::new(None),
        })
    }

    pub fn set_webview_version(&self, ver: String) {
        if let Ok(mut guard) = self.webview_version.lock() {
            *guard = ver;
        }
    }

    pub fn handle_raw_message(self: &Arc<Self>, raw_json: &str) -> String {
        let req: IpcRequest = match serde_json::from_str(raw_json) {
            Ok(r) => r,
            Err(e) => {
                return serde_json::to_string(&IpcResponse {
                    id: "invalid".to_string(),
                    ok: false,
                    result: None,
                    error: Some(format!("无效的 IPC 请求 JSON：{}", e)),
                })
                .unwrap_or_default();
            }
        };

        let id = req.id.clone();
        let resp = match self.dispatch(&req.method, &req.params) {
            Ok(val) => IpcResponse {
                id,
                ok: true,
                result: Some(val),
                error: None,
            },
            Err(err) => {
                self.storage
                    .append_diagnostic_log("WARN", &format!("IPC {} failed: {}", req.method, err));
                IpcResponse {
                    id,
                    ok: false,
                    result: None,
                    error: Some(err),
                }
            }
        };
        serde_json::to_string(&resp).unwrap_or_default()
    }

    pub fn handle_external_auth_callback(
        self: &Arc<Self>,
        session_code: &str,
        callback_state: Option<&str>,
    ) -> Result<Value, String> {
        if let Ok(guard) = self.pending_oauth_state.lock() {
            if let (Some(expected), Some(actual)) = (guard.as_deref(), callback_state) {
                if expected != actual {
                    return Err("安全拦截：浏览器回调 state 参数不匹配，已拒绝此次授权。".to_string());
                }
            }
        }
        let backend_url = self.current_backend_url()?;
        let client = MacroTestBackendClient::new(&backend_url)?;
        let session = client.redeem_session_code(session_code)?;
        self.storage.save_session(&session)?;
        Ok(json!({
            "signed_in": true,
            "email": session.email,
            "user_id": session.user_id,
        }))
    }

    fn dispatch(self: &Arc<Self>, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "bootstrap" => self.cmd_bootstrap(),
            "gate1_self_test" => self.cmd_gate1_self_test(params),
            "complete_onboarding" => self.cmd_complete_onboarding(params),
            "save_backend_url" => self.cmd_save_backend_url(params),
            "register_protocol" => self.cmd_register_protocol(),
            "start_browser_auth" => self.cmd_start_browser_auth(),
            "redeem_session_code" => {
                let code = params
                    .get("session_code")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.handle_external_auth_callback(code, None)
            }
            "login_password" => self.cmd_login_password(params),
            "logout" => {
                self.storage.clear_session()?;
                Ok(json!({ "signed_in": false }))
            }
            "sync_mailbox" => self.cmd_sync_mailbox(params),
            "load_thread" => self.cmd_load_thread(params),
            "select_inbox" => self.cmd_select_inbox(params),
            "list_drafts_and_outbox" => self.cmd_list_drafts_and_outbox(),
            "save_draft" => self.cmd_save_draft(params),
            "delete_draft" => {
                let id = params
                    .get("local_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                OutboxCoordinator::new(self.storage.clone()).delete_draft(id)?;
                Ok(json!({ "deleted": true }))
            }
            "stage_attachment_path" => self.cmd_stage_attachment_path(params),
            "pick_attachment_dialog" => self.cmd_pick_attachment_dialog(),
            "download_attachment" => self.cmd_download_attachment(params),
            "enqueue_and_send" => self.cmd_enqueue_and_send(params),
            "flush_outbox" => self.cmd_flush_outbox(),
            _ => Err(format!("未知的原生命令：{}", method)),
        }
    }

    fn cmd_bootstrap(&self) -> Result<Value, String> {
        let state = self.state.lock().map_err(|_| "状态锁异常")?.clone();
        let wv_ver = self
            .webview_version
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let session = self.storage.load_session().ok().flatten();
        let cache = self.storage.load_mail_cache().unwrap_or_default();
        let coord = OutboxCoordinator::new(self.storage.clone());

        Ok(json!({
            "app_name": APP_NAME,
            "app_id": APP_ID,
            "app_version": APP_VERSION,
            "protocol_scheme": PROTOCOL_SCHEME,
            "auto_update_enabled": false,
            "tls_strict_verification": true,
            "sandbox_enabled": true,
            "os_summary": windows_version_summary(),
            "webview2_version": wv_ver,
            "user_sid": self.storage.user_sid,
            "data_root": self.storage.user_root.to_string_lossy(),
            "webview_profile_dir": self.storage.webview_profile_dir.to_string_lossy(),
            "effective_acl_sddl": self.storage.effective_acl_sddl,
            "boot_count": state.boot_count,
            "gate1_probe_value": state.gate1_probe_value,
            "onboarding_completed": state.onboarding_completed,
            "backend_url": state.backend_url,
            "custom_protocol_registered": state.custom_protocol_registered,
            "selected_link_id": state.selected_link_id,
            "session": session.map(|s| json!({
                "email": s.email,
                "user_id": s.user_id,
            })),
            "cached_links": cache.links,
            "cached_threads": cache.threads_by_view,
            "drafts": coord.list_drafts().unwrap_or_default(),
            "outbox": coord.list_outbox().unwrap_or_default(),
        }))
    }

    fn cmd_gate1_self_test(&self, params: &Value) -> Result<Value, String> {
        let probe = params
            .get("probe_value")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(String::from)
            .unwrap_or_else(|| format!("WIN7-PROBE-{}", Uuid::new_v4()));

        let mut guard = self.state.lock().map_err(|_| "状态锁异常")?;
        guard.gate1_probe_value = probe.clone();
        self.storage.save_state(&guard)?;

        let reloaded = self.storage.load_state()?;
        if reloaded.gate1_probe_value != probe {
            return Err("本地原子持久化校验失败：读回内容与写入内容不一致。".to_string());
        }

        let report = json!({
            "gate": "Gate 1 - Win7 SP1 x64 Minimal Shell Verification",
            "app_name": APP_NAME,
            "app_id": APP_ID,
            "os_summary": windows_version_summary(),
            "webview2_version": self.webview_version.lock().map(|g| g.clone()).unwrap_or_default(),
            "user_sid": self.storage.user_sid,
            "isolated_data_dir": self.storage.user_root.to_string_lossy(),
            "effective_acl_sddl": self.storage.effective_acl_sddl,
            "ipc_roundtrip_ok": true,
            "persistence_write_read_ok": true,
            "persisted_probe_value": reloaded.gate1_probe_value,
            "boot_count": reloaded.boot_count,
            "auto_update_disabled": true,
            "tls_strict": true,
            "sandbox_enabled": true,
        });
        self.storage.write_json("gate1_verification_report.json", &report)?;
        Ok(report)
    }

    fn cmd_complete_onboarding(&self, params: &Value) -> Result<Value, String> {
        let mut guard = self.state.lock().map_err(|_| "状态锁异常")?;
        if let Some(raw_url) = params.get("backend_url").and_then(|v| v.as_str()) {
            if !raw_url.trim().is_empty() {
                guard.backend_url = validate_test_backend_url(raw_url)?;
            }
        }
        guard.onboarding_completed = true;
        self.storage.save_state(&guard)?;
        Ok(json!({
            "onboarding_completed": true,
            "backend_url": guard.backend_url,
        }))
    }

    fn cmd_save_backend_url(&self, params: &Value) -> Result<Value, String> {
        let raw_url = params
            .get("backend_url")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let normalized = validate_test_backend_url(raw_url)?;
        let client = MacroTestBackendClient::new(&normalized)?;
        let health = client.check_health().ok();

        let mut guard = self.state.lock().map_err(|_| "状态锁异常")?;
        guard.backend_url = normalized.clone();
        self.storage.save_state(&guard)?;
        Ok(json!({
            "backend_url": normalized,
            "health": health,
        }))
    }

    fn cmd_register_protocol(&self) -> Result<Value, String> {
        let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径：{}", e))?;
        register_custom_protocol_hkcu(&exe)?;
        let mut guard = self.state.lock().map_err(|_| "状态锁异常")?;
        guard.custom_protocol_registered = true;
        self.storage.save_state(&guard)?;
        Ok(json!({
            "registered_scheme": PROTOCOL_SCHEME,
        }))
    }

    fn cmd_start_browser_auth(self: &Arc<Self>) -> Result<Value, String> {
        let backend_url = self.current_backend_url()?;
        let state_nonce = Uuid::new_v4().to_string();
        if let Ok(mut guard) = self.pending_oauth_state.lock() {
            *guard = Some(state_nonce.clone());
        }

        // Bind a one-shot loopback listener on 127.0.0.1 so browser sign-in can return directly without touching macro://
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("启动本地授权回调端口失败：{}", e))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("获取本地回调端口失败：{}", e))?
            .port();
        let _ = listener.set_nonblocking(false);

        let callback_url = format!("http://127.0.0.1:{}/auth-callback", port);
        let login_url = format!(
            "{}/auth/login/sso?redirect_uri={}&state={}",
            backend_url,
            percent_encode(&callback_url),
            state_nonce
        );

        open_url_in_default_browser(&login_url)?;

        let ctrl = Arc::clone(self);
        std::thread::spawn(move || {
            let _ = accept_single_loopback_callback(listener, ctrl);
        });

        Ok(json!({
            "login_url": login_url,
            "loopback_callback": callback_url,
            "protocol_callback_hint": format!("{}://auth/callback?token=<SESSION_CODE>", PROTOCOL_SCHEME),
        }))
    }

    fn cmd_login_password(&self, params: &Value) -> Result<Value, String> {
        let email = params.get("email").and_then(|v| v.as_str()).unwrap_or("");
        let password = params.get("password").and_then(|v| v.as_str()).unwrap_or("");
        if email.trim().is_empty() || password.is_empty() {
            return Err("请输入测试账号邮箱和密码。".to_string());
        }
        let backend_url = self.current_backend_url()?;
        let client = MacroTestBackendClient::new(&backend_url)?;
        let session = client.login_password(email, password)?;
        self.storage.save_session(&session)?;
        Ok(json!({
            "signed_in": true,
            "email": session.email,
            "user_id": session.user_id,
        }))
    }

    fn cmd_sync_mailbox(&self, params: &Value) -> Result<Value, String> {
        let view = params
            .get("view")
            .and_then(|v| v.as_str())
            .unwrap_or("inbox");
        let cursor = params.get("cursor").and_then(|v| v.as_str());

        let (client, api_token) = match self.authenticated_client() {
            Ok(pair) => pair,
            Err(net_err) => {
                // Offline fallback: read from local encrypted/isolated cache
                let cache = self.storage.load_mail_cache()?;
                let items = cache
                    .threads_by_view
                    .get(view)
                    .cloned()
                    .unwrap_or_default();
                return Ok(json!({
                    "offline": true,
                    "offline_reason": net_err,
                    "links": cache.links,
                    "items": items,
                    "next_cursor": Value::Null,
                }));
            }
        };

        let selected_link = self
            .state
            .lock()
            .ok()
            .and_then(|s| s.selected_link_id.clone());

        match client.list_threads(&api_token, selected_link.as_deref(), view, 30, cursor) {
            Ok(page) => {
                let links = client.list_links(&api_token).unwrap_or_default();
                let items = page
                    .get("items")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut cache = self.storage.load_mail_cache().unwrap_or_default();
                if !links.is_empty() {
                    cache.links = links.clone();
                }
                if cursor.is_none() {
                    cache.threads_by_view.insert(view.to_string(), items.clone());
                }
                cache.updated_at_epoch_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                let _ = self.storage.save_mail_cache(&cache);

                // Opportunistically flush any queued outbound messages upon successful online sync
                let transport = AuthenticatedMailTransport {
                    client: &client,
                    api_token: &api_token,
                };
                let outbox = OutboxCoordinator::new(self.storage.clone())
                    .flush_pending(&transport)
                    .unwrap_or_default();

                Ok(json!({
                    "offline": false,
                    "links": cache.links,
                    "items": items,
                    "next_cursor": page.get("next_cursor").cloned().unwrap_or(Value::Null),
                    "outbox": outbox,
                }))
            }
            Err(err) => {
                let cache = self.storage.load_mail_cache()?;
                let items = cache
                    .threads_by_view
                    .get(view)
                    .cloned()
                    .unwrap_or_default();
                Ok(json!({
                    "offline": true,
                    "offline_reason": err,
                    "links": cache.links,
                    "items": items,
                    "next_cursor": Value::Null,
                }))
            }
        }
    }

    fn cmd_load_thread(&self, params: &Value) -> Result<Value, String> {
        let thread_id = params
            .get("thread_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "缺少会话 ID".to_string())?;

        let selected_link = self
            .state
            .lock()
            .ok()
            .and_then(|s| s.selected_link_id.clone());

        if let Ok((client, api_token)) = self.authenticated_client() {
            if let Ok(messages) =
                client.get_thread_messages_detailed(&api_token, selected_link.as_deref(), thread_id)
            {
                let mut cache = self.storage.load_mail_cache().unwrap_or_default();
                cache
                    .thread_messages
                    .insert(thread_id.to_string(), messages.clone());
                let _ = self.storage.save_mail_cache(&cache);
                return Ok(json!({
                    "offline": false,
                    "thread_id": thread_id,
                    "messages": messages,
                }));
            }
        }

        let cache = self.storage.load_mail_cache()?;
        if let Some(cached) = cache.thread_messages.get(thread_id) {
            return Ok(json!({
                "offline": true,
                "thread_id": thread_id,
                "messages": cached,
            }));
        }
        Err("当前处于离线状态，且本地尚未缓存该邮件正文。".to_string())
    }

    fn cmd_select_inbox(&self, params: &Value) -> Result<Value, String> {
        let link_id = params
            .get("link_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(String::from);
        let mut guard = self.state.lock().map_err(|_| "状态锁异常")?;
        guard.selected_link_id = link_id.clone();
        self.storage.save_state(&guard)?;
        Ok(json!({ "selected_link_id": link_id }))
    }

    fn cmd_list_drafts_and_outbox(&self) -> Result<Value, String> {
        let coord = OutboxCoordinator::new(self.storage.clone());
        Ok(json!({
            "drafts": coord.list_drafts()?,
            "outbox": coord.list_outbox()?,
        }))
    }

    fn cmd_save_draft(&self, params: &Value) -> Result<Value, String> {
        let draft: LocalDraft = parse_draft_from_params(params, self.current_link_id())?;
        let saved = OutboxCoordinator::new(self.storage.clone()).save_draft(draft)?;
        Ok(serde_json::to_value(saved).map_err(|e| e.to_string())?)
    }

    fn cmd_stage_attachment_path(&self, params: &Value) -> Result<Value, String> {
        let path_str = params
            .get("path")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "请选择有效的本地附件文件".to_string())?;
        stage_file_metadata(&PathBuf::from(path_str))
    }

    fn cmd_pick_attachment_dialog(&self) -> Result<Value, String> {
        let picked = pick_open_file_win32()?;
        match picked {
            Some(path) => stage_file_metadata(&path),
            None => Ok(json!({ "cancelled": true })),
        }
    }

    fn cmd_download_attachment(&self, params: &Value) -> Result<Value, String> {
        let attachment_id = params
            .get("attachment_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "缺少附件 ID".to_string())?;
        let suggested = params
            .get("filename")
            .and_then(|v| v.as_str())
            .unwrap_or("attachment.bin");

        let save_path = match params.get("save_path").and_then(|v| v.as_str()) {
            Some(explicit) if !explicit.is_empty() => PathBuf::from(explicit),
            _ => match pick_save_file_win32(suggested)? {
                Some(chosen) => chosen,
                None => return Ok(json!({ "cancelled": true })),
            },
        };

        let (client, api_token) = self.authenticated_client()?;
        let link_id = self.current_link_id();
        let written =
            client.download_attachment(&api_token, link_id.as_deref(), attachment_id, &save_path)?;
        Ok(json!({
            "saved_path": save_path.to_string_lossy(),
            "bytes": written,
        }))
    }

    fn cmd_enqueue_and_send(&self, params: &Value) -> Result<Value, String> {
        let draft = parse_draft_from_params(params, self.current_link_id())?;
        let coord = OutboxCoordinator::new(self.storage.clone());
        let queued_item = coord.enqueue_send(draft)?;

        if let Ok((client, api_token)) = self.authenticated_client() {
            let transport = AuthenticatedMailTransport {
                client: &client,
                api_token: &api_token,
            };
            let queue = coord.flush_pending(&transport)?;
            return Ok(json!({
                "queued": queued_item,
                "outbox": queue,
                "drafts": coord.list_drafts()?,
            }));
        }

        Ok(json!({
            "queued": queued_item,
            "offline_queued": true,
            "outbox": coord.list_outbox()?,
            "drafts": coord.list_drafts()?,
        }))
    }

    fn cmd_flush_outbox(&self) -> Result<Value, String> {
        let coord = OutboxCoordinator::new(self.storage.clone());
        let (client, api_token) = self.authenticated_client()?;
        let transport = AuthenticatedMailTransport {
            client: &client,
            api_token: &api_token,
        };
        let queue = coord.flush_pending(&transport)?;
        Ok(json!({
            "outbox": queue,
            "drafts": coord.list_drafts()?,
        }))
    }

    fn current_backend_url(&self) -> Result<String, String> {
        let url = self
            .state
            .lock()
            .map_err(|_| "状态锁异常")?
            .backend_url
            .clone();
        validate_test_backend_url(&url)
    }

    fn current_link_id(&self) -> Option<String> {
        self.state.lock().ok().and_then(|g| g.selected_link_id.clone())
    }

    fn authenticated_client(&self) -> Result<(MacroTestBackendClient, String), String> {
        let backend_url = self.current_backend_url()?;
        let client = MacroTestBackendClient::new(&backend_url)?;
        let session = self
            .storage
            .load_session()?
            .ok_or_else(|| "尚未登录测试账号，请先完成浏览器授权或测试账号登录。".to_string())?;

        match client.exchange_macro_api_token(&session) {
            Ok(tok) => Ok((client, tok)),
            Err(_) => {
                let refreshed = client.refresh_session(&session)?;
                self.storage.save_session(&refreshed)?;
                let tok = client.exchange_macro_api_token(&refreshed)?;
                Ok((client, tok))
            }
        }
    }
}

fn parse_draft_from_params(params: &Value, default_link_id: Option<String>) -> Result<LocalDraft, String> {
    let local_id = params
        .get("local_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let payload = OutboundDraftPayload {
        to: params.get("to").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        cc: params.get("cc").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        bcc: params.get("bcc").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        subject: params
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        body_text: params
            .get("body_text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        replying_to_id: params
            .get("replying_to_id")
            .and_then(|v| v.as_str())
            .map(String::from),
        thread_db_id: params
            .get("thread_db_id")
            .and_then(|v| v.as_str())
            .map(String::from),
    };
    let attachments: Vec<StagedAttachment> = params
        .get("attachments")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    Ok(LocalDraft {
        local_id,
        link_id: default_link_id,
        payload,
        attachments,
        updated_at_ms: 0,
    })
}

fn stage_file_metadata(path: &PathBuf) -> Result<Value, String> {
    let (sha256, size) = compute_file_sha256_and_size(path)?;
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment.bin")
        .to_string();
    let staged = StagedAttachment {
        upload_id: Uuid::new_v4().to_string(),
        file_name,
        local_path: path.to_string_lossy().into_owned(),
        size,
        sha256,
        remote_attachment_id: None,
        completed: false,
    };
    serde_json::to_value(staged).map_err(|e| e.to_string())
}

fn percent_encode(input: &str) -> String {
    let mut out = String::new();
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn accept_single_loopback_callback(listener: TcpListener, ctrl: Arc<AppController>) -> Result<(), String> {
    let (mut stream, _) = listener.accept().map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
    let req_line = String::from_utf8_lossy(&buf[..n])
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let path_part = req_line.split_whitespace().nth(1).unwrap_or("/");
    let full_url = format!("http://127.0.0.1{}", path_part);

    let mut token = None;
    let mut state = None;
    if let Ok(parsed) = url::Url::parse(&full_url) {
        for (k, v) in parsed.query_pairs() {
            if k == "token" || k == "session_code" || k == "code" {
                token = Some(v.into_owned());
            } else if k == "state" {
                state = Some(v.into_owned());
            }
        }
    }

    let html = if let Some(code) = token {
        match ctrl.handle_external_auth_callback(&code, state.as_deref()) {
            Ok(_) => "<html><head><meta charset='utf-8'><title>Macro Win7 Preview</title></head><body style='font-family:Microsoft YaHei,sans-serif;padding:40px;text-align:center'><h2>登录授权成功</h2><p>请返回 <b>Macro Win7 Preview</b> 客户端继续使用，您现在可以关闭此浏览器标签页。</p></body></html>",
            Err(_) => "<html><head><meta charset='utf-8'><title>Macro Win7 Preview</title></head><body style='font-family:Microsoft YaHei,sans-serif;padding:40px;text-align:center'><h2>登录兑换失败</h2><p>请返回客户端重试或手动粘贴一次性会话授权码。</p></body></html>",
        }
    } else {
        "<html><head><meta charset='utf-8'><title>Macro Win7 Preview</title></head><body style='font-family:Microsoft YaHei,sans-serif;padding:40px;text-align:center'><h2>未检测到授权参数</h2><p>请返回 Macro Win7 Preview 客户端查看提示。</p></body></html>"
    };

    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(response.as_bytes());
    Ok(())
}

#[cfg(target_os = "windows")]
fn open_url_in_default_browser(url: &str) -> Result<(), String> {
    use crate::win32_security::to_wide;
    use std::ptr;
    use winapi::um::shellapi::ShellExecuteW;
    use winapi::um::winuser::SW_SHOWNORMAL;

    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("仅允许在系统浏览器打开 HTTP/HTTPS 授权链接。".to_string());
    }
    unsafe {
        let op = to_wide("open");
        let target = to_wide(url);
        let res = ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as usize;
        if res <= 32 {
            return Err(format!("调用系统默认浏览器失败（返回码 {}）", res));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn open_url_in_default_browser(_url: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn pick_open_file_win32() -> Result<Option<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;
    use winapi::um::commdlg::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};

    unsafe {
        let mut file_buf = vec![0u16; 2048];
        let mut filter: Vec<u16> = "所有文件 (*.*)\0*.*\0\0".encode_utf16().collect();
        let mut title: Vec<u16> = "选择要添加的邮件附件\0".encode_utf16().collect();
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = ptr::null_mut();
        ofn.lpstrFilter = filter.as_mut_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = title.as_mut_ptr();
        ofn.Flags = OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;

        if GetOpenFileNameW(&mut ofn) == 0 {
            return Ok(None);
        }
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        Ok(Some(PathBuf::from(OsString::from_wide(&file_buf[..len]))))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_open_file_win32() -> Result<Option<PathBuf>, String> {
    Ok(None)
}

#[cfg(target_os = "windows")]
fn pick_save_file_win32(suggested_name: &str) -> Result<Option<PathBuf>, String> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;
    use winapi::um::commdlg::{GetSaveFileNameW, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW};

    unsafe {
        let mut file_buf = vec![0u16; 2048];
        for (i, unit) in suggested_name.encode_utf16().take(255).enumerate() {
            file_buf[i] = unit;
        }
        let mut filter: Vec<u16> = "所有文件 (*.*)\0*.*\0\0".encode_utf16().collect();
        let mut title: Vec<u16> = "保存邮件附件\0".encode_utf16().collect();
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = ptr::null_mut();
        ofn.lpstrFilter = filter.as_mut_ptr();
        ofn.lpstrFile = file_buf.as_mut_ptr();
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = title.as_mut_ptr();
        ofn.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;

        if GetSaveFileNameW(&mut ofn) == 0 {
            return Ok(None);
        }
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        Ok(Some(PathBuf::from(OsString::from_wide(&file_buf[..len]))))
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_save_file_win32(_suggested_name: &str) -> Result<Option<PathBuf>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webview2_host::assemble_shell_html;

    #[test]
    fn ipc_roundtrip_covers_bootstrap_gate1_isolation_and_offline_queue() {
        let html = assemble_shell_html();
        assert!(html.contains("Macro Win7 Preview"));
        assert!(html.contains("lang=\"zh-CN\""));

        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("MacroData-Win7");
        let sid = crate::win32_security::current_user_sid().unwrap();
        let store = IsolatedStorage::initialize_under_root(&base, &sid).unwrap();
        let state = store.record_boot_and_load_state().unwrap();
        let ctrl = AppController::new(store, state);
        ctrl.set_webview_version("109.0.1518.140".to_string());

        // 1. Bootstrap check
        let boot_raw = ctrl.handle_raw_message(r#"{"id":"1","method":"bootstrap","params":{}}"#);
        let boot_val: Value = serde_json::from_str(&boot_raw).unwrap();
        assert_eq!(boot_val["ok"], true);
        assert_eq!(boot_val["result"]["app_id"], "com.macro.app.win7.preview");
        assert_eq!(boot_val["result"]["auto_update_enabled"], false);

        // 2. Gate 1 self-test persistence roundtrip
        let g1_raw = ctrl.handle_raw_message(
            r#"{"id":"2","method":"gate1_self_test","params":{"probe_value":"中文持久化探针"}}"#,
        );
        let g1_val: Value = serde_json::from_str(&g1_raw).unwrap();
        assert_eq!(g1_val["ok"], true);
        assert_eq!(g1_val["result"]["persisted_probe_value"], "中文持久化探针");

        // 3. Reject production backend URL
        let prod_raw = ctrl.handle_raw_message(
            r#"{"id":"3","method":"complete_onboarding","params":{"backend_url":"https://macro.com"}}"#,
        );
        let prod_val: Value = serde_json::from_str(&prod_raw).unwrap();
        assert_eq!(prod_val["ok"], false);

        // 4. Offline draft & queue persistence
        let send_raw = ctrl.handle_raw_message(
            r#"{"id":"4","method":"enqueue_and_send","params":{"to":"tester@example.com","subject":"测试主题","body_text":"测试正文"}}"#,
        );
        let send_val: Value = serde_json::from_str(&send_raw).unwrap();
        assert_eq!(send_val["ok"], true);
        assert_eq!(send_val["result"]["offline_queued"], true);
    }
}
