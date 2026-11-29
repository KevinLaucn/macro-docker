/// Builds the protected SDDL string granting full control exclusively to `SYSTEM` and `user_sid`.
/// `D:P` blocks ACL inheritance from `D:\` so other local users on a shared Windows 7 PC cannot read mail data.
pub fn build_protected_user_system_sddl(user_sid: &str) -> Result<String, String> {
    let trimmed = user_sid.trim();
    if !trimmed.starts_with("S-1-")
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(format!("无效的 Windows 用户 SID 格式：{}", trimmed));
    }
    Ok(format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{})", trimmed))
}

#[cfg(target_os = "windows")]
mod imp {
    use super::build_protected_user_system_sddl;
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;
    use std::ptr;
    use winapi::shared::minwindef::{BOOL, DWORD, FALSE, HLOCAL, LPCVOID, LPVOID};
    use winapi::shared::sddl::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use winapi::shared::winerror::ERROR_SUCCESS;
    use winapi::um::accctrl::SE_FILE_OBJECT;
    use winapi::um::aclapi::{GetNamedSecurityInfoW, SetNamedSecurityInfoW};
    use winapi::um::dpapi::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN};
    use winapi::um::errhandlingapi::GetLastError;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::libloaderapi::{GetModuleHandleW, GetProcAddress};
    use winapi::um::processthreadsapi::{GetCurrentProcess, OpenProcessToken};
    use winapi::um::securitybaseapi::{GetSecurityDescriptorDacl, GetTokenInformation};
    use winapi::um::sysinfoapi::GetVersionExW;
    use winapi::um::winbase::LocalFree;
    use winapi::um::wincrypt::DATA_BLOB;
    use winapi::um::winnt::{
        DACL_SECURITY_INFORMATION, HANDLE, OSVERSIONINFOW, PACL, PSECURITY_DESCRIPTOR,
        PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use winapi::um::winreg::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY_CURRENT_USER};
    use winapi::um::winuser::{MessageBoxW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND};

    pub fn to_wide(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn os_str_to_wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    pub unsafe fn wide_ptr_to_string(ptr: *const u16) -> String {
        if ptr.is_null() {
            return String::new();
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        std::ffi::OsString::from_wide(slice).to_string_lossy().into_owned()
    }

    /// Dynamically invokes Win7-compatible `SetProcessDPIAware` without importing Win8/10 DPI symbols.
    pub fn enable_win7_dpi_awareness() {
        unsafe {
            let module_name = to_wide("user32.dll");
            let user32 = GetModuleHandleW(module_name.as_ptr());
            if !user32.is_null() {
                let proc_name = b"SetProcessDPIAware\0";
                let func = GetProcAddress(user32, proc_name.as_ptr() as *const i8);
                if !func.is_null() {
                    let set_dpi_aware: unsafe extern "system" fn() -> BOOL =
                        std::mem::transmute(func);
                    let _ = set_dpi_aware();
                }
            }
        }
    }

    pub fn show_fatal_chinese_dialog(title: &str, message: &str) {
        unsafe {
            let wide_title = to_wide(title);
            let wide_msg = to_wide(message);
            MessageBoxW(
                ptr::null_mut(),
                wide_msg.as_ptr(),
                wide_title.as_ptr(),
                MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
            );
        }
    }

    pub fn windows_version_summary() -> String {
        unsafe {
            let mut info: OSVERSIONINFOW = std::mem::zeroed();
            info.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as DWORD;
            if GetVersionExW(&mut info) != 0 {
                let sp = wide_ptr_to_string(info.szCSDVersion.as_ptr());
                if sp.is_empty() {
                    format!(
                        "Windows NT {}.{} (Build {})",
                        info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
                    )
                } else {
                    format!(
                        "Windows NT {}.{} {} (Build {})",
                        info.dwMajorVersion, info.dwMinorVersion, sp, info.dwBuildNumber
                    )
                }
            } else {
                "Windows (版本未知)".to_string()
            }
        }
    }

    pub fn current_user_sid() -> Result<String, String> {
        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == FALSE {
                return Err(format!("无法打开当前进程令牌（错误码 {}）", GetLastError()));
            }
            let mut needed: DWORD = 0;
            let _ = GetTokenInformation(token, winapi::um::winnt::TokenUser, ptr::null_mut(), 0, &mut needed);
            if needed == 0 {
                CloseHandle(token);
                return Err(format!("无法读取令牌长度（错误码 {}）", GetLastError()));
            }

            let mut buffer = vec![0u8; needed as usize];
            let ok = GetTokenInformation(
                token,
                winapi::um::winnt::TokenUser,
                buffer.as_mut_ptr() as LPVOID,
                needed,
                &mut needed,
            );
            CloseHandle(token);
            if ok == FALSE {
                return Err(format!("读取当前用户 SID 失败（错误码 {}）", GetLastError()));
            }

            let token_user = &*(buffer.as_ptr() as *const TOKEN_USER);
            let mut sid_str_ptr: *mut u16 = ptr::null_mut();
            if ConvertSidToStringSidW(token_user.User.Sid, &mut sid_str_ptr) == FALSE {
                return Err(format!("转换用户 SID 字符串失败（错误码 {}）", GetLastError()));
            }
            let sid = wide_ptr_to_string(sid_str_ptr);
            LocalFree(sid_str_ptr as HLOCAL);
            Ok(sid)
        }
    }

    pub fn apply_strict_user_system_acl(dir: &Path, user_sid: &str) -> Result<String, String> {
        let sddl = build_protected_user_system_sddl(user_sid)?;
        unsafe {
            let wide_sddl = to_wide(&sddl);
            let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide_sddl.as_ptr(),
                SDDL_REVISION_1 as DWORD,
                &mut sd,
                ptr::null_mut(),
            ) == FALSE
            {
                return Err(format!("解析目录安全描述符失败（错误码 {}）", GetLastError()));
            }

            let mut dacl_present: BOOL = FALSE;
            let mut dacl_defaulted: BOOL = FALSE;
            let mut dacl: PACL = ptr::null_mut();
            if GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted) == FALSE
                || dacl_present == FALSE
            {
                LocalFree(sd as HLOCAL);
                return Err(format!("提取目录 DACL 失败（错误码 {}）", GetLastError()));
            }

            let mut wide_path = os_str_to_wide(dir.as_os_str());
            let status = SetNamedSecurityInfoW(
                wide_path.as_mut_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                dacl,
                ptr::null_mut(),
            );
            LocalFree(sd as HLOCAL);
            if status != ERROR_SUCCESS {
                return Err(format!(
                    "无法为数据目录设置独占访问权限（ACL 错误码 {}）",
                    status
                ));
            }

            // Read back effective DACL SDDL to prove the isolation rule took effect.
            let mut out_sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
            let read_status = GetNamedSecurityInfoW(
                wide_path.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                &mut out_sd,
            );
            if read_status != ERROR_SUCCESS {
                return Ok(sddl);
            }
            let mut out_str: *mut u16 = ptr::null_mut();
            let converted = ConvertSecurityDescriptorToStringSecurityDescriptorW(
                out_sd,
                SDDL_REVISION_1 as DWORD,
                DACL_SECURITY_INFORMATION,
                &mut out_str,
                ptr::null_mut(),
            );
            let effective = if converted != FALSE && !out_str.is_null() {
                let text = wide_ptr_to_string(out_str);
                LocalFree(out_str as HLOCAL);
                text
            } else {
                sddl
            };
            LocalFree(out_sd as HLOCAL);
            Ok(effective)
        }
    }

    pub fn dpapi_encrypt(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let mut in_blob = DATA_BLOB {
                cbData: plaintext.len() as DWORD,
                pbData: plaintext.as_ptr() as *mut u8,
            };
            let mut out_blob = DATA_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            let desc = to_wide("com.macro.app.win7.preview.session");
            if CryptProtectData(
                &mut in_blob,
                desc.as_ptr(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            ) == FALSE
            {
                return Err(format!("DPAPI 加密会话凭据失败（错误码 {}）", GetLastError()));
            }
            let bytes =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as HLOCAL);
            Ok(bytes)
        }
    }

    pub fn dpapi_decrypt(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let mut in_blob = DATA_BLOB {
                cbData: ciphertext.len() as DWORD,
                pbData: ciphertext.as_ptr() as *mut u8,
            };
            let mut out_blob = DATA_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            if CryptUnprotectData(
                &mut in_blob,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            ) == FALSE
            {
                return Err(format!("DPAPI 解密会话凭据失败（错误码 {}）", GetLastError()));
            }
            let bytes =
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec();
            LocalFree(out_blob.pbData as HLOCAL);
            Ok(bytes)
        }
    }

    /// Registers `macro-win7-preview://` under HKCU\Software\Classes\macro-win7-preview only.
    /// Never touches `macro://` or HKLM.
    pub fn register_custom_protocol_hkcu(exe_path: &Path) -> Result<(), String> {
        fn set_reg_sz(subkey: &str, name: Option<&str>, value: &str) -> Result<(), String> {
            unsafe {
                let wide_subkey = super::imp::to_wide(subkey);
                let mut hkey = ptr::null_mut();
                let status = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide_subkey.as_ptr(),
                    0,
                    ptr::null_mut(),
                    0,
                    winapi::um::winnt::KEY_WRITE,
                    ptr::null_mut(),
                    &mut hkey,
                    ptr::null_mut(),
                );
                if status != ERROR_SUCCESS as i32 {
                    return Err(format!("创建协议注册表项失败（错误码 {}）", status));
                }
                let wide_val = super::imp::to_wide(value);
                let wide_name = name.map(super::imp::to_wide);
                let name_ptr = wide_name
                    .as_ref()
                    .map(|v| v.as_ptr())
                    .unwrap_or(ptr::null());
                let write_status = RegSetValueExW(
                    hkey,
                    name_ptr,
                    0,
                    winapi::um::winnt::REG_SZ,
                    wide_val.as_ptr() as LPCVOID as *const u8,
                    (wide_val.len() * 2) as DWORD,
                );
                RegCloseKey(hkey);
                if write_status != ERROR_SUCCESS as i32 {
                    return Err(format!("写入协议注册表值失败（错误码 {}）", write_status));
                }
                Ok(())
            }
        }

        let base_key = format!("Software\\Classes\\{}", crate::config::PROTOCOL_SCHEME);
        let cmd_key = format!("{}\\shell\\open\\command", base_key);
        let exe_str = exe_path.to_string_lossy();
        set_reg_sz(&base_key, None, "URL:Macro Win7 Preview Protocol")?;
        set_reg_sz(&base_key, Some("URL Protocol"), "")?;
        set_reg_sz(&cmd_key, None, &format!("\"{}\" \"%1\"", exe_str))?;
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::build_protected_user_system_sddl;
    use std::path::Path;

    pub fn enable_win7_dpi_awareness() {}

    pub fn show_fatal_chinese_dialog(title: &str, message: &str) {
        eprintln!("[{}] {}", title, message);
    }

    pub fn windows_version_summary() -> String {
        "Non-Windows Host (Test Mode)".to_string()
    }

    pub fn current_user_sid() -> Result<String, String> {
        Ok("S-1-5-21-100000000-200000000-300000000-1001".to_string())
    }

    pub fn apply_strict_user_system_acl(dir: &Path, user_sid: &str) -> Result<String, String> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o700);
            std::fs::set_permissions(dir, perms).map_err(|e| e.to_string())?;
        }
        build_protected_user_system_sddl(user_sid)
    }

    pub fn dpapi_encrypt(plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = b"DPAPI_TEST_V1:".to_vec();
        out.extend_from_slice(plaintext);
        Ok(out)
    }

    pub fn dpapi_decrypt(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
        ciphertext
            .strip_prefix(b"DPAPI_TEST_V1:")
            .map(|b| b.to_vec())
            .ok_or_else(|| "无效的测试凭据密文".to_string())
    }

    pub fn register_custom_protocol_hkcu(_exe_path: &Path) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_protected_sddl_for_system_and_current_sid_only() {
        let sddl =
            build_protected_user_system_sddl("S-1-5-21-123456789-987654321-111111111-1001").unwrap();
        assert_eq!(
            sddl,
            "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;S-1-5-21-123456789-987654321-111111111-1001)"
        );
        assert!(build_protected_user_system_sddl("Everyone").is_err());
    }
}
