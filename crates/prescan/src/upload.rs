use crate::binary_filter;
use crate::secrets::{self, SecretFinding};
use crate::walker;
use anyhow::Result;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const IGNORE_FILE_NAME: &str = ".decruftignore";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadSourceMode {
    GitTracked,
    FilesystemIgnore,
}

#[derive(Debug, Clone, Default)]
pub struct UploadFilterOptions {
    pub include_untracked: bool,
    pub include_binary: bool,
    pub exclude_patterns: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UploadFileEntry {
    pub path: PathBuf,
    pub size_bytes: u64,
    pub tracked: bool,
    pub secret_warnings: Vec<SecretFinding>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UploadPlan {
    pub root: PathBuf,
    pub source_mode: UploadSourceMode,
    pub files: Vec<UploadFileEntry>,
    pub total_bytes: u64,
    pub skipped_links: usize,
    pub skipped_untracked: usize,
    pub skipped_binary: usize,
    pub excluded_count: usize,
    pub used_ignore_file: bool,
}

impl UploadPlan {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }

    pub fn flagged_files(&self) -> Vec<&UploadFileEntry> {
        self.files
            .iter()
            .filter(|f| !f.secret_warnings.is_empty())
            .collect()
    }

    pub fn flagged_count(&self) -> usize {
        self.files
            .iter()
            .filter(|f| !f.secret_warnings.is_empty())
            .count()
    }
}

/// Builds the exact file list that will be archived and uploaded, applying
/// Git-tracked-only defaults (inside a Git repo unless `--include-untracked`),
/// `.decruftignore`, CLI `--exclude` patterns, and local secret detection.
pub fn build_upload_plan(root: &Path, opts: &UploadFilterOptions) -> Result<UploadPlan> {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let (matcher, used_ignore_file) = build_exclude_matcher(&canon_root, &opts.exclude_patterns)?;

    let in_git = is_git_worktree(&canon_root);
    let (source_mode, raw_candidates, tracked_set, skipped_links, skipped_untracked) = if in_git {
        let tracked = git_ls_files(&canon_root, &["ls-files", "-z", "--cached", "--", "."]);
        let untracked = git_ls_files(
            &canon_root,
            &["ls-files", "-z", "--others", "--exclude-standard", "--", "."],
        );
        if !opts.include_untracked {
            let (safe_paths, skipped_links) = filter_safe_paths(&canon_root, tracked.clone());
            let skipped_untracked = untracked
                .into_iter()
                .filter(|p| !is_internal_file(p))
                .count();
            (
                UploadSourceMode::GitTracked,
                safe_paths,
                tracked,
                skipped_links,
                skipped_untracked,
            )
        } else {
            let collected = walker::collect_indexable_files(&canon_root)?;
            (
                UploadSourceMode::FilesystemIgnore,
                collected.paths,
                tracked,
                collected.skipped_links,
                0,
            )
        }
    } else {
        let collected = walker::collect_indexable_files(&canon_root)?;
        (
            UploadSourceMode::FilesystemIgnore,
            collected.paths,
            BTreeSet::new(),
            collected.skipped_links,
            0,
        )
    };

    let mut files = Vec::with_capacity(raw_candidates.len());
    let mut total_bytes = 0u64;
    let mut skipped_binary = 0usize;
    let mut excluded_count = 0usize;

    for rel in raw_candidates {
        if is_internal_file(&rel) {
            continue;
        }
        if let Some(ref gi) = matcher {
            if is_excluded(gi, &canon_root, &rel) {
                excluded_count += 1;
                continue;
            }
        }
        if !opts.include_binary && binary_filter::is_binary_asset_path(&rel) {
            skipped_binary += 1;
            continue;
        }
        let full = canon_root.join(&rel);
        let Ok(meta) = std::fs::symlink_metadata(&full) else {
            continue;
        };
        if !opts.include_binary
            && meta.is_file()
            && meta.len() > 0
            && binary_filter::has_binary_content(&full)
        {
            skipped_binary += 1;
            continue;
        }
        let size_bytes = meta.len();
        total_bytes = total_bytes.saturating_add(size_bytes);
        let secret_warnings = secrets::scan_file_for_secrets(&canon_root, &rel);
        let tracked = tracked_set.contains(&rel);
        files.push(UploadFileEntry {
            path: rel,
            size_bytes,
            tracked,
            secret_warnings,
        });
    }

    Ok(UploadPlan {
        root: canon_root,
        source_mode,
        files,
        total_bytes,
        skipped_links,
        skipped_untracked,
        skipped_binary,
        excluded_count,
        used_ignore_file,
    })
}

fn is_git_worktree(root: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .ok()
        .is_some_and(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true"
        })
}

