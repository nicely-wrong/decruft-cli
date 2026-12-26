use crate::client::ApiClient;
use crate::commands::preview::{print_secret_warnings, print_upload_summary};
use crate::config::CliConfig;
use crate::project_link;
use anyhow::Result;
use prescan::upload::{UploadFilterOptions, build_upload_plan};
use prescan::{PrescanReport, ScanEffort};
use serde_json::{Value, json};
use std::path::Path;

pub async fn run(
    path: &Path,
    effort_override: Option<ScanEffort>,
    filter_opts: UploadFilterOptions,
    json_out: bool,
) -> Result<()> {
    let root = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let selected_effort = effort_override.unwrap_or(ScanEffort::Minimal);
    let plan = build_upload_plan(&root, &filter_opts)?;
    let paths = plan.paths();
    let cli_cfg = CliConfig::load().ok().flatten();
    let live_rate = if let Some(cfg) = &cli_cfg {
        crate::client::fetch_live_rate(&cfg.server)
            .await
            .unwrap_or(prescan::pricing::CREDITS_PER_1K_LOC)
    } else {
        prescan::pricing::CREDITS_PER_1K_LOC
    };
    let mut report = prescan::analyze_paths_with_rate(
        &plan.root,
        &paths,
        selected_effort,
        false,
        false,
        live_rate,
    );

    let mut synced_project_id: Option<String> = None;
    let mut server_url: Option<String> = None;
    let mut account_balance: Option<f64> = None;

    if let Some(cfg) = cli_cfg {
        if let Ok(client) = ApiClient::new(&cfg.server, &cfg.api_key) {
            server_url = Some(cfg.server.clone());
            if let Ok(Some(link)) = project_link::load(&root) {
                let mut payload = json!({
                    "prod_loc": report.prod_loc,
                    "total_files": report.total_files,
                    "languages": report.languages,
                    "detected_deps": [],
                    "disabled_dep_ids": [],
                    "bloat_score": 0,
                    "teaser_findings": [],
                    "is_incremental": false,
                    "include_map": false,
                });
                if let Some(eff) = effort_override {
                    payload["scan_effort"] = json!(eff.as_str());
                }
                if let Ok(resp) = client
                    .post_json::<Value, _>(
                        &format!("/api/projects/{}/quote", link.project_id),
                        &payload,
                    )
                    .await
                {
                    synced_project_id = Some(link.project_id);
                    account_balance = resp["credits_balance"].as_f64();
                    if let Ok(server_quote) = serde_json::from_value(resp["quote"].clone()) {
                        report.quote = server_quote;
                    }
                }
            }
            if account_balance.is_none() {
                if let Ok(whoami) = client.get_json::<Value>("/api/auth/whoami").await {
                    account_balance = whoami["user"]["credits_balance"].as_f64();
                }
            }
        }
    }

    if json_out {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "path": root.display().to_string(),
                "source_mode": plan.source_mode,
                "upload_files": plan.files.len(),
                "upload_bytes": plan.total_bytes,
                "skipped_untracked": plan.skipped_untracked,
                "skipped_binary": plan.skipped_binary,
                "excluded_count": plan.excluded_count,
                "flagged_secret_count": plan.flagged_count(),
                "prod_loc": report.prod_loc,
                "prod_files": report.prod_files,
                "total_files": report.total_files,
                "languages": report.languages,
                "effort": report.quote.effort.as_str(),
                "estimated_credits": report.quote.estimated_credits,
                "effort_estimates": {
                    "minimal": report.quote.effort_estimates.minimal,
                    "medium": report.quote.effort_estimates.medium,
                    "maximum": report.quote.effort_estimates.maximum,
                },
                "is_free_scan": report.quote.is_free_scan,
                "project_id": synced_project_id,
            }))?
        );
        return Ok(());
    }

    print_estimate(&root, &report);
    print_upload_summary(&plan);
    if plan.flagged_count() > 0 {
        println!();
        print_secret_warnings(&plan);
    }

    if let (Some(pid), Some(server)) = (&synced_project_id, &server_url) {
        println!("Dashboard:       {server}/projects/{pid}");
    } else {
        println!("Not linked yet:  run `decruft init` to save this estimate to your dashboard.");
    }

    if let (Some(balance), Some(server)) = (account_balance, &server_url) {
        println!("Account balance: {balance:.0} credits");
        if !report.quote.is_free_scan && balance < report.quote.estimated_credits {
            let need = (report.quote.estimated_credits - balance).ceil();
            println!("Top up credits:  {server}/billing (need ~{need:.0} more credits)");
        }
    }

    if synced_project_id.is_some() {
        println!(
            "Next: run `decruft preview` to inspect every file, or `decruft scan` to upload."
        );
    }

    Ok(())
}

pub fn print_estimate(root: &Path, report: &PrescanReport) {
    let est = report.quote.effort_estimates;
    println!("decruft check — {}", root.display());
    println!(
        "Production LOC:  {} ({} files)",
        format_num(report.prod_loc),
        report.prod_files
    );

    if !report.languages.is_empty() {
        let langs: Vec<String> = report
            .languages
            .iter()
            .take(5)
            .map(|l| format!("{} ({:.0}%)", l.language, l.share_pct))
            .collect();
        println!("Languages:       {}", langs.join(", "));
    }

    let min_label = if est.minimal == 0.0 && report.prod_loc > 0 {
        "Free (<= 20k LOC)".to_owned()
    } else {
        format!("From ${:.0} ({:.0} cr)", est.minimal, est.minimal)
    };
    println!("Estimated cost (base LOC):");
    println!("  quick    (1x):   {min_label}");
    println!("  standard (3x):   From ${:.0} ({:.0} cr)", est.medium, est.medium);
    println!("  deep     (5x):   From ${:.0} ({:.0} cr)", est.maximum, est.maximum);
}

fn format_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}
