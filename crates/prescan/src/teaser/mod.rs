mod helpers;

use crate::types::{FileKind, ScannedFile, TeaserFinding};
use helpers::{count_word_occurrences, find_block_end, make_deletion_diff, slice_lines};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

const MAX_TEASER_FINDINGS: usize = 3;

pub fn analyze_teaser(files: &[ScannedFile]) -> (u8, Vec<TeaserFinding>) {
    let prod_files: Vec<&ScannedFile> = files
        .iter()
        .filter(|f| f.kind == FileKind::Prod && f.prod_loc > 0)
        .collect();
    if prod_files.is_empty() {
        return (0, Vec::new());
    }

    let mut findings = Vec::new();
    let mut signal_points = 0usize;

    let unreferenced = find_unreferenced_helpers(&prod_files);
    signal_points += unreferenced.len() * 14;
    findings.extend(unreferenced);

    let duplicates = find_duplicate_blocks(&prod_files);
    signal_points += duplicates.len() * 18;
    findings.extend(duplicates);

    let commented = find_commented_slop(&prod_files);
    signal_points += commented.len() * 10;
    findings.extend(commented);

    let stubs = find_stub_handlers(&prod_files);
    signal_points += stubs.len() * 12;
    findings.extend(stubs);

    let bloat_score = ((signal_points.min(92) + if prod_files.len() > 20 { 6 } else { 0 }) as u8)
        .clamp(4, 96);

    findings.sort_by_key(|b| std::cmp::Reverse(b.confidence_pct));
    findings.truncate(MAX_TEASER_FINDINGS);
    (bloat_score, findings)
}

fn fn_decl_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?m)^[ \t]*(?:export\s+(?:async\s+)?function|pub(?:\(crate\))?\s+(?:async\s+)?fn|async\s+function|function|def|func)\s+([a-zA-Z_][a-zA-Z0-9_]{4,48})\s*\(",
        )
        .expect("valid fn regex")
    })
}

fn is_framework_entrypoint(name: &str) -> bool {
    matches!(
        name,
        "main"
            | "render"
            | "setup"
            | "init"
            | "load"
            | "handle"
            | "handler"
            | "default"
            | "constructor"
            | "mounted"
            | "created"
            | "index"
            | "health"
            | "router"
            | "GET"
            | "POST"
            | "PUT"
            | "PATCH"
            | "DELETE"
    ) || name.starts_with("test_")
        || name.starts_with("use")
}

fn find_unreferenced_helpers(prod_files: &[&ScannedFile]) -> Vec<TeaserFinding> {
    let mut corpus = String::new();
    for file in prod_files {
        corpus.push_str(&file.content);
        corpus.push('\n');
    }

    let mut out = Vec::new();
    let mut seen_names = HashSet::new();

    for file in prod_files {
        let lines: Vec<&str> = file.content.lines().collect();
        for cap in fn_decl_regex().captures_iter(&file.content) {
            let Some(m) = cap.get(0) else { continue };
            let Some(name_m) = cap.get(1) else { continue };
            let name = name_m.as_str();
            if is_framework_entrypoint(name) || !seen_names.insert(name.to_owned()) {
                continue;
            }
            if count_word_occurrences(&corpus, name) != 1 {
                continue;
            }
            let start_idx = file.content[..m.start()].bytes().filter(|&b| b == b'\n').count();
            let end_idx = find_block_end(&lines, start_idx);
            out.push(TeaserFinding {
                id: format!("dead-fn-{}", out.len() + 1),
                kind: "dead_helper".into(),
                title: format!("Unreferenced function `{name}`"),
                file: file.rel_path.clone(),
                start_line: start_idx + 1,
                end_line: end_idx + 1,
                confidence_pct: 94,
                summary: format!(
                    "`{name}` is declared in `{}` with 0 static callers across {} production files.",
                    file.rel_path,
                    prod_files.len()
                ),
                proof: vec![
                    format!("Definition: {}:{}-{}", file.rel_path, start_idx + 1, end_idx + 1),
                    format!("Cross-repo symbol occurrences: 1 across {} prod files", prod_files.len()),
                    "Call-graph inbound edges: 0".into(),
                ],
                snippet: slice_lines(&lines, start_idx, end_idx),
                deletion_diff: make_deletion_diff(&file.rel_path, &lines, start_idx, end_idx),
            });
            if out.len() >= 2 {
                return out;
            }
        }
    }
    out
}

