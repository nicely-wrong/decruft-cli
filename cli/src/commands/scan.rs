use crate::archive;
use crate::client::{ApiClient, check_response};
use crate::commands::auth::require_client;
use crate::commands::init::resolve_or_create_project;
use crate::commands::prescan::print_estimate;
use crate::commands::preview::{
    ReviewAction, print_data_handling_notice, print_secret_warnings, print_upload_summary,
    review_prompt, run_scan_dry_run,
};
use crate::project_link::{self, ProjectLink};
use anyhow::{Result, bail};
use futures_util::StreamExt;
use prescan::ScanEffort;
use prescan::upload::{IGNORE_FILE_NAME, UploadFilterOptions, build_upload_plan};
use reqwest::Method;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub struct ScanOptions {
    pub path: PathBuf,
    pub effort: Option<ScanEffort>,
    pub name: Option<String>,
    pub project_id: Option<String>,
    pub incremental: bool,
    pub include_untracked: bool,
    pub include_binary: bool,
    pub exclude_patterns: Vec<String>,
    pub dry_run: bool,
    pub allow_secrets: bool,
    pub yes: bool,
    pub detach: bool,
    pub out_file: Option<PathBuf>,
}

pub async fn run(opts: ScanOptions) -> Result<()> {
    let root = opts
        .path
        .canonicalize()
        .unwrap_or_else(|_| opts.path.clone());
    let mut filter_opts = UploadFilterOptions {
        include_untracked: opts.include_untracked,
        include_binary: opts.include_binary,
        exclude_patterns: opts.exclude_patterns.clone(),
    };

    if opts.dry_run {
        return run_scan_dry_run(&root, opts.effort, opts.incremental, &filter_opts);
    }

    let (cfg, client) = require_client()?;
    let default_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_owned();
    let project_name = opts.name.clone().unwrap_or(default_name);

    let project_id = match opts.project_id {
        Some(id) => id,
        None => match project_link::load(&root)? {
            Some(link) => link.project_id,
            None => {
                let id = resolve_or_create_project(&client, &project_name, &root).await?;
                let _ = project_link::save(
                    &root,
                    &ProjectLink {
                        project_id: id.clone(),
                        name: project_name.clone(),
                        server: cfg.server.clone(),
                    },
                );
                id
            }
        },
    };

    let saved_project = client
        .get_json::<Value>(&format!("/api/projects/{project_id}"))
        .await
        .ok();
    let effort = match opts.effort {
        Some(e) => e,
        None => saved_project
            .as_ref()
            .and_then(|v| v["project"]["scan_effort"].as_str().map(ScanEffort::parse))
            .unwrap_or(ScanEffort::Minimal),
    };

    let plan = loop {
        let plan = build_upload_plan(&root, &filter_opts)?;
        if plan.files.is_empty() {
            bail!(
                "No files selected to upload. Check your git status, `{IGNORE_FILE_NAME}`, or --exclude flags."
            );
        }
        let paths = plan.paths();
        let mut report = prescan::analyze_paths_with_options(
            &plan.root,
            &paths,
            effort,
            false,
            opts.incremental,
        );

        let quote_resp: Value = client
            .post_json(
                &format!("/api/projects/{project_id}/quote"),
                &json!({
                    "prod_loc": report.prod_loc,
                    "total_files": report.total_files,
                    "languages": report.languages,
                    "detected_deps": [],
                    "disabled_dep_ids": [],
                    "bloat_score": 0,
                    "teaser_findings": [],
                    "is_incremental": opts.incremental,
                    "scan_effort": effort.as_str(),
                    "include_map": false,
                }),
            )
            .await?;

        if let Ok(server_quote) = serde_json::from_value(quote_resp["quote"].clone()) {
            report.quote = server_quote;
        }
        print_estimate(&root, &report);
        print_upload_summary(&plan);
        if plan.flagged_count() > 0 {
            println!();
            print_secret_warnings(&plan);
        }

        let est_credits = quote_resp["quote"]["estimated_credits"]
            .as_f64()
            .unwrap_or(report.quote.estimated_credits);
        let is_free = quote_resp["quote"]["is_free_scan"]
            .as_bool()
            .unwrap_or(report.quote.is_free_scan);
        let balance = quote_resp["credits_balance"].as_f64().unwrap_or(0.0);
        let sufficient = quote_resp["sufficient_credits"].as_bool().unwrap_or(false);
        let shortfall = quote_resp["credits_shortfall"].as_f64().unwrap_or(0.0);

        println!();
        println!(
            "Selected effort: {} ({:.0}x)",
            effort.display_label(),
            effort.multiplier()
        );
        println!("Dashboard:       {}/projects/{project_id}", cfg.server);
        println!("Account balance: {balance:.0} credits");
        print_data_handling_notice(&cfg.server, &plan);

        if !sufficient {
            println!(
                "Insufficient credits (need {est_credits:.0} cr, short by {:.0} cr).",
                shortfall.ceil()
            );
            println!("Top up credits: {}/billing", cfg.server);
            bail!("Top up credits and re-run `decruft scan`");
        }

        if opts.yes {
            if plan.flagged_count() > 0 && !opts.allow_secrets {
                bail!(
                    "Refusing non-interactive upload: {} file(s) flagged for possible secrets. Exclude them with `-x <pattern>` or `{IGNORE_FILE_NAME}`, or pass `--allow-secrets`.",
                    plan.flagged_count()
                );
            }
            break plan;
        }

        match review_prompt(
            &plan,
            effort,
            is_free,
            est_credits,
            opts.allow_secrets,
            &mut filter_opts.exclude_patterns,
        )? {
            ReviewAction::Proceed => break plan,
            ReviewAction::Cancel => {
                println!(
                    "Cancelled. Nothing was uploaded. Estimate saved at {}/projects/{project_id}",
                    cfg.server
                );
                return Ok(());
            }
            ReviewAction::Rebuild => {
                println!();
                continue;
            }
        }
    };

    let selected = plan.paths();
    let (file_count, body, pack_task) = archive::stream_tar_gz_paths(plan.root, selected).await?;
    println!("Uploading {file_count} files...");

    let mut req = client
        .request(Method::POST, &format!("/api/projects/{project_id}/index"))
        .header("Content-Type", "application/gzip")
        .header("X-Decruft-Effort", effort.as_str())
        .body(body);
    if opts.incremental {
        req = req.header("X-Decruft-Incremental", "true");
    }
    let resp = req.send().await?;
    let packed = pack_task.await?;
    let resp = check_response(resp).await?;
    packed?;

    let queued: Value = resp.json().await?;
    let run_id = queued["run_id"].as_str().unwrap_or("");
    println!("Scan queued ({run_id}).");
    println!("Live view: {}/projects/{project_id}", cfg.server);

    if opts.detach {
        return Ok(());
    }

    follow_progress(&client, &project_id, opts.out_file.as_deref()).await
}

