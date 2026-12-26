use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const LINK_FILE_NAME: &str = ".decruft.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectLink {
    pub project_id: String,
    pub name: String,
    #[serde(default)]
    pub server: String,
}

pub fn link_path(root: &Path) -> PathBuf {
    root.join(LINK_FILE_NAME)
}

pub fn load(root: &Path) -> Result<Option<ProjectLink>> {
    let path = link_path(root);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)
        .with_context(|| format!("Reading {}", path.display()))?;
    let parsed: ProjectLink = serde_json::from_str(&raw)
        .with_context(|| format!("Parsing {}", path.display()))?;
    if parsed.project_id.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(parsed))
}

pub fn save(root: &Path, link: &ProjectLink) -> Result<PathBuf> {
    let path = link_path(root);
    let body = serde_json::to_string_pretty(link)?;
    std::fs::write(&path, format!("{body}\n"))
        .with_context(|| format!("Writing {}", path.display()))?;
    Ok(path)
}

pub fn remove(root: &Path) -> Result<()> {
    let path = link_path(root);
    if path.is_file() {
        std::fs::remove_file(&path).with_context(|| format!("Removing {}", path.display()))?;
    }
    Ok(())
}
