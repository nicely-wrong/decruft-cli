use regex::Regex;
use serde::Serialize;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

const MAX_SCAN_BYTES: u64 = 512 * 1024;
const MAX_CONTENT_FINDINGS_PER_FILE: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct SecretFinding {
    pub rule: String,
    pub line: Option<usize>,
}

struct ContentRule {
    name: &'static str,
    regex: Regex,
    check_placeholder: bool,
}

fn content_rules() -> &'static [ContentRule] {
    static RULES: OnceLock<Vec<ContentRule>> = OnceLock::new();
    RULES.get_or_init(|| {
        let defs: &[(&str, &str, bool)] = &[
            (
                "Private key block",
                r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY-----",
                false,
            ),
            (
                "AWS access key ID",
                r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
                false,
            ),
            (
                "GitHub token",
                r"\b(?:ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,}|gh[ousr]_[A-Za-z0-9]{36})\b",
                false,
            ),
            (
                "Stripe live key",
                r"\b(?:sk_live_|rk_live_)[0-9A-Za-z]{20,}\b",
                false,
            ),
            (
                "AI provider API key",
                r"\b(?:sk-proj-[A-Za-z0-9_-]{20,}|sk-ant-api[0-9]{2}-[A-Za-z0-9_-]{20,})\b",
                false,
            ),
            (
                "Slack token",
                r"\bxox[baprs]-[0-9A-Za-z-]{10,}\b",
                false,
            ),
            (
                "Google API key",
                r"\bAIza[0-9A-Za-z_-]{35}\b",
                false,
            ),
            (
                "Database URL with credentials",
                r"\b(?:postgres(?:ql)?|mysql|mariadb|mongodb(?:\+srv)?|redis|rediss|amqp|amqps)://[^/\s:@]+:[^/\s@]{4,}@[^/\s]+",
                true,
            ),
            (
                "Hardcoded secret assignment",
                r#"(?i)\b(?:api_key|apikey|api_secret|access_token|auth_token|secret_key|private_key|client_secret|db_password|database_password|aws_secret_access_key|jwt_secret)\b\s*[:=]\s*["'][A-Za-z0-9/+=._-]{16,}["']"#,
                true,
            ),
        ];
        defs.iter()
            .filter_map(|(name, pat, check_placeholder)| {
                Regex::new(pat).ok().map(|regex| ContentRule {
                    name,
                    regex,
                    check_placeholder: *check_placeholder,
                })
            })
            .collect()
    })
}

/// Scans a single file for likely secret filenames or high-confidence secret patterns.
/// Never records or returns matched secret values.
pub fn scan_file_for_secrets(root: &Path, rel: &Path) -> Vec<SecretFinding> {
    let mut findings = Vec::new();
    if let Some(reason) = sensitive_path_reason(rel) {
        findings.push(SecretFinding {
            rule: reason.to_owned(),
            line: None,
        });
    }

    let full = root.join(rel);
    let Ok(meta) = std::fs::symlink_metadata(&full) else {
        return findings;
    };
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_SCAN_BYTES {
        return findings;
    }

    let Ok(mut file) = File::open(&full) else {
        return findings;
    };
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_SCAN_BYTES) as usize);
    if file.read_to_end(&mut bytes).is_err() {
        return findings;
    }
    let sample_len = bytes.len().min(8192);
    if bytes[..sample_len].contains(&0) {
        return findings;
    }

    let text = String::from_utf8_lossy(&bytes);
    let rules = content_rules();
    let mut content_hits = 0usize;

    for (idx, line) in text.lines().enumerate() {
        if line.len() > 2048 {
            continue;
        }
        for rule in rules {
            if !rule.regex.is_match(line) {
                continue;
            }
            if rule.check_placeholder && looks_like_placeholder(line) {
                continue;
            }
            findings.push(SecretFinding {
                rule: rule.name.to_owned(),
                line: Some(idx + 1),
            });
            content_hits += 1;
            if content_hits >= MAX_CONTENT_FINDINGS_PER_FILE {
                return findings;
            }
            break;
        }
    }

    findings
}

