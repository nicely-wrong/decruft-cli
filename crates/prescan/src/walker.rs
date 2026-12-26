use anyhow::Result;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub const SKIP_ANALYSIS_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".svelte-kit",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    "vendor",
    ".yarn",
    "coverage",
    ".gradle",
    "Pods",
    "_build",
    ".dart_tool",
    "DerivedData",
    "obj",
    ".zig-cache",
    "zig-out",
    "third_party",
];

pub struct CollectedPaths {
    pub paths: Vec<PathBuf>,
    pub skipped_links: usize,
}

/// Collects all files that will be archived and indexed.
pub fn collect_indexable_files(root: &Path) -> Result<CollectedPaths> {
    let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut regular_files = BTreeSet::new();
    let mut symlinks = BTreeSet::new();

    let walk = ignore::WalkBuilder::new(root)
        .hidden(false)
        .ignore(false)
        .git_ignore(true)
        .git_exclude(true)
        .git_global(false)
        .require_git(false)
        .follow_links(false)
        .filter_entry(|entry| {
            let name = entry.file_name();
            name != ".git" && name != ".decruft.json"
        })
        .build();

    for entry in walk {
        let entry = entry?;
        if entry.path() == root {
            continue;
        }
        let Some(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_file() || ft.is_symlink() {
            let relative = entry.path().strip_prefix(root)?.to_path_buf();
            if relative.to_str().is_none() {
                continue;
            }
            if ft.is_symlink() {
                symlinks.insert(relative);
            } else {
                regular_files.insert(relative);
            }
        }
    }

    let mut paths = regular_files.clone();
    let mut skipped_links = 0usize;
    for path in symlinks {
        let full = root.join(&path);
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
        let Ok(target_rel) = resolved.strip_prefix(&canon_root) else {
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

    Ok(CollectedPaths {
        paths: paths.into_iter().collect(),
        skipped_links,
    })
}

pub fn in_skipped_analysis_dir(rel_path: &str) -> bool {
    rel_path
        .split('/')
        .any(|segment| SKIP_ANALYSIS_DIRS.contains(&segment))
}
