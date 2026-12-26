use crate::commands::auth::prompt_line;
use crate::commands::prescan::print_estimate;
use anyhow::Result;
use prescan::ScanEffort;
use prescan::upload::{
    IGNORE_FILE_NAME, UploadFileEntry, UploadFilterOptions, UploadPlan, UploadSourceMode,
    build_upload_plan,
};
use serde_json::json;
use std::path::Path;

pub enum ReviewAction {
    Proceed,
    Cancel,
    Rebuild,
}

pub fn run(path: &Path, opts: UploadFilterOptions, json_out: bool) -> Result<()> {
    let plan = build_upload_plan(path, &opts)?;

    if json_out {
        let flagged: Vec<_> = plan
            .flagged_files()
            .into_iter()
            .map(|f| {
                json!({
                    "path": f.path.to_string_lossy().replace('\\', "/"),
                    "warnings": f.secret_warnings,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "root": plan.root.display().to_string(),
                "source_mode": plan.source_mode,
                "file_count": plan.files.len(),
                "total_bytes": plan.total_bytes,
                "skipped_untracked": plan.skipped_untracked,
                "skipped_binary": plan.skipped_binary,
                "skipped_links": plan.skipped_links,
                "excluded_count": plan.excluded_count,
                "used_ignore_file": plan.used_ignore_file,
                "flagged_secret_count": flagged.len(),
                "flagged_files": flagged,
                "files": plan.files.iter().map(|f| json!({
                    "path": f.path.to_string_lossy().replace('\\', "/"),
                    "size_bytes": f.size_bytes,
                    "tracked": f.tracked,
                    "secret_warnings": f.secret_warnings,
                })).collect::<Vec<_>>(),
            }))?
        );
        return Ok(());
    }

    println!("decruft preview (local dry run) — {}", plan.root.display());
    print_upload_summary(&plan);
    println!();
    print_file_list(&plan);
    if plan.flagged_count() > 0 {
        println!();
        print_secret_warnings(&plan);
    }
    println!();
    println!("Nothing was uploaded. Exclude paths with `-x <pattern>` or `{IGNORE_FILE_NAME}`.");
    Ok(())
}

pub fn print_upload_summary(plan: &UploadPlan) {
    let mode_label = match plan.source_mode {
        UploadSourceMode::GitTracked => "Git-tracked files only (default)",
        UploadSourceMode::FilesystemIgnore => "All non-ignored files",
    };
    println!("Selection mode:  {mode_label}");
    println!(
        "Files to upload: {} ({})",
        plan.files.len(),
        format_bytes(plan.total_bytes)
    );
    if plan.skipped_untracked > 0 {
        println!(
            "Untracked files: {} skipped (pass --include-untracked to include)",
            plan.skipped_untracked
        );
    }
    if plan.skipped_binary > 0 {
        println!(
            "Skipped binary:  {} media/binary asset(s) (pass --include-binary to include)",
            plan.skipped_binary
        );
    }
    if plan.excluded_count > 0 {
        let src = if plan.used_ignore_file {
            format!("{IGNORE_FILE_NAME} / --exclude")
        } else {
            "--exclude".to_owned()
        };
        println!("Excluded files:  {} ({src})", plan.excluded_count);
    }
    if plan.skipped_links > 0 {
        println!(
            "Skipped links:   {} broken, ignored, or external symlink(s)",
            plan.skipped_links
        );
    }
}

pub fn print_file_list(plan: &UploadPlan) {
    if plan.files.is_empty() {
        println!("  (no files selected)");
        return;
    }
    for entry in &plan.files {
        let rel = entry.path.to_string_lossy().replace('\\', "/");
        let size = format_bytes(entry.size_bytes);
        if entry.secret_warnings.is_empty() {
            println!("  {size:>9}  {rel}");
        } else {
            let summary = summarize_warnings(entry);
            println!("  {size:>9}  {rel}  [FLAGGED: {summary}]");
        }
    }
}

pub fn print_secret_warnings(plan: &UploadPlan) {
    let flagged = plan.flagged_files();
    if flagged.is_empty() {
        return;
    }
    println!(
        "WARNING: {} file(s) flagged for possible secrets (values are never printed):",
        flagged.len()
    );
    for entry in flagged {
        let rel = entry.path.to_string_lossy().replace('\\', "/");
        println!("  ! {rel} — {}", summarize_warnings(entry));
    }
    println!(
        "  Tip: exclude with `-x <pattern>`, add to `{IGNORE_FILE_NAME}`, or choose [s]kip flagged."
    );
}