fn sensitive_path_reason(rel: &Path) -> Option<&'static str> {
    let name = rel.file_name()?.to_string_lossy().to_ascii_lowercase();
    if is_example_or_template(&name) {
        return None;
    }

    if name == ".env" || name.starts_with(".env.") {
        return Some("Environment file (.env)");
    }

    if matches!(
        name.as_str(),
        "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa" | "id_ed25519_sk" | "id_ecdsa_sk"
    ) {
        return Some("SSH private key file");
    }

    if matches!(
        name.as_str(),
        ".npmrc"
            | ".pypirc"
            | ".netrc"
            | "_netrc"
            | ".htpasswd"
            | ".pgpass"
            | ".my.cnf"
            | "kubeconfig"
    ) {
        return Some("Credential configuration file");
    }

    if let Some(ext) = rel.extension().and_then(|e| e.to_str()) {
        let ext = ext.to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "pem" | "key" | "p12" | "pfx" | "jks" | "keystore" | "ppk" | "der" | "pkcs8"
        ) {
            return Some("Private key or certificate file");
        }
        if matches!(ext.as_str(), "json" | "yaml" | "yml" | "toml")
            && (name == "credentials.json"
                || name.starts_with("client_secret")
                || name.starts_with("service-account")
                || name.starts_with("service_account")
                || name.contains("secret"))
        {
            return Some("Secrets or credentials config file");
        }
    }

    None
}

fn is_example_or_template(lower_name: &str) -> bool {
    lower_name.ends_with(".example")
        || lower_name.ends_with(".sample")
        || lower_name.ends_with(".template")
        || lower_name.ends_with(".dist")
        || lower_name.ends_with(".schema")
        || lower_name.ends_with(".defaults")
        || lower_name.contains(".example.")
        || lower_name.contains(".sample.")
        || lower_name.contains(".template.")
        || lower_name.contains("fixture")
        || lower_name.contains("mock")
}

fn looks_like_placeholder(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "example",
        "placeholder",
        "changeme",
        "change_me",
        "your_",
        "your-",
        "replace_me",
        "dummy",
        "fake_",
        "xxxx",
        "redacted",
        "<password>",
        "<secret>",
        "<token>",
        "${",
        "process.env",
        "std::env",
        "os.environ",
    ];
    MARKERS.iter().any(|m| lower.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_sensitive_paths_and_ignores_examples() {
        assert!(sensitive_path_reason(Path::new(".env")).is_some());
        assert!(sensitive_path_reason(Path::new(".env.production")).is_some());
        assert!(sensitive_path_reason(Path::new(".env.example")).is_none());
        assert!(sensitive_path_reason(Path::new("keys/id_ed25519")).is_some());
        assert!(sensitive_path_reason(Path::new("certs/server.pem")).is_some());
        assert!(sensitive_path_reason(Path::new("src/config.rs")).is_none());
    }

    #[test]
    fn flags_hardcoded_secrets_but_skips_placeholders() {
        let dir = std::env::temp_dir().join(format!("decruft-sec-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let real_like = dir.join("config.ts");
        std::fs::write(
            &real_like,
            "export const url = \"postgres://admin:m9Xk2Qp7Lz4Wv8@db.internal:5432/app\";\n",
        )
        .unwrap();
        let hits = scan_file_for_secrets(&dir, Path::new("config.ts"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].line, Some(1));

        let placeholder = dir.join("sample.ts");
        std::fs::write(
            &placeholder,
            "export const url = \"postgres://user:changeme_placeholder@localhost:5432/app\";\n",
        )
        .unwrap();
        let skipped = scan_file_for_secrets(&dir, Path::new("sample.ts"));
        assert!(skipped.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
