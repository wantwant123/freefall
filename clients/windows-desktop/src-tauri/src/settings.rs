use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::process::Command;

#[derive(Deserialize, Serialize, Clone)]
pub struct Profile {
    pub vendor: String,
    pub model: String,
    pub url: String,
    #[serde(default)]
    key: String,
}

impl Profile {
    pub fn demo() -> Self {
        Self {
            vendor: "fake".into(),
            model: "demo".into(),
            url: String::new(),
            key: String::new(),
        }
    }

    pub fn spec(&self) -> String {
        format!("{}:{}", self.vendor, self.model)
    }

    pub fn public(&self) -> Value {
        json!({"vendor":self.vendor, "model":self.model, "url":self.url, "saved":!self.key.is_empty()})
    }

    pub fn resolve(mut self, reuse: bool, listing: bool) -> Result<Self, String> {
        if self.vendor == "fake" {
            return Ok(Self::demo());
        }
        if !matches!(
            self.vendor.as_str(),
            "openai" | "openai-compatible" | "openrouter" | "gemini" | "anthropic" | "ollama" | "deepseek"
        ) {
            return Err("未知的模型服务".into());
        }
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        let parsed = url::Url::parse(&self.url).map_err(|_| "请填写完整的 API 地址")?;
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || parsed.host().is_none()
            || self.url.contains(['\\', '@'])
            || self.url.chars().any(char::is_whitespace)
            || !self.url.starts_with(&format!("{}://", parsed.scheme()))
        {
            return Err("API 地址不能含凭据、空格、查询参数或片段".into());
        }
        let local = matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(parsed.scheme() == "https" || local && parsed.scheme() == "http") {
            return Err("仅本机服务可使用 HTTP，远程地址请使用 HTTPS".into());
        }
        self.key = self.key.trim().to_owned();
        if reuse && self.key.is_empty() {
            let old = load()?.ok_or("请重新填写 API Key")?;
            if old.vendor != self.vendor || old.url != self.url {
                return Err("服务地址已变化，请重新填写 API Key".into());
            }
            self.key = old.key;
        }
        if self.key.chars().any(char::is_control) || (!local && self.key.is_empty()) {
            return Err("请填写有效的 API Key".into());
        }
        self.model = self.model.trim().to_owned();
        if listing {
            self.model = "list".into();
        }
        if self.model.is_empty()
            || self.model.len() > 256
            || self.model.chars().any(char::is_control)
            || self.model.contains(['?', '#', '\\'])
            || self.model.contains("..")
        {
            return Err("请检查模型名称".into());
        }
        Ok(self)
    }

    pub fn command(&self, action: &str) -> Result<Command, String> {
        let path = std::env::current_exe().map_err(|_| "无法定位应用")?;
        let python = path
            .parent()
            .ok_or("安装目录无效")?
            .join("runtime/brain/python/python.exe");
        #[cfg(test)]
        let python = std::env::var_os("FREEFALL_TEST_PYTHON")
            .map(std::path::PathBuf::from)
            .unwrap_or(python);
        if !python.is_file() {
            return Err("找不到内置 Python，请重新安装完整的 Windows 安装包。".into());
        }
        let mut cmd = Command::new(&python);
        cmd.current_dir(python.parent().unwrap())
            .args(["-I", "-B", "-X", "utf8", "-m", "freefall.desktop", action]);
        for (name, _) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            if upper.starts_with("FREEFALL_") || upper.ends_with("_API_KEY") {
                cmd.env_remove(name);
            }
        }
        cmd.env("FREEFALL_DESKTOP_MODEL", self.spec())
            .env("FREEFALL_DESKTOP_URL", &self.url)
            .env("FREEFALL_DESKTOP_KEY", &self.key);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        Ok(cmd)
    }
}

#[cfg(windows)]
pub use vault::{load, save};

#[cfg(windows)]
mod vault {
    use super::Profile;
    use windows_sys::Win32::Security::Credentials::*;
    #[cfg(not(test))]
    const TARGET: &str = "Freefall Desktop/model/v1\0";
    #[cfg(test)]
    const TARGET: &str = "Freefall Desktop/test-fixture/v1\0";

    pub fn load() -> Result<Option<Profile>, String> {
        let name: Vec<_> = TARGET.encode_utf16().collect();
        let mut ptr = std::ptr::null_mut();
        // Credential Manager owns this buffer until CredFree. Deserialize into
        // owned strings while it is live. Never return the key through IPC.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                if std::io::Error::last_os_error().raw_os_error() == Some(1168) {
                    return Ok(None);
                }
                return Err("无法读取 Windows 凭据管理器".into());
            }
            let cred = &*ptr;
            let bytes = if cred.CredentialBlob.is_null() {
                &[][..]
            } else {
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
            };
            let result = serde_json::from_slice(bytes).map_err(|_| "模型配置已损坏，请重新保存".to_string());
            CredFree(ptr.cast());
            result.map(Some)
        }
    }

    #[test]
    fn credential_round_trip() {
        assert!(load().unwrap().is_none());
        let original = Profile {
            vendor: "openai-compatible".into(),
            model: "视觉模型".into(),
            url: "https://example.org/v1".into(),
            key: "test-only".into(),
        };
        save(&original).unwrap();
        let restored = load();
        let name: Vec<_> = TARGET.encode_utf16().collect();
        // Only the new test-only record, never the actual model.
        assert_ne!(unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) }, 0);
        let saved = restored.unwrap().unwrap();
        assert_eq!(saved.key, original.key);
        assert_eq!(saved.public(), original.public());
    }

    pub fn save(profile: &Profile) -> Result<(), String> {
        let mut name: Vec<_> = TARGET.encode_utf16().collect();
        let mut data = serde_json::to_vec(profile).map_err(|_| "无法编码配置")?;
        if data.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
            return Err("配置超过 Windows 凭据容量，请缩短密钥或地址".into());
        }
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlob: data.as_mut_ptr(),
            CredentialBlobSize: data.len() as u32,
            ..Default::default()
        };
        // Both backing buffers stay alive for the synchronous write.
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            return Err("无法写入 Windows 凭据管理器".into());
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn load() -> Result<Option<Profile>, String> {
    Ok(None)
}
#[cfg(not(windows))]
pub fn save(_: &Profile) -> Result<(), String> {
    Err("请在 Windows 上保存配置".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_private_and_remote_http_is_refused() {
        let mut p = Profile {
            vendor: "openai-compatible".into(),
            model: "test".into(),
            url: "http://localhost:11434/v1".into(),
            key: "test-credential".into(),
        };
        assert!(!p.public().to_string().contains("test-credential"));
        assert!(p.clone().resolve(false, false).is_ok());
        for address in [
            "http://example.com",
            "https://user@example.com",
            "https://example.com/?token=test",
        ] {
            p.url = address.into();
            assert!(p.clone().resolve(false, false).is_err());
        }
    }
}
