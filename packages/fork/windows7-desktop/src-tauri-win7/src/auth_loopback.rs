use navigation_plugin::NavigatePayload;
use serde::Deserialize;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Listener, Manager, Runtime};
use url::Url;

pub const WIN7_SCHEME: &str = "macro-win7";
const REQUEST_PARAM: &str = "_macro_win7_request";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoopbackOpenPayload {
    url: String,
    request_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRouteTarget {
    pub path: String,
    pub query: String,
    pub fragment: Option<String>,
}

/// Rewrites `macro://...` callback parameters in an OAuth / Gmail-link URL to
/// `http://localhost:<port>/...`, which `authentication_service` (`sso.rs:88`)
/// natively allows without touching or hijacking a co-installed client's `macro://` registry key.
fn rewrite_macro_callback_to_loopback(
    raw_auth_url: &str,
    port: u16,
    request_id: &str,
) -> Result<(Url, Url), String> {
    let mut parsed = Url::parse(raw_auth_url).map_err(|e| format!("无效的登录授权 URL：{}", e))?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("登录授权地址必须使用 HTTPS".into());
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    let mut callback = None;
    {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (key, val) in pairs {
            if key == "original_url" || key == "redirect_uri" {
                let rewritten = macro_uri_to_localhost(&val, port)
                    .or_else(|| macro_uri_to_localhost(&percent_decode_str(&val), port));
                if let Some(mut rewritten) = rewritten {
                    if callback.is_some() {
                        return Err("登录授权地址包含多个回跳地址".into());
                    }
                    rewritten
                        .query_pairs_mut()
                        .append_pair(REQUEST_PARAM, request_id);
                    serializer.append_pair(&key, rewritten.as_str());
                    callback = Some(rewritten);
                    continue;
                }
            }
            serializer.append_pair(&key, &val);
        }
    }

    let callback = callback.ok_or_else(|| "登录授权地址缺少客户端回跳".to_string())?;
    Ok((parsed, callback))
}

fn macro_uri_to_localhost(macro_uri: &str, port: u16) -> Option<Url> {
    let parsed = Url::parse(macro_uri).ok()?;
    let is_tauri_origin = (parsed.scheme() == "http" || parsed.scheme() == "https")
        && parsed.host_str() == Some("tauri.localhost");
    if parsed.scheme() != "macro"
        && parsed.scheme() != WIN7_SCHEME
        && parsed.scheme() != "tauri"
        && !is_tauri_origin
    {
        return None;
    }
    let route = extract_route_from_custom_scheme(&parsed);
    let mut out = Url::parse(&format!("http://localhost:{port}{}", route.path)).ok()?;
    if !route.query.is_empty() {
        out.set_query(Some(&route.query));
    }
    out.set_fragment(route.fragment.as_deref());
    Some(out)
}

/// Converts either `macro-win7:///login?token=...` or `http://localhost:<port>/login?token=...`
/// into the exact `NavigatePayload` shape expected by the official `apps/web` SPA router.
pub fn extract_route_from_custom_scheme(url: &Url) -> ParsedRouteTarget {
    let host_seg = url.host_str().unwrap_or_default();
    let raw_path = url.path();
    let normalized_path =
        if !host_seg.is_empty() && host_seg != "localhost" && host_seg != "tauri.localhost" {
            if raw_path.is_empty() || raw_path == "/" {
                format!("/{}", host_seg)
            } else {
                format!("/{}{}", host_seg, raw_path)
            }
        } else if raw_path.is_empty() {
            "/".to_string()
        } else {
            raw_path.to_string()
        };

    ParsedRouteTarget {
        path: normalized_path,
        query: url.query().unwrap_or_default().to_string(),
        fragment: url.fragment().map(String::from),
    }
}

fn percent_decode_str(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((h << 4) | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("win7-compat")
        .js_init_script(include_str!("../../polyfills/win7-webview109-init.js").to_string())
        .setup(|app, _api| {
            // 1. Buffer launch argv if invoked via `macro-win7://...` and deliver deterministically
            //    as soon as the frontend router signals `flush_launch_deep_link` -> `win7://flush-launch-link`.
            let pending_launch_route = std::sync::Arc::new(std::sync::Mutex::new(
                std::env::args()
                    .nth(1)
                    .map(|a| a.trim().trim_matches('"').to_string())
                    .and_then(|s| Url::parse(&s).ok())
                    .filter(|u| u.scheme().eq_ignore_ascii_case(WIN7_SCHEME))
                    .map(|u| extract_route_from_custom_scheme(&u)),
            ));

            let flush_handle = app.clone();
            let flush_slot = std::sync::Arc::clone(&pending_launch_route);
            app.listen("win7://flush-launch-link", move |_event| {
                if let Ok(mut guard) = flush_slot.lock() {
                    if let Some(route) = guard.take() {
                        emit_route_to_main_window(&flush_handle, &route);
                    }
                }
            });

            // 2. Listen for OAuth / Email-Link external browser launches from the WebView
            let handle = app.clone();
            app.listen("win7://open-auth-loopback", move |event| {
                let Ok(payload) = serde_json::from_str::<LoopbackOpenPayload>(event.payload())
                else {
                    return;
                };
                if payload.request_id.len() != 36
                    || !payload
                        .request_id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() || b == b'-')
                {
                    return;
                }
                let app_for_thread = handle.clone();
                std::thread::spawn(move || {
                    let launch = launch_loopback_browser(&payload);
                    let _ = app_for_thread.emit(
                        &format!("win7://auth-launch-{}", payload.request_id),
                        launch.is_ok(),
                    );
                    if let Ok((listener, callback)) = launch {
                        receive_loopback_callback(
                            &app_for_thread,
                            listener,
                            &callback,
                            &payload.request_id,
                        );
                    }
                });
            });

            Ok(())
        })
        .build()
}

fn launch_loopback_browser(payload: &LoopbackOpenPayload) -> Result<(TcpListener, Url), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (launch_url, callback) =
        rewrite_macro_callback_to_loopback(&payload.url, port, &payload.request_id)?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    open_in_system_browser(launch_url.as_str())?;
    Ok((listener, callback))
}