fn summarize_warnings(entry: &UploadFileEntry) -> String {
    entry
        .secret_warnings
        .iter()
        .map(|w| match w.line {
            Some(line) => format!("{} (line {line})", w.rule),
            None => w.rule.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let kb = bytes as f64 / 1024.0;
    if kb < 1024.0 {
        return format!("{kb:.1} KB");
    }
    let mb = kb / 1024.0;
    if mb < 1024.0 {
        return format!("{mb:.2} MB");
    }
    format!("{:.2} GB", mb / 1024.0)
}

pub fn run_scan_dry_run(
    root: &Path,
    effort: Option<ScanEffort>,
    incremental: bool,
    filter_opts: &UploadFilterOptions,
) -> Result<()> {
    let effort = effort.unwrap_or(ScanEffort::Minimal);
    let plan = build_upload_plan(root, filter_opts)?;
    let paths = plan.paths();
    let report =
        prescan::analyze_paths_with_options(&plan.root, &paths, effort, false, incremental);

    println!("decruft scan --dry-run (offline) — {}", plan.root.display());
    print_estimate(&plan.root, &report);
    print_upload_summary(&plan);
    println!();
    print_file_list(&plan);
    if plan.flagged_count() > 0 {
        println!();
        print_secret_warnings(&plan);
    }
    println!();
    println!("Dry run complete — nothing was uploaded and no credits were held.");
    Ok(())
}

pub fn print_data_handling_notice(server: &str, plan: &UploadPlan) {
    println!(
        "Data handling:   Uploads {} selected file(s) ({}) to {server}. Source bundle is removed once processing finishes; optional incremental index state expires after 14 days (or clear anytime in Settings). Policy: {server}/privacy",
        plan.files.len(),
        format_bytes(plan.total_bytes)
    );
}

pub fn review_prompt(
    plan: &UploadPlan,
    effort: ScanEffort,
    is_free: bool,
    est_credits: f64,
    allow_secrets: bool,
    excludes: &mut Vec<String>,
) -> Result<ReviewAction> {
    let has_secrets = plan.flagged_count() > 0 && !allow_secrets;
    loop {
        let action_label = if is_free {
            format!("Upload & start free {} scan", effort.display_label())
        } else {
            format!(
                "Upload, hold {est_credits:.0} cr & start {} scan",
                effort.display_label()
            )
        };
        let prompt = if has_secrets {
            format!(
                "{action_label}? [l]ist / [s]kip flagged / [e]xclude / [n]o (type 'yes' to override): "
            )
        } else {
            format!("{action_label}? [Y]es / [n]o / [l]ist / [e]xclude: ")
        };
        let answer = prompt_line(&prompt)?;
        let lower = answer.trim().to_ascii_lowercase();
        match lower.as_str() {
            "n" | "no" => return Ok(ReviewAction::Cancel),
            "l" | "list" => {
                println!();
                print_file_list(plan);
                println!();
            }
            "s" | "skip" => {
                let mut added = 0usize;
                for entry in plan.flagged_files() {
                    let pat = format!("/{}", entry.path.to_string_lossy().replace('\\', "/"));
                    if !excludes.contains(&pat) {
                        excludes.push(pat);
                        added += 1;
                    }
                }
                if added == 0 {
                    println!("No flagged files to skip.");
                } else {
                    println!("Excluded {added} flagged file(s); recalculating...");
                    return Ok(ReviewAction::Rebuild);
                }
            }
            "e" | "exclude" => {
                let pat = prompt_line(
                    "Exclude pattern (gitignore syntax, e.g. *.env or secrets/): ",
                )?;
                let pat = pat.trim();
                if !pat.is_empty() {
                    excludes.push(pat.to_owned());
                    return Ok(ReviewAction::Rebuild);
                }
            }
            "yes" => return Ok(ReviewAction::Proceed),
            "" | "y" if !has_secrets => return Ok(ReviewAction::Proceed),
            _ if has_secrets => {
                println!(
                    "Secret warnings active: choose [l]ist, [s]kip flagged, [e]xclude, [n]o, or type 'yes' to upload anyway."
                );
            }
            _ => println!("Choose [y]es, [n]o, [l]ist, or [e]xclude."),
        }
    }
}