async fn follow_progress(
    client: &ApiClient,
    project_id: &str,
    out_file: Option<&Path>,
) -> Result<()> {
    println!("Streaming progress (Ctrl+C to detach; scan continues on server)...");
    let resp = client
        .request(Method::GET, &format!("/api/projects/{project_id}/events"))
        .header("Accept", "text/event-stream")
        .send()
        .await?;
    let resp = check_response(resp).await?;
    let mut stream = resp.bytes_stream();
    let mut buf = String::new();
    let mut last_line = String::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find("\n\n") {
            let frame = buf[..pos].to_owned();
            buf.drain(..pos + 2);
            for line in frame.lines() {
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let Ok(ev) = serde_json::from_str::<Value>(data.trim()) else {
                    continue;
                };
                let status = ev["status"].as_str().unwrap_or("");
                let pct = ev["progress"].as_f64().unwrap_or(0.0);
                let display = format!("[{status}] {pct:5.1}%");
                if display != last_line {
                    println!("{display}");
                    last_line = display;
                }
                if status == "indexed" {
                    return finish_report(client, project_id, out_file).await;
                }
                if status == "failed" {
                    let err = ev["error"].as_str().unwrap_or("Unknown error");
                    bail!("Scan failed (held credits refunded): {err}");
                }
            }
        }
    }
    Ok(())
}

async fn finish_report(
    client: &ApiClient,
    project_id: &str,
    out_file: Option<&Path>,
) -> Result<()> {
    let detail: Value = client.get_json(&format!("/api/projects/{project_id}")).await?;
    let charged = detail["project"]["charged_credits"].as_f64().unwrap_or(0.0);
    let refunded = detail["project"]["refunded_credits"].as_f64().unwrap_or(0.0);
    let score = detail["project"]["cleanliness_score"].as_i64();
    let deleted_at = detail["project"]["source_deleted_at"].as_str();
    println!();
    if let Some(s) = score {
        let pct = if s <= 5 { s * 20 } else { s };
        println!("Codebase score:    {pct} / 100");
    }
    println!("Scan complete. Charged: {charged:.2} cr | Refunded: {refunded:.2} cr");
    if let Some(ts) = deleted_at {
        println!("Source archive:    deleted ({ts})");
    }
    if let Some(md) = detail["project"]["result"].as_str() {
        if let Some(path) = out_file {
            std::fs::write(path, md)?;
            println!("Saved report to {}", path.display());
        } else {
            println!("Download anytime: decruft report {project_id} --out report.md");
        }
    }
    Ok(())
}
