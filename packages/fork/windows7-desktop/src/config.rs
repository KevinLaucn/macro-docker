use serde::{Deserialize, Serialize};
use url::Url;

pub const APP_NAME: &str = "Macro Win7 Preview";
pub const APP_ID: &str = "com.macro.app.win7.preview";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PROTOCOL_SCHEME: &str = "macro-win7-preview";
pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\com.macro.app.win7.preview.single_instance";
pub const WINDOW_CLASS_NAME: &str = "MacroWin7PreviewMainWindow";
pub const DATA_ROOT_WIN: &str = "D:\\MacroData-Win7";

/// Hosts reserved for production or existing deployments; the Win7 PoC must only connect to an isolated test backend.
const FORBIDDEN_PRODUCTION_HOSTS: &[&str] = &[
    "macro.com",
    "gateway.macro.com",
    "dev-gateway.macro.com",
    "auth.macro.com",
    "services.macro.com",
    "chat.chnprints.com",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthCallbackPayload {
    pub session_code: String,
    pub state: Option<String>,
}

/// Validates and normalizes the isolated test backend origin.
/// Rejects production domains and enforces HTTPS for non-loopback hosts.
pub fn validate_test_backend_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请输入独立测试后端地址（例如 https://mail-test.example.internal）。".to_string());
    }

    let parsed = Url::parse(trimmed)
        .map_err(|_| "测试后端地址格式无效，请输入完整的 URL（含 https://）。".to_string())?;

    let scheme = parsed.scheme();
    if scheme != "https" && scheme != "http" {
        return Err("仅支持 HTTPS 测试后端地址（本地回环测试可使用 HTTP）。".to_string());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "测试后端地址缺少主机名。".to_string())?
        .to_ascii_lowercase();

    for forbidden in FORBIDDEN_PRODUCTION_HOSTS {
        if host == *forbidden || host.ends_with(&format!(".{}", forbidden)) {
            return Err(format!(
                "安全拦截：域名 {} 属于生产或受保护环境。Macro Win7 Preview 仅允许连接独立测试环境，严禁连接生产后端或使用生产账号。",
                host
            ));
        }
    }

    let is_loopback = host == "localhost" || host == "127.0.0.1" || host == "::1";
    if scheme == "http" && !is_loopback {
        return Err(
            "安全拦截：远程测试后端必须启用 HTTPS（客户端强制开启 TLS 1.2/1.3 严格证书校验，禁止明文传输凭据）。"
                .to_string(),
        );
    }

    let mut normalized = format!("{}://{}", scheme, host);
    if let Some(port) = parsed.port() {
        normalized.push_str(&format!(":{}", port));
    }
    let path = parsed.path().trim_end_matches('/');
    if !path.is_empty() {
        normalized.push_str(path);
    }
    Ok(normalized)
}

/// Parses `macro-win7-preview://...` callback URLs while strictly rejecting `macro://` or other schemes.
pub fn parse_deep_link_callback(raw_arg: &str) -> Option<AuthCallbackPayload> {
    let trimmed = raw_arg.trim().trim_matches('"');
    let parsed = Url::parse(trimmed).ok()?;
    if !parsed.scheme().eq_ignore_ascii_case(PROTOCOL_SCHEME) {
        return None;
    }

    let mut token: Option<String> = None;
    let mut state: Option<String> = None;
    for (k, v) in parsed.query_pairs() {
        if (k == "token" || k == "session_code" || k == "code") && !v.trim().is_empty() {
            token = Some(v.trim().to_string());
        } else if k == "state" && !v.trim().is_empty() {
            state = Some(v.trim().to_string());
        }
    }

    token.map(|session_code| AuthCallbackPayload {
        session_code,
        state,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_production_domains_and_remote_http() {
        assert!(validate_test_backend_url("https://macro.com").is_err());
        assert!(validate_test_backend_url("https://gateway.macro.com").is_err());
        assert!(validate_test_backend_url("https://sub.macro.com").is_err());
        assert!(validate_test_backend_url("https://chat.chnprints.com").is_err());
        assert!(validate_test_backend_url("http://test-mail.internal.lan:8443").is_err());
    }

    #[test]
    fn accepts_https_isolated_test_backend_and_loopback_http() {
        assert_eq!(
            validate_test_backend_url("https://win7-test.example.org/").unwrap(),
            "https://win7-test.example.org"
        );
        assert_eq!(
            validate_test_backend_url("http://127.0.0.1:18080/").unwrap(),
            "http://127.0.0.1:18080"
        );
    }

    #[test]
    fn parses_isolated_protocol_and_ignores_legacy_macro_scheme() {
        assert_eq!(parse_deep_link_callback("macro:///welcome?token=abc123"), None);
        let parsed = parse_deep_link_callback(
            "\"macro-win7-preview://auth/callback?token=sess_987&state=st_1\"",
        )
        .unwrap();
        assert_eq!(parsed.session_code, "sess_987");
        assert_eq!(parsed.state.as_deref(), Some("st_1"));
    }
}
