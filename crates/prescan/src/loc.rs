use crate::types::{FileKind, LanguageStat, ScannedFile};
use crate::walker::in_skipped_analysis_dir;
use regex::Regex;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;

pub fn scan_files(root: &Path, relative_paths: &[PathBuf]) -> Vec<ScannedFile> {
    let mut out = Vec::new();
    for rel in relative_paths {
        let rel_path = rel.to_string_lossy().replace('\\', "/");
        if in_skipped_analysis_dir(&rel_path) {
            continue;
        }
        let Some(language) = detect_language(&rel_path) else {
            continue;
        };
        let full = root.join(rel);
        let Ok(meta) = std::fs::metadata(&full) else {
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_READ_BYTES {
            continue;
        }
        let Ok(bytes) = std::fs::read(&full) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let content = String::from_utf8_lossy(&bytes).into_owned();
        let total_loc = count_nonempty_lines(&content);
        let kind = classify_file(&rel_path, &language);
        let cfg_test_line = if language == "rust" && kind == FileKind::Prod {
            find_rust_cfg_test_line(&content)
        } else {
            None
        };
        let prod_loc = match (kind, cfg_test_line) {
            (FileKind::Prod, Some(cutoff)) => count_nonempty_lines_before(&content, cutoff),
            (FileKind::Prod, None) => total_loc,
            _ => 0,
        };
        out.push(ScannedFile {
            rel_path,
            language,
            kind,
            total_loc,
            prod_loc,
            content,
        });
    }
    out.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    out
}

pub fn summarize_languages(files: &[ScannedFile]) -> Vec<LanguageStat> {
    let mut map: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut total_prod = 0usize;
    for file in files {
        if file.kind != FileKind::Prod || file.prod_loc == 0 {
            continue;
        }
        total_prod += file.prod_loc;
        let entry = map.entry(file.language.clone()).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += file.prod_loc;
    }
    let mut stats: Vec<LanguageStat> = map
        .into_iter()
        .map(|(language, (files, prod_loc))| LanguageStat {
            language,
            files,
            prod_loc,
            share_pct: if total_prod > 0 {
                ((prod_loc as f32 / total_prod as f32) * 1000.0).round() / 10.0
            } else {
                0.0
            },
        })
        .collect();
    stats.sort_by_key(|b| std::cmp::Reverse(b.prod_loc));
    stats
}

pub fn detect_language(rel: &str) -> Option<String> {
    let raw_name = rel.rsplit('/').next().unwrap_or("");
    if matches!(raw_name, "DESCRIPTION" | "NAMESPACE" | "Makefile" | "GNUmakefile") {
        return Some("manifest".into());
    }
    let lower = rel.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or("");
    if name == "dockerfile" || name.starts_with("dockerfile.") {
        return Some("dockerfile".into());
    }
    if name == ".env.example" || name == ".env.sample" || name == ".env.template" {
        return Some("env".into());
    }
    if matches!(
        name,
        "cargo.toml"
            | "package.json"
            | "pyproject.toml"
            | "requirements.txt"
            | "go.mod"
            | "gemfile"
            | "composer.json"
            | "pubspec.yaml"
            | "mix.exs"
            | "package.swift"
            | "build.zig"
            | "cmakelists.txt"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "flake.nix"
            | "build.sbt"
    ) {
        return Some("manifest".into());
    }
    let ext = name.rsplit('.').next()?;
    let lang = match ext {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "svelte" => "svelte",
        "vue" => "vue",
        "astro" => "astro",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "scala" | "sc" => "scala",
        "php" => "php",
        "rb" | "erb" => "ruby",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "csharp",
        "swift" => "swift",
        "dart" => "dart",
        "ex" | "exs" => "elixir",
        "zig" => "zig",
        "lua" => "lua",
        "sol" => "solidity",
        "tf" | "hcl" => "terraform",
        "sql" => "sql",
        "json" if is_interesting_json(&lower) => "json",
        "yaml" | "yml" if is_interesting_yaml(&lower) => "yaml",
        "toml" if is_interesting_toml(&lower) => "toml",
        "conf" | "nginx" => "deploy",
        "sh" | "bash" | "zsh" => "shell",
        _ => return None,
    };
    Some(lang.into())
}

fn is_interesting_json(lower: &str) -> bool {
    lower.contains("openapi")
        || lower.contains("swagger")
        || lower.ends_with("package.json")
        || lower.contains("tsconfig")
}

fn is_interesting_yaml(lower: &str) -> bool {
    lower.contains("docker-compose")
        || lower.contains("compose")
        || lower.contains("deploy")
        || lower.contains("k8s")
        || lower.contains("helm")
        || lower.contains("openapi")
        || lower.contains("swagger")
        || lower.contains("github/workflows")
}

fn is_interesting_toml(lower: &str) -> bool {
    lower.ends_with("cargo.toml") || lower.contains("deploy") || lower.contains("config")
}

fn classify_file(rel: &str, language: &str) -> FileKind {
    if matches!(language, "dockerfile" | "deploy")
        || rel.starts_with("deploy/")
        || rel.starts_with("infra/")
        || rel.starts_with("k8s/")
        || rel.contains("docker-compose")
        || rel.contains("compose.")
    {
        return FileKind::Deploy;
    }
    if language == "sql"
        && (rel.contains("migration") || rel.contains("alembic") || rel.contains("schema"))
    {
        return FileKind::Migration;
    }
    if (language == "json" || language == "yaml")
        && (rel.contains("openapi") || rel.contains("swagger"))
    {
        return FileKind::Spec;
    }
    if matches!(language, "manifest" | "toml" | "yaml" | "json" | "env") {
        return FileKind::Config;
    }
    if test_regex().is_match(rel) {
        return FileKind::Test;
    }
    if gen_regex().is_match(rel) {
        return FileKind::Generated;
    }
    if language == "shell" || language == "sql" {
        return FileKind::Other;
    }
    FileKind::Prod
}

fn test_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|/)(?:__tests__|tests|test|testing|e2e|fixtures|__mocks__|mocks)/|(?:^|/)[^/]+\.(?:test|spec|fixture|mock)\.[a-z0-9]+$|(?:^|/)(?:test_[^/]+|[^/]+_tests?)\.(?:rs|go|py|sh)$",
        )
        .expect("valid test regex")
    })
}

