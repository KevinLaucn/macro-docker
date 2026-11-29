use crate::config::DATA_ROOT_WIN;
use crate::win32_security::{
    apply_strict_user_system_acl, current_user_sid, dpapi_decrypt, dpapi_encrypt,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPersistentState {
    pub onboarding_completed: bool,
    pub backend_url: String,
    pub boot_count: u64,
    pub gate1_probe_value: String,
    pub custom_protocol_registered: bool,
    pub selected_link_id: Option<String>,
}

impl Default for AppPersistentState {
    fn default() -> Self {
        Self {
            onboarding_completed: false,
            backend_url: String::new(),
            boot_count: 0,
            gate1_probe_value: String::new(),
            custom_protocol_registered: false,
            selected_link_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAuthSession {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MailOfflineCache {
    pub updated_at_epoch_ms: u64,
    pub links: Vec<serde_json::Value>,
    pub threads_by_view: BTreeMap<String, Vec<serde_json::Value>>,
    pub thread_messages: BTreeMap<String, Vec<serde_json::Value>>,
}

#[derive(Debug, Clone)]
pub struct IsolatedStorage {
    pub user_sid: String,
    pub user_root: PathBuf,
    pub webview_profile_dir: PathBuf,
    pub store_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub effective_acl_sddl: String,
}

impl IsolatedStorage {
    /// Initializes `D:\MacroData-Win7\<Windows SID>` on Windows without any fallback directory.
    pub fn initialize_production_win7() -> Result<Self, String> {
        let sid = current_user_sid()?;
        Self::initialize_under_root(Path::new(DATA_ROOT_WIN), &sid)
    }

    /// Initializes `<base_root>\<sid>` strictly: never touches `D:\MacroData` or `%APPDATA%`,
    /// and returns a Simplified Chinese actionable error when the drive or directory is unavailable.
    pub fn initialize_under_root(base_root: &Path, user_sid: &str) -> Result<Self, String> {
        // Verify drive / parent root availability before creating subdirectories (no silent fallback!).
        if let Some(prefix_parent) = base_root.parent() {
            if !prefix_parent.as_os_str().is_empty() && !prefix_parent.is_dir() {
                return Err(format!(
                    "无法初始化专属数据目录 {}：未检测到可用的磁盘分区（{}）。\n\n为严格保护数据隔离，Macro Win7 Preview 不会自动切换到 C 盘或现有客户端目录，程序即将退出。",
                    base_root.display(),
                    prefix_parent.display()
                ));
            }
        }

        if let Err(err) = fs::create_dir_all(base_root) {
            return Err(format!(
                "无法创建 Win7 试验版数据根目录 {}：{}\n\n请确认 D 盘存在、可写且剩余空间充足。程序不会静默切换目录。",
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

        let effective_acl_sddl = apply_strict_user_system_acl(&user_root, user_sid)?;

        let webview_profile_dir = user_root.join("webview2-profile");
        let store_dir = user_root.join("store");
        let logs_dir = user_root.join("logs");
        for sub in [&webview_profile_dir, &store_dir, &logs_dir] {
            fs::create_dir_all(sub).map_err(|e| {
                format!("无法初始化子目录 {}：{}", sub.display(), e)
            })?;
        }

        // Probe actual write/read capability on store_dir immediately.
        let probe_path = store_dir.join(".write_probe");
        atomic_write_bytes(&probe_path, b"ok")?;
        let _ = fs::remove_file(&probe_path);

        Ok(Self {
            user_sid: user_sid.to_string(),
            user_root,
            webview_profile_dir,
            store_dir,
            logs_dir,
            effective_acl_sddl,
        })
    }

    pub fn record_boot_and_load_state(&self) -> Result<AppPersistentState, String> {
        let mut state: AppPersistentState = self
            .read_json("app_state.json")?
            .unwrap_or_default();
        state.boot_count = state.boot_count.saturating_add(1);
        self.write_json("app_state.json", &state)?;
        Ok(state)
    }

    pub fn load_state(&self) -> Result<AppPersistentState, String> {
        Ok(self.read_json("app_state.json")?.unwrap_or_default())
    }

    pub fn save_state(&self, state: &AppPersistentState) -> Result<(), String> {
        self.write_json("app_state.json", state)
    }

    pub fn save_session(&self, session: &StoredAuthSession) -> Result<(), String> {
        let raw = serde_json::to_vec(session).map_err(|e| format!("序列化会话失败：{}", e))?;
        let encrypted = dpapi_encrypt(&raw)?;
        atomic_write_bytes(&self.store_dir.join("session.dpapi"), &encrypted)
    }

    pub fn load_session(&self) -> Result<Option<StoredAuthSession>, String> {
        let path = self.store_dir.join("session.dpapi");
        if !path.exists() {
            return Ok(None);
        }
        let encrypted = fs::read(&path).map_err(|e| format!("读取会话文件失败：{}", e))?;
        let decrypted = dpapi_decrypt(&encrypted)?;
        let session = serde_json::from_slice(&decrypted)
            .map_err(|e| format!("解析加密会话数据失败：{}", e))?;
        Ok(Some(session))
    }

    pub fn clear_session(&self) -> Result<(), String> {
        let path = self.store_dir.join("session.dpapi");
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("清理会话凭据失败：{}", e))?;
        }
        Ok(())
    }

    pub fn load_mail_cache(&self) -> Result<MailOfflineCache, String> {
        Ok(self.read_json("mail_cache.json")?.unwrap_or_default())
    }

    pub fn save_mail_cache(&self, cache: &MailOfflineCache) -> Result<(), String> {
        self.write_json("mail_cache.json", cache)
    }

    pub fn read_json<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, String> {
        let path = self.store_dir.join(name);
        if !path.exists() {
            return Ok(None);
        }
        let bytes = fs::read(&path).map_err(|e| format!("读取 {} 失败：{}", name, e))?;
        let parsed =
            serde_json::from_slice(&bytes).map_err(|e| format!("解析 {} 失败：{}", name, e))?;
        Ok(Some(parsed))
    }

    pub fn write_json<T: Serialize>(&self, name: &str, value: &T) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(value)
            .map_err(|e| format!("序列化 {} 失败：{}", name, e))?;
        atomic_write_bytes(&self.store_dir.join(name), &bytes)
    }

    pub fn append_diagnostic_log(&self, level: &str, message: &str) {
        let log_file = self.logs_dir.join("win7-client.log");
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let line = format!("[{}] [{}] {}\n", ts, level, message);
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(log_file) {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .ok_or_else(|| "无效的目标文件路径".to_string())?;
    let tmp_name = format!(
        ".{}.tmp.{}",
        target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("data"),
        Uuid::new_v4()
    );
    let tmp_path = parent.join(tmp_name);
    {
        let mut file = fs::File::create(&tmp_path)
            .map_err(|e| format!("无法写入临时文件 {}：{}", tmp_path.display(), e))?;
        file.write_all(bytes)
            .map_err(|e| format!("写入数据失败：{}", e))?;
        file.sync_all()
            .map_err(|e| format!("刷盘同步失败：{}", e))?;
    }
    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("原子替换文件 {} 失败：{}", target.display(), err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_silent_fallback_when_drive_missing() {
        let missing = Path::new("/nonexistent_win7_drive_root_xyz/MacroData-Win7");
        let err = IsolatedStorage::initialize_under_root(
            missing,
            "S-1-5-21-1000-2000-3000-1001",
        )
        .unwrap_err();
        assert!(err.contains("不会自动切换") || err.contains("不会静默切换"));
    }

    #[test]
    fn persists_state_encrypted_session_and_survives_restart() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("MacroData-Win7");
        let sid = crate::win32_security::current_user_sid().unwrap();

        let store1 = IsolatedStorage::initialize_under_root(&base, &sid).unwrap();
        let mut st1 = store1.record_boot_and_load_state().unwrap();
        assert_eq!(st1.boot_count, 1);
        st1.gate1_probe_value = "重启持久化验证通过-001".to_string();
        store1.save_state(&st1).unwrap();

        store1
            .save_session(&StoredAuthSession {
                access_token: "acc_tok".to_string(),
                refresh_token: "ref_tok".to_string(),
                user_id: "usr_1".to_string(),
                email: "tester@example.com".to_string(),
            })
            .unwrap();

        // Simulate app restart
        let store2 = IsolatedStorage::initialize_under_root(&base, &sid).unwrap();
        let st2 = store2.record_boot_and_load_state().unwrap();
        assert_eq!(st2.boot_count, 2);
        assert_eq!(st2.gate1_probe_value, "重启持久化验证通过-001");
        let sess = store2.load_session().unwrap().unwrap();
        assert_eq!(sess.email, "tester@example.com");
    }
}