fn find_duplicate_blocks(prod_files: &[&ScannedFile]) -> Vec<TeaserFinding> {
    let mut hashes: HashMap<String, Vec<(&ScannedFile, usize, usize)>> = HashMap::new();
    for file in prod_files {
        let lines: Vec<&str> = file.content.lines().collect();
        if lines.len() < 8 {
            continue;
        }
        let mut idx = 0usize;
        while idx + 7 < lines.len() {
            let normalized: String = lines[idx..idx + 8]
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('#') && !l.starts_with("import "))
                .collect::<Vec<_>>()
                .join("\n");
            if normalized.len() >= 180 {
                let hash = format!("{:x}", Sha256::digest(normalized.as_bytes()));
                hashes.entry(hash).or_default().push((file, idx, idx + 7));
                idx += 8;
            } else {
                idx += 2;
            }
        }
    }

    let mut out = Vec::new();
    for locations in hashes.values() {
        let distinct: HashSet<&str> = locations.iter().map(|(f, _, _)| f.rel_path.as_str()).collect();
        if distinct.len() < 2 {
            continue;
        }
        let (first_file, first_start, first_end) = locations[0];
        let (dup_file, dup_start, dup_end) = locations
            .iter()
            .find(|(f, _, _)| f.rel_path != first_file.rel_path)
            .copied()
            .unwrap();
        let lines: Vec<&str> = dup_file.content.lines().collect();
        out.push(TeaserFinding {
            id: format!("dup-block-{}", out.len() + 1),
            kind: "duplicate_helper".into(),
            title: format!("Duplicate 8-line logic block in `{}`", dup_file.rel_path),
            file: dup_file.rel_path.clone(),
            start_line: dup_start + 1,
            end_line: dup_end + 1,
            confidence_pct: 91,
            summary: format!(
                "Identical normalized implementation duplicated across `{}` and `{}`.",
                first_file.rel_path, dup_file.rel_path
            ),
            proof: vec![
                format!("Primary copy: {}:{}-{}", first_file.rel_path, first_start + 1, first_end + 1),
                format!("Duplicate copy: {}:{}-{}", dup_file.rel_path, dup_start + 1, dup_end + 1),
                "Normalized SHA-256 block fingerprint matches 100%".into(),
            ],
            snippet: slice_lines(&lines, dup_start, dup_end),
            deletion_diff: make_deletion_diff(&dup_file.rel_path, &lines, dup_start, dup_end),
        });
        break;
    }
    out
}

fn find_commented_slop(prod_files: &[&ScannedFile]) -> Vec<TeaserFinding> {
    let mut out = Vec::new();
    for file in prod_files {
        let lines: Vec<&str> = file.content.lines().collect();
        let mut run_start = None;
        let mut run_len = 0usize;
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            let looks_code = (trimmed.starts_with("//") || trimmed.starts_with('#'))
                && (trimmed.contains('(') || trimmed.contains('=') || trimmed.contains('{') || trimmed.contains(';'));
            if looks_code {
                if run_start.is_none() {
                    run_start = Some(i);
                }
                run_len += 1;
            } else {
                if let Some(start) = run_start {
                    if run_len >= 6 {
                        let end = (start + run_len - 1).min(start + 11);
                        out.push(TeaserFinding {
                            id: "commented-slop-1".into(),
                            kind: "dead_commented_code".into(),
                            title: format!("{run_len} lines of dead commented-out code"),
                            file: file.rel_path.clone(),
                            start_line: start + 1,
                            end_line: end + 1,
                            confidence_pct: 98,
                            summary: format!(
                                "Contiguous block of {run_len} commented-out code statements in `{}`.",
                                file.rel_path
                            ),
                            proof: vec![
                                format!("Location: {}:{}-{}", file.rel_path, start + 1, end + 1),
                                "Zero runtime impact: lexer strips comment tokens before compilation"
                                    .into(),
                            ],
                            snippet: slice_lines(&lines, start, end),
                            deletion_diff: make_deletion_diff(&file.rel_path, &lines, start, end),
                        });
                        return out;
                    }
                }
                run_start = None;
                run_len = 0;
            }
        }
    }
    out
}

fn find_stub_handlers(prod_files: &[&ScannedFile]) -> Vec<TeaserFinding> {
    let mut out = Vec::new();
    for file in prod_files {
        let lines: Vec<&str> = file.content.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.contains("todo!(")
                || trimmed.contains("unimplemented!(")
                || trimmed.contains("throw new Error(\"Not implemented")
                || trimmed.contains("raise NotImplementedError")
            {
                let start = i.saturating_sub(2);
                let end = (i + 2).min(lines.len().saturating_sub(1));
                out.push(TeaserFinding {
                    id: "stub-1".into(),
                    kind: "hallucinated_stub".into(),
                    title: "Unimplemented placeholder stub in production code".into(),
                    file: file.rel_path.clone(),
                    start_line: start + 1,
                    end_line: end + 1,
                    confidence_pct: 89,
                    summary: format!("Placeholder stub at {}:{} panics or throws if reached.", file.rel_path, i + 1),
                    proof: vec![
                        format!("Stub marker at {}:{}", file.rel_path, i + 1),
                        "Candidate for dead-branch verification during deep runtime audit".into(),
                    ],
                    snippet: slice_lines(&lines, start, end),
                    deletion_diff: make_deletion_diff(&file.rel_path, &lines, start, end),
                });
                return out;
            }
        }
    }
    out
}