fn gen_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(?:^|/)(?:generated|__generated__|codegen|migrations|public/vendor|static/vendor)/|(?:^|/)[^/]+\.(?:gen|generated|pb|min|bundle)\.[a-z0-9]+$|(?:^|/)[^/]+\.config\.[cm]?[jt]s$",
        )
        .expect("valid gen regex")
    })
}

fn find_rust_cfg_test_line(content: &str) -> Option<usize> {
    for (idx, line) in content.lines().enumerate() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            return Some(idx + 1);
        }
    }
    None
}

fn count_nonempty_lines(content: &str) -> usize {
    content.lines().filter(|l| !l.trim().is_empty()).count()
}

fn count_nonempty_lines_before(content: &str, cutoff_1based: usize) -> usize {
    content
        .lines()
        .take(cutoff_1based.saturating_sub(1))
        .filter(|l| !l.trim().is_empty())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_and_kind_classification() {
        assert_eq!(detect_language("src/main.rs").as_deref(), Some("rust"));
        assert_eq!(detect_language("web/App.tsx").as_deref(), Some("tsx"));
        assert_eq!(detect_language("Dockerfile.prod").as_deref(), Some("dockerfile"));
        assert_eq!(detect_language("README.md"), None);

        assert_eq!(classify_file("src/main.rs", "rust"), FileKind::Prod);
        assert_eq!(classify_file("src/foo.test.ts", "typescript"), FileKind::Test);
        assert_eq!(classify_file("generated/schema.ts", "typescript"), FileKind::Generated);
        assert_eq!(classify_file("Dockerfile", "dockerfile"), FileKind::Deploy);
        assert_eq!(classify_file("Cargo.toml", "manifest"), FileKind::Config);
    }

    #[test]
    fn rust_cfg_test_lines_excluded_from_prod_loc() {
        let dir = std::env::temp_dir().join(format!("decruft-loc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn it_works() { assert_eq!(super::add(1, 2), 3); }\n}\n",
        )
        .unwrap();

        let files = scan_files(&dir, &[PathBuf::from("src/lib.rs")]);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].prod_loc, 3);
        assert_eq!(files[0].total_loc, 8);

        let langs = summarize_languages(&files);
        assert_eq!(langs.len(), 1);
        assert_eq!(langs[0].language, "rust");
        assert_eq!(langs[0].prod_loc, 3);
        assert_eq!(langs[0].share_pct, 100.0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
