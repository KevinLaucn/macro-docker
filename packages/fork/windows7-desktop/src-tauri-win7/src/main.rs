#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth_loopback;
mod win7_isolation;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use win7_isolation::{
    acquire_isolated_mutex, current_user_sid, enable_win7_dpi_awareness,
    initialize_isolated_win7_directories, show_chinese_error_dialog,
    verify_webview2_109_prerequisite, DATA_ROOT_WIN, SINGLE_INSTANCE_MUTEX, WINDOW_TITLE,
};

static WEBVIEW2_PROFILE_DIR: OnceLock<PathBuf> = OnceLock::new();

fn main() {
    enable_win7_dpi_awareness();

    let _win7_mutex = acquire_isolated_mutex(SINGLE_INSTANCE_MUTEX);

    let user_sid = match current_user_sid() {
        Ok(sid) => sid,
        Err(err) => {
            show_chinese_error_dialog(WINDOW_TITLE, &err);
            std::process::exit(2);
        }
    };

    let layout = match initialize_isolated_win7_directories(Path::new(DATA_ROOT_WIN), &user_sid) {
        Ok(dirs) => dirs,
        Err(err) => {
            show_chinese_error_dialog(WINDOW_TITLE, &err);
            std::process::exit(3);
        }
    };

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));

    match verify_webview2_109_prerequisite(&exe_dir) {
        Ok(Some(fixed_runtime_dir)) => {
            std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", &fixed_runtime_dir);
        }
        Ok(None) => {}
        Err(err) => {
            show_chinese_error_dialog(WINDOW_TITLE, &err);
            std::process::exit(4);
        }
    }

    // Redirect all native caches, HTTP cookie jars, logs, and WebView2 storage strictly into
    // `D:\MacroData-Win7\<SID>\*` before spawning any background threads or Tauri plugins.
    std::env::set_var("MACRO_GRAPHQL_CACHE_DIR", &layout.graphql_cache_dir);
    std::env::set_var("APPDATA", &layout.appdata_dir);
    std::env::set_var("LOCALAPPDATA", &layout.localdata_dir);
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &layout.webview2_dir);
    let _ = WEBVIEW2_PROFILE_DIR.set(layout.webview2_dir);

    app_lib::run_with(
        tauri::Builder::default().plugin(auth_loopback::init()),
        configure_win7_window,
    );
}

fn configure_win7_window<'a>(
    window: tauri::WebviewWindowBuilder<
        'a,
        app_lib::AppRuntime,
        tauri::AppHandle<app_lib::AppRuntime>,
    >,
) -> tauri::WebviewWindowBuilder<'a, app_lib::AppRuntime, tauri::AppHandle<app_lib::AppRuntime>> {
    if let Some(dir) = WEBVIEW2_PROFILE_DIR.get() {
        window.data_directory(dir.clone())
    } else {
        window
    }
}
