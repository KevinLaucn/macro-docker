#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod config;
mod ipc;
mod mail_client;
mod outbox;
mod storage;
mod webview2_host;
mod win32_security;

use crate::config::APP_NAME;
use crate::ipc::AppController;
use crate::storage::IsolatedStorage;
use crate::win32_security::{enable_win7_dpi_awareness, show_fatal_chinese_dialog};

fn main() {
    enable_win7_dpi_awareness();

    let initial_arg = std::env::args().nth(1);

    #[cfg(target_os = "windows")]
    let _single_instance_guard = match acquire_single_instance_or_forward(initial_arg.as_deref()) {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(err) => {
            show_fatal_chinese_dialog(APP_NAME, &err);
            std::process::exit(2);
        }
    };

    let storage = match IsolatedStorage::initialize_production_win7() {
        Ok(store) => store,
        Err(err_msg) => {
            show_fatal_chinese_dialog(&format!("{} - 数据目录不可用", APP_NAME), &err_msg);
            std::process::exit(3);
        }
    };

    let state = match storage.record_boot_and_load_state() {
        Ok(st) => st,
        Err(err_msg) => {
            show_fatal_chinese_dialog(&format!("{} - 本地存储读取失败", APP_NAME), &err_msg);
            std::process::exit(4);
        }
    };

    storage.append_diagnostic_log(
        "INFO",
        &format!(
            "Boot #{} started under isolated root {}",
            state.boot_count,
            storage.user_root.display()
        ),
    );

    let controller = AppController::new(storage, state);
    if let Err(err_msg) = webview2_host::run_win32_webview2_shell(controller, initial_arg) {
        show_fatal_chinese_dialog(&format!("{} - 启动失败", APP_NAME), &err_msg);
        std::process::exit(5);
    }
}

#[cfg(target_os = "windows")]
struct MutexGuard(winapi::um::winnt::HANDLE);

#[cfg(target_os = "windows")]
impl Drop for MutexGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                winapi::um::handleapi::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn acquire_single_instance_or_forward(deep_link_arg: Option<&str>) -> Result<Option<MutexGuard>, String> {
    use crate::config::{SINGLE_INSTANCE_MUTEX, WINDOW_CLASS_NAME};
    use crate::win32_security::to_wide;
    use std::ptr;
    use winapi::ctypes::c_void;
    use winapi::shared::minwindef::DWORD;
    use winapi::shared::winerror::ERROR_ALREADY_EXISTS;
    use winapi::um::errhandlingapi::GetLastError;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::synchapi::CreateMutexW;
    use winapi::um::winuser::{
        FindWindowW, IsIconic, SendMessageW, SetForegroundWindow, ShowWindow, COPYDATASTRUCT,
        SW_RESTORE, WM_COPYDATA,
    };

    unsafe {
        let mutex_name = to_wide(SINGLE_INSTANCE_MUTEX);
        let handle = CreateMutexW(ptr::null_mut(), 0, mutex_name.as_ptr());
        if handle.is_null() {
            return Err(format!("创建单实例互斥锁失败（错误码 {}）", GetLastError()));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let class_name = to_wide(WINDOW_CLASS_NAME);
            let existing_hwnd = FindWindowW(class_name.as_ptr(), ptr::null());
            if !existing_hwnd.is_null() {
                if IsIconic(existing_hwnd) != 0 {
                    ShowWindow(existing_hwnd, SW_RESTORE);
                }
                SetForegroundWindow(existing_hwnd);
                if let Some(arg) = deep_link_arg {
                    let bytes = arg.as_bytes();
                    let cds = COPYDATASTRUCT {
                        dwData: 0x5737_4D43,
                        cbData: bytes.len() as DWORD,
                        lpData: bytes.as_ptr() as *mut c_void,
                    };
                    let _ = SendMessageW(
                        existing_hwnd,
                        WM_COPYDATA,
                        0,
                        &cds as *const _ as isize,
                    );
                }
            }
            CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(MutexGuard(handle)))
    }
}
