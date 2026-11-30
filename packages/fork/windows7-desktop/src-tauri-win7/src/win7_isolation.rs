use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const DATA_ROOT_WIN: &str = "D:\\MacroData-Win7";
pub const SINGLE_INSTANCE_MUTEX: &str = "Local\\com.macro.app.win7.single_instance";
pub const WINDOW_TITLE: &str = "Macro";

#[derive(Debug, Clone)]
pub struct Win7DataLayout {
    #[allow(dead_code)]
    pub user_root: PathBuf,
    pub appdata_dir: PathBuf,
    pub localdata_dir: PathBuf,
    pub graphql_cache_dir: PathBuf,
    pub webview2_dir: PathBuf,
}

/// Builds a protected DACL SDDL granting full control exclusively to `SYSTEM` and `user_sid`.
pub fn build_protected_user_system_sddl(user_sid: &str) -> Result<String, String> {
    let trimmed = user_sid.trim();
    if !trimmed.starts_with("S-1-")
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(format!("无效的 Windows 用户 SID：{}", trimmed));
    }
    Ok(format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{})", trimmed))
}

/// Strictly initializes `<base_root>\<user_sid>` and its isolated subdirectories.
/// Never falls back to C:\, %APPDATA%, or `D:\MacroData`; returns a clear Chinese message on failure.
pub fn initialize_isolated_win7_directories(
    base_root: &Path,
    user_sid: &str,
) -> Result<Win7DataLayout, String> {
    if let Some(drive_parent) = base_root.parent() {
        if !drive_parent.as_os_str().is_empty() && !drive_parent.is_dir() {
            return Err(format!(
                "未检测到可用的 D 盘（{}），无法创建专属数据目录 {}。\n\n请连接或创建可写的 D 盘分区后再启动 Macro。",
                drive_parent.display(),
                base_root.display()
            ));
        }
    }

    if let Err(err) = fs::create_dir_all(base_root) {
        return Err(format!(
            "无法创建数据根目录 {}：{}\n\n请确认 D 盘存在、未处于只读状态且当前账户拥有写入权限。",
            base_root.display(),
            err
        ));
    }

    let user_root = base_root.join(user_sid);
    if let Err(err) = fs::create_dir_all(&user_root) {
        return Err(format!(
            "无法创建当前用户专属数据目录 {}：{}",
            user_root.display(),
            err
        ));
    }

    apply_strict_user_system_acl(&user_root, user_sid)?;

    let appdata_dir = user_root.join("appdata");
    let localdata_dir = user_root.join("localdata");
    let graphql_cache_dir = user_root.join("graphql-cache");
    let webview2_dir = user_root.join("webview2");

    for dir in [
        &appdata_dir,
        &localdata_dir,
        &graphql_cache_dir,
        &webview2_dir,
    ] {
        fs::create_dir_all(dir)
            .map_err(|e| format!("无法初始化数据子目录 {}：{}", dir.display(), e))?;
    }

    let probe = user_root.join(".write_check");
    {
        let mut f = fs::File::create(&probe).map_err(|e| {
            format!(
                "数据目录 {} 无法写入（{}），请检查磁盘可写状态与剩余空间。",
                user_root.display(),
                e
            )
        })?;
        f.write_all(b"ok")
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("数据目录刷盘校验失败：{}", e))?;
    }
    let _ = fs::remove_file(&probe);

    Ok(Win7DataLayout {
        user_root,
        appdata_dir,
        localdata_dir,
        graphql_cache_dir,
        webview2_dir,
    })
}