fn git_ls_files(root: &Path, args: &[&str]) -> BTreeSet<PathBuf> {
    let mut out_set = BTreeSet::new();
    let Ok(output) = Command::new("git").arg("-C").arg(root).args(args).output() else {
        return out_set;
    };
    if !output.status.success() {
        return out_set;
    }
    for raw in output.stdout.split(|&b| b == 0) {
        if raw.is_empty() {
            continue;
        }
        let Ok(s) = std::str::from_utf8(raw) else {
            continue;
        };
        let rel = PathBuf::from(s);
        if rel.is_absolute() {
            continue;
        }
        out_set.insert(rel);
    }
    out_set
}

fn filter_safe_paths(canon_root: &Path, candidates: BTreeSet<PathBuf>) -> (Vec<PathBuf>, usize) {
    let mut regular_files = BTreeSet::new();
    let mut symlinks = BTreeSet::new();

    for rel in candidates {
        if is_internal_file(&rel) {
            continue;
        }
        let full = canon_root.join(&rel);
        let Ok(meta) = std::fs::symlink_metadata(&full) else {
            continue;
        };
        let ft = meta.file_type();
        if ft.is_symlink() {
            symlinks.insert(rel);
        } else if ft.is_file() {
            regular_files.insert(rel);
        }
    }

    let mut paths = regular_files.clone();
    let mut skipped_links = 0usize;
    for path in symlinks {
        let full = canon_root.join(&path);
        let Ok(link_target) = std::fs::read_link(&full) else {
            skipped_links += 1;
            continue;
        };
        if link_target.is_absolute() {
            skipped_links += 1;
            continue;
        }
        let Ok(resolved) = full.canonicalize() else {
            skipped_links += 1;
            continue;
        };
        let Ok(target_rel) = resolved.strip_prefix(canon_root) else {
            skipped_links += 1;
            continue;
        };
        let target_included = regular_files.contains(target_rel)
            || regular_files.iter().any(|f| f.starts_with(target_rel));
        if target_included {
            paths.insert(path);
        } else {
            skipped_links += 1;
        }
    }

    (paths.into_iter().collect(), skipped_links)
}

fn is_internal_file(rel: &Path) -> bool {
    rel.components().any(|c| {
        let s = c.as_os_str();
        s == ".git" || s == ".decruft.json"
    })
}

fn build_exclude_matcher(
    canon_root: &Path,
    patterns: &[String],
) -> Result<(Option<Gitignore>, bool)> {
    let ignore_path = canon_root.join(IGNORE_FILE_NAME);
    let used_ignore_file = ignore_path.is_file();
    if !used_ignore_file && patterns.is_empty() {
        return Ok((None, false));
    }

    let mut builder = GitignoreBuilder::new(canon_root);
    if used_ignore_file {
        let _ = builder.add(&ignore_path);
    }
    for raw in patterns {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            builder.add_line(None, trimmed)?;
        }
    }
    Ok((Some(builder.build()?), used_ignore_file))
}

fn is_excluded(gi: &Gitignore, canon_root: &Path, rel: &Path) -> bool {
    gi.matched_path_or_any_parents(canon_root.join(rel), false)
        .is_ignore()
}
