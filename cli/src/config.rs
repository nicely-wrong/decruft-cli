use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CliConfig {
    pub server: String,
    pub api_key: String,
}

fn non_empty_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl CliConfig {
    pub fn path() -> Result<PathBuf> {
        if let Some(explicit) = non_empty_env("DECRUFT_CONFIG") {
            return Ok(explicit);
        }
        let home = non_empty_env("HOME")
            .or_else(|| non_empty_env("USERPROFILE"))
            .unwrap_or_else(|| PathBuf::from("."));
        Ok(home.join(".decruft").join("credentials.json"))
    }

    pub fn load() -> Result<Option<Self>> {
        let path = Self::path()?;
        if !path.is_file() {
            return Ok(None);
        }
        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        let cfg: Self = serde_json::from_str(&contents)?;
        if cfg.api_key.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(cfg))
    }

    pub fn save(&self) -> Result<PathBuf> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let body = serde_json::to_string_pretty(self)?;
        fs::write(&path, body)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        Ok(path)
    }

    pub fn clear() -> Result<()> {
        let path = Self::path()?;
        if path.is_file() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