fn receive_loopback_callback<R: Runtime>(
    app: &AppHandle<R>,
    listener: TcpListener,
    callback: &Url,
    request_id: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(_) => return,
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
        let mut request = String::new();
        let mut reader = BufReader::new(&stream).take(8192);
        let route = reader
            .read_line(&mut request)
            .ok()
            .and_then(|_| parse_loopback_request(&request, callback, request_id));
        let Some(route) = route else {
            let _ = stream.write_all(
                b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            continue;
        };
        emit_route_to_main_window(app, &route);
        let html = browser_result_page(&route);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; base-uri 'none'; frame-ancestors 'none'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
            html.len(),
        );
        let _ = stream.write_all(response.as_bytes());
        return;
    }
}

fn is_session_code(value: &str) -> bool {
    value.len() == 25 && value.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn browser_result_page(route: &ParsedRouteTarget) -> String {
    let code = if route.path == "/login" {
        url::form_urlencoded::parse(route.query.as_bytes())
            .filter(|(key, _)| key == "token")
            .last()
            .map(|(_, value)| value)
            .filter(|value| is_session_code(value))
    } else {
        None
    };
    let body = match code {
        Some(code) => format!(
            "<h1>已收到浏览器授权结果</h1><p>如果客户端没有自动登录，请复制下方登录码，在 Macro 登录页选择「使用一次性登录码」并粘贴。登录码 5 分钟内有效，使用后即失效。</p><label for='code'>一次性登录码</label> <input id='code' value='{code}' size='28' readonly autocomplete='off'>"
        ),
        None => "<p>已将授权结果交给 Macro 客户端。请回到客户端查看结果。</p>".into(),
    };
    format!("<!doctype html><html lang='zh-CN'><meta charset='utf-8'><title>Macro</title><main>{body}</main></html>")
}

fn parse_loopback_request(
    request: &str,
    callback: &Url,
    request_id: &str,
) -> Option<ParsedRouteTarget> {
    let mut parts = request.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    if !target.starts_with('/') || target.starts_with("//") {
        return None;
    }
    let mut url = callback.join(target).ok()?;
    if url.origin() != callback.origin() || url.path() != callback.path() {
        return None;
    }
    let mut received_request_id = false;
    let mut query = Vec::new();
    for (key, value) in url.query_pairs().into_owned() {
        if key == REQUEST_PARAM {
            if received_request_id || value != request_id {
                return None;
            }
            received_request_id = true;
        } else {
            query.push((key, value));
        }
    }
    if !received_request_id {
        return None;
    }
    if url.path() == "/login"
        && !query.iter().any(|(key, value)| {
            (key == "token" && is_session_code(value)) || (key == "sso_error" && !value.is_empty())
        })
    {
        return None;
    }
    url.query_pairs_mut().clear().extend_pairs(query);
    url.set_fragment(callback.fragment());
    Some(extract_route_from_custom_scheme(&url))
}

fn emit_route_to_main_window<R: Runtime>(app: &AppHandle<R>, route: &ParsedRouteTarget) {
    let payload = NavigatePayload {
        path: &route.path,
        query: &route.query,
        fragment: route.fragment.as_deref(),
    };
    let _ = app.emit("navigate", payload);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg(target_os = "windows")]
fn open_in_system_browser(url: &str) -> Result<(), String> {
    use crate::win7_isolation::to_wide;
    use std::ptr;
    use winapi::um::shellapi::ShellExecuteW;
    use winapi::um::winuser::SW_SHOWNORMAL;

    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("非法浏览器 URL 协议".to_string());
    }
    unsafe {
        let op = to_wide("open");
        let target = to_wide(url);
        let code = ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        ) as usize;
        if code <= 32 {
            return Err(format!("打开默认浏览器失败（返回码 {}）", code));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn open_in_system_browser(_url: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_macro_login_and_inbox_callbacks_to_localhost() {
        let sso = "https://chat.chnprints.com/auth/login/sso?idp_name=google&original_url=macro%3A%2F%2F%2Flogin%3Fredirect%3D%252Fmail";
        let (parsed, callback) = rewrite_macro_callback_to_loopback(sso, 54321, "request").unwrap();
        let orig = parsed
            .query_pairs()
            .find(|(k, _)| k == "original_url")
            .unwrap()
            .1
            .into_owned();
        assert_eq!(
            orig,
            "http://localhost:54321/login?redirect=%2Fmail&_macro_win7_request=request"
        );
        assert_eq!(orig, callback.as_str());

        let link = "https://chat.chnprints.com/auth/oauth/redirect?original_url=macro%3A%2F%2F%2Finbox-link-callback";
        let (_, callback) = rewrite_macro_callback_to_loopback(link, 54322, "request").unwrap();
        assert_eq!(callback.path(), "/inbox-link-callback");
    }

    #[test]
    fn only_delivers_matching_loopback_request() {
        let callback = Url::parse("http://localhost:54321/login").unwrap();
        let valid =
            "GET /login?redirect=%2Fmail&_macro_win7_request=request&token=Ab0123456789ABCDEFGHIJKLM HTTP/1.1";
        let route = parse_loopback_request(valid, &callback, "request").unwrap();
        assert_eq!(route.path, "/login");
        assert_eq!(
            route.query,
            "redirect=%2Fmail&token=Ab0123456789ABCDEFGHIJKLM"
        );
        let page = browser_result_page(&route);
        assert!(page.contains("Ab0123456789ABCDEFGHIJKLM"));
        assert!(!page.contains("_macro_win7_request"));
        assert!(parse_loopback_request(valid, &callback, "other").is_none());
        assert!(
            parse_loopback_request("GET /favicon.ico HTTP/1.1", &callback, "request").is_none()
        );
        let incomplete = "GET /login?_macro_win7_request=request HTTP/1.1";
        assert!(parse_loopback_request(incomplete, &callback, "request").is_none());
        let denied = "GET /login?_macro_win7_request=request&sso_error=denied HTTP/1.1";
        assert_eq!(
            parse_loopback_request(denied, &callback, "request")
                .unwrap()
                .query,
            "sso_error=denied"
        );
    }

    #[test]
    fn browser_page_never_displays_unvalidated_query_values() {
        let route = ParsedRouteTarget {
            path: "/login".into(),
            query: "token=%27%3E%3Cscript%3E&redirect=%2Fmail".into(),
            fragment: None,
        };
        assert!(!browser_result_page(&route).contains("<script>"));
        assert!(!browser_result_page(&route).contains("id='code'"));
    }

    #[test]
    fn extracts_spa_route_from_win7_custom_scheme() {
        let u1 = Url::parse("macro-win7:///login?token=sess_abc#frag").unwrap();
        let r1 = extract_route_from_custom_scheme(&u1);
        assert_eq!(r1.path, "/login");
        assert_eq!(r1.query, "token=sess_abc");
        assert_eq!(r1.fragment.as_deref(), Some("frag"));

        let u2 = Url::parse("macro-win7://inbox-link-callback?provider=gmail").unwrap();
        let r2 = extract_route_from_custom_scheme(&u2);
        assert_eq!(r2.path, "/inbox-link-callback");
        assert_eq!(r2.query, "provider=gmail");
    }
}
