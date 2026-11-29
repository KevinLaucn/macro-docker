use navigation_plugin::NavigatePayload;
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Emitter, Listener, Manager, Runtime};
use url::Url;

pub const WIN7_SCHEME: &str = "macro-win7";

#[derive(Debug, Deserialize)]
struct LoopbackOpenPayload {
    url: String,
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
pub fn rewrite_macro_callback_to_loopback(raw_auth_url: &str, port: u16) -> Result<String, String> {
    let mut parsed = Url::parse(raw_auth_url).map_err(|e| format!("无效的登录授权 URL：{}", e))?;
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    let mut changed = false;
    {
        let mut serializer = parsed.query_pairs_mut();
        serializer.clear();
        for (key, val) in pairs {
            if (key == "original_url" || key == "redirect_uri") && val.starts_with("macro:") {
                if let Some(rewritten) = macro_uri_to_localhost(&val, port) {
                    serializer.append_pair(&key, &rewritten);
                    changed = true;
                    continue;
                }
            }
            // Handle double-encoded `macro%3A%2F%2F...` if present
            if key == "original_url" || key == "redirect_uri" {
                if let Ok(decoded_once) = Url::parse(&percent_decode_str(&val)) {
                    if decoded_once.scheme() == "macro" {
                        if let Some(rewritten) = macro_uri_to_localhost(decoded_once.as_str(), port)
                        {
                            serializer.append_pair(&key, &rewritten);
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            serializer.append_pair(&key, &val);
        }
    }

    if !changed {
        return Ok(raw_auth_url.to_string());
    }
    Ok(parsed.into())
}

fn macro_uri_to_localhost(macro_uri: &str, port: u16) -> Option<String> {
    let parsed = Url::parse(macro_uri).ok()?;
    if parsed.scheme() != "macro" && parsed.scheme() != WIN7_SCHEME {
        return None;
    }
    let route = extract_route_from_custom_scheme(&parsed);
    let mut out = format!("http://localhost:{}{}", port, route.path);
    if !route.query.is_empty() {
        out.push('?');
        out.push_str(&route.query);
    }
    if let Some(frag) = route.fragment {
        if !frag.is_empty() {
            out.push('#');
            out.push_str(&frag);
        }
    }
    Some(out)
}

/// Converts either `macro-win7:///login?token=...` or `http://localhost:<port>/login?token=...`
/// into the exact `NavigatePayload` shape expected by the official `apps/web` SPA router.
pub fn extract_route_from_custom_scheme(url: &Url) -> ParsedRouteTarget {
    let host_seg = url.host_str().unwrap_or_default();
    let raw_path = url.path();
    let normalized_path = if !host_seg.is_empty() && host_seg != "localhost" {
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
                let app_for_thread = handle.clone();
                std::thread::spawn(move || {
                    let _ = start_loopback_browser_flow(app_for_thread, &payload.url);
                });
            });

            Ok(())
        })
        .build()
}

fn start_loopback_browser_flow<R: Runtime>(app: AppHandle<R>, raw_url: &str) -> Result<(), String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let launch_url = rewrite_macro_callback_to_loopback(raw_url, port)?;

    open_in_system_browser(&launch_url)?;

    // Accept callback from system browser (wait up to 5 minutes)
    let _ = listener.set_nonblocking(false);
    if let Ok((mut stream, _)) = listener.accept() {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
        let mut buf = [0u8; 8192];
        let n = stream.read(&mut buf).unwrap_or(0);
        if n > 0 {
            let first_line = String::from_utf8_lossy(&buf[..n])
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            let req_target = first_line.split_whitespace().nth(1).unwrap_or("/login");
            let full_callback = format!("http://localhost:{}{}", port, req_target);

            let html = "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>Macro</title>\
                <style>body{font-family:'Microsoft YaHei UI','Microsoft YaHei',sans-serif;background:#f8fafc;color:#0f172a;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}\
                .card{background:#fff;border:1px solid #e2e8f0;border-radius:16px;padding:32px 40px;text-align:center;box-shadow:0 8px 24px rgba(15,23,42,.08)}\
                h2{margin:0 0 10px;font-size:20px}p{margin:0;color:#475569;font-size:14px}</style></head>\
                <body><div class='card'><h2>账号授权已完成</h2><p>已自动返回 Macro 客户端，您现在可以关闭此浏览器标签页。</p></div>\
                <script>setTimeout(function(){window.close();},1200);</script></body></html>";
            let http_resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                html.len(),
                html
            );
            let _ = stream.write_all(http_resp.as_bytes());
            let _ = stream.flush();

            if let Ok(parsed_cb) = Url::parse(&full_callback) {
                let route = extract_route_from_custom_scheme(&parsed_cb);
                emit_route_to_main_window(&app, &route);
            }
        }
    }
    Ok(())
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
        let out = rewrite_macro_callback_to_loopback(sso, 54321).unwrap();
        let parsed = Url::parse(&out).unwrap();
        let orig = parsed
            .query_pairs()
            .find(|(k, _)| k == "original_url")
            .unwrap()
            .1
            .into_owned();
        assert_eq!(orig, "http://localhost:54321/login?redirect=%2Fmail");

        let link = "https://chat.chnprints.com/auth/oauth/redirect?original_url=macro%3A%2F%2F%2Finbox-link-callback";
        let out_link = rewrite_macro_callback_to_loopback(link, 54322).unwrap();
        assert!(out_link.contains("http%3A%2F%2Flocalhost%3A54322%2Finbox-link-callback"));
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