#[cfg(target_os = "windows")]
mod imp {
    use super::build_protected_user_system_sddl;
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr;
    use winapi::shared::minwindef::{BOOL, DWORD, FALSE, HKEY, HLOCAL, LPVOID};
    use winapi::shared::sddl::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SDDL_REVISION_1,
    };
    use winapi::shared::winerror::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS};
    use winapi::um::accctrl::SE_FILE_OBJECT;
    use winapi::um::aclapi::SetNamedSecurityInfoW;
    use winapi::um::errhandlingapi::GetLastError;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress};
    use winapi::um::processthreadsapi::{GetCurrentProcess, OpenProcessToken};
    use winapi::um::securitybaseapi::{GetSecurityDescriptorDacl, GetTokenInformation};
    use winapi::um::synchapi::CreateMutexW;
    use winapi::um::winbase::LocalFree;
    use winapi::um::winnt::{
        DACL_SECURITY_INFORMATION, HANDLE, KEY_READ, PACL, PROTECTED_DACL_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
    };
    use winapi::um::winreg::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    };
    use winapi::um::winuser::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};

    pub fn to_wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn os_str_to_wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        std::ffi::OsString::from_wide(slice)
            .to_string_lossy()
            .into_owned()
    }

    pub fn enable_win7_dpi_awareness() {
        unsafe {
            let k_user32 = to_wide("user32.dll");
            let user32 = GetModuleHandleW(k_user32.as_ptr());
            if !user32.is_null() {
                let func = GetProcAddress(user32, b"SetProcessDPIAware\0".as_ptr() as *const i8);
                if !func.is_null() {
                    let set_dpi: unsafe extern "system" fn() -> BOOL = std::mem::transmute(func);
                    let _ = set_dpi();
                }
            }
        }
    }

    pub fn show_chinese_error_dialog(title: &str, message: &str) {
        unsafe {
            let w_title = to_wide(title);
            let w_msg = to_wide(message);
            MessageBoxW(
                ptr::null_mut(),
                w_msg.as_ptr(),
                w_title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }

    pub struct NamedMutexGuard(HANDLE);
    impl Drop for NamedMutexGuard {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    CloseHandle(self.0);
                }
            }
        }
    }

    pub fn acquire_isolated_mutex(name: &str) -> Option<NamedMutexGuard> {
        unsafe {
            let wide = to_wide(name);
            let h = CreateMutexW(ptr::null_mut(), 0, wide.as_ptr());
            if h.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                // Tauri's `tauri-plugin-single-instance` forwards argv to the running instance;
                // keep this distinct Win7 mutex purely as an OS-level isolation marker.
                CloseHandle(h);
                return None;
            }
            Some(NamedMutexGuard(h))
        }
    }

    pub fn current_user_sid() -> Result<String, String> {
        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == FALSE {
                return Err(format!(
                    "无法读取当前用户安全令牌（错误码 {}）",
                    GetLastError()
                ));
            }
            let mut needed: DWORD = 0;
            let _ = GetTokenInformation(
                token,
                winapi::um::winnt::TokenUser,
                ptr::null_mut(),
                0,
                &mut needed,
            );
            if needed == 0 {
                CloseHandle(token);
                return Err(format!("读取用户令牌长度失败（错误码 {}）", GetLastError()));
            }

            let mut buf = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                winapi::um::winnt::TokenUser,
                buf.as_mut_ptr() as LPVOID,
                needed,
                &mut needed,
            );
            CloseHandle(token);
            if ok == FALSE {
                return Err(format!(
                    "读取当前用户 SID 失败（错误码 {}）",
                    GetLastError()
                ));
            }

            let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
            let mut sid_ptr: *mut u16 = ptr::null_mut();
            if ConvertSidToStringSidW(token_user.User.Sid, &mut sid_ptr) == FALSE {
                return Err(format!("转换用户 SID 失败（错误码 {}）", GetLastError()));
            }
            let sid = wide_ptr_to_string(sid_ptr);
            LocalFree(sid_ptr as HLOCAL);
            Ok(sid)
        }
    }

    pub fn apply_strict_user_system_acl(dir: &Path, user_sid: &str) -> Result<(), String> {
        let sddl = build_protected_user_system_sddl(user_sid)?;
        unsafe {
            let w_sddl = to_wide(&sddl);
            let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w_sddl.as_ptr(),
                SDDL_REVISION_1 as DWORD,
                &mut sd,
                ptr::null_mut(),
            ) == FALSE
            {
                return Err(format!(
                    "构造目录安全描述符失败（错误码 {}）",
                    GetLastError()
                ));
            }

            let mut present: BOOL = FALSE;
            let mut defaulted: BOOL = FALSE;
            let mut dacl: PACL = ptr::null_mut();
            if GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) == FALSE
                || present == FALSE
            {
                LocalFree(sd as HLOCAL);
                return Err(format!("读取目录 DACL 失败（错误码 {}）", GetLastError()));
            }

            let mut w_path = os_str_to_wide(dir.as_os_str());
            let code = SetNamedSecurityInfoW(
                w_path.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null_mut(),
            );
            LocalFree(sd as HLOCAL);
            if code != ERROR_SUCCESS {
                return Err(format!("设置数据目录独占访问权限失败（错误码 {}）", code));
            }
            Ok(())
        }
    }

    fn read_reg_pv(root: HKEY, subkey: &str) -> Option<String> {
        unsafe {
            let w_sub = to_wide(subkey);
            let mut hkey: HKEY = ptr::null_mut();
            if RegOpenKeyExW(root, w_sub.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS as i32 {
                return None;
            }
            let w_pv = to_wide("pv");
            let mut buf = vec![0u16; 128];
            let mut byte_len = (buf.len() * 2) as DWORD;
            let status = RegQueryValueExW(
                hkey,
                w_pv.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                buf.as_mut_ptr() as *mut u8,
                &mut byte_len,
            );
            RegCloseKey(hkey);
            if status != ERROR_SUCCESS as i32 {
                return None;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let ver = std::ffi::OsString::from_wide(&buf[..len])
                .to_string_lossy()
                .trim()
                .to_string();
            if ver.is_empty() || ver == "0.0.0.0" {
                None
            } else {
                Some(ver)
            }
        }
    }

    /// Verifies that either a bundled Fixed Version Runtime (`WebView2Runtime-109`) or
    /// a system-installed WebView2 Runtime (109.0.1518.x on Win7) is available.
    pub fn verify_webview2_109_prerequisite(exe_dir: &Path) -> Result<Option<PathBuf>, String> {
        let fixed = exe_dir.join("WebView2Runtime-109");
        if fixed.join("msedgewebview2.exe").is_file() {
            return Ok(Some(fixed));
        }

        const WV2_CLIENT_GUID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
        let candidates = [
            (
                HKEY_LOCAL_MACHINE,
                format!(
                    "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{}",
                    WV2_CLIENT_GUID
                ),
            ),
            (
                HKEY_LOCAL_MACHINE,
                format!(
                    "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{}",
                    WV2_CLIENT_GUID
                ),
            ),
            (
                HKEY_CURRENT_USER,
                format!(
                    "Software\\Microsoft\\EdgeUpdate\\Clients\\{}",
                    WV2_CLIENT_GUID
                ),
            ),
        ];

        for (hive, key) in &candidates {
            if read_reg_pv(*hive, key).is_some() {
                return Ok(None);
            }
        }

        Err(
            "未检测到兼容 Windows 7 SP1 的 Microsoft Edge WebView2 Runtime（版本 109.0.1518.x x64）。\n\n\
             请先安装微软官方支持 Windows 7 的 WebView2 Runtime 109（x64），\n\
             或将离线运行时放置于安装目录下的 WebView2Runtime-109 文件夹后重新启动。"
                .to_string(),
        )
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::build_protected_user_system_sddl;
    use std::path::{Path, PathBuf};

    pub struct NamedMutexGuard;

    pub fn enable_win7_dpi_awareness() {}

    pub fn show_chinese_error_dialog(title: &str, message: &str) {
        eprintln!("[{}] {}", title, message);
    }

    pub fn acquire_isolated_mutex(_name: &str) -> Option<NamedMutexGuard> {
        Some(NamedMutexGuard)
    }

    pub fn current_user_sid() -> Result<String, String> {
        Ok("S-1-5-21-10-20-30-1001".to_string())
    }

    pub fn apply_strict_user_system_acl(dir: &Path, user_sid: &str) -> Result<(), String> {
        let _ = build_protected_user_system_sddl(user_sid)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn verify_webview2_109_prerequisite(_exe_dir: &Path) -> Result<Option<PathBuf>, String> {
        Ok(None)
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_drive_without_silent_fallback() {
        let missing = Path::new("/nonexistent_win7_drive_check/MacroData-Win7");
        let err =
            initialize_isolated_win7_directories(missing, "S-1-5-21-10-20-30-1001").unwrap_err();
        assert!(err.contains("D 盘"));
    }

    #[test]
    fn initializes_protected_layout_for_real_current_user_sid() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("MacroData-Win7");
        let sid = current_user_sid().unwrap();
        let layout = initialize_isolated_win7_directories(&root, &sid).unwrap();
        assert!(layout.appdata_dir.is_dir());
        assert!(layout.localdata_dir.is_dir());
        assert!(layout.graphql_cache_dir.is_dir());
        assert!(layout.webview2_dir.is_dir());
    }
}
