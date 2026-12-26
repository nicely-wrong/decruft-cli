use crate::commands::auth::{prompt_line, require_client};
use crate::project_link;
use anyhow::{Result, bail};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;

pub async fn balance() -> Result<()> {
    let (_, client) = require_client()?;
    let summary: Value = client.get_json("/api/billing/summary").await?;
    let bal = summary["user"]["credits_balance"].as_f64().unwrap_or(0.0);
    println!("Credits balance: {bal:.2} credits");
    if let Some(entries) = summary["ledger"].as_array() {
        if !entries.is_empty() {
            println!();
            println!("Recent credit ledger:");
            for item in entries.iter().take(10) {
                let amt = item["amount"].as_f64().unwrap_or(0.0);
                let sign = if amt >= 0.0 { "+" } else { "" };
                let desc = item["description"].as_str().unwrap_or("");
                let ts = item["created_at"].as_str().unwrap_or("");
                println!("  {sign}{amt:.2} cr  |  {desc}  ({ts})");
            }
        }
    }
    Ok(())
}

pub async fn projects() -> Result<()> {
    let (cfg, client) = require_client()?;
    let resp: Value = client.get_json("/api/projects").await?;
    let items = resp["projects"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("No projects yet. Run `decruft init` inside any repository.");
        return Ok(());
    }
    for p in items {
        let id = p["id"].as_str().unwrap_or("");
        let name = p["name"].as_str().unwrap_or("");
        let status = p["status"].as_str().unwrap_or("");
        let loc = p["prod_loc"].as_i64().unwrap_or(0);
        let est = p["estimated_credits"].as_f64().unwrap_or(0.0);
        let cost = if loc == 0 {
            "—".to_owned()
        } else if p["is_free_scan"].as_bool().unwrap_or(false) {
            "free".to_owned()
        } else {
            format!("from ${est:.0}")
        };
        println!(
            "{id}  |  {name:<24}  |  {status:<10}  |  {loc:>7} LOC  |  {cost:<10}  |  {}/projects/{id}",
            cfg.server
        );
    }
    Ok(())
}

pub async fn report(project_id: &str, out: Option<&Path>) -> Result<()> {
    let (_, client) = require_client()?;
    let detail: Value = client.get_json(&format!("/api/projects/{project_id}")).await?;
    let Some(md) = detail["project"]["result"].as_str() else {
        let status = detail["project"]["status"].as_str().unwrap_or("unknown");
        bail!("Report not ready (status: {status})");
    };
    if let Some(path) = out {
        std::fs::write(path, md)?;
        println!("Wrote report to {}", path.display());
    } else {
        println!("{md}");
    }
    Ok(())
}

struct ProjectRef {
    id: String,
    name: String,
    status: String,
}

fn resolve_delete_target(items: &[Value], raw: &str) -> Result<ProjectRef> {
    let query = raw.trim();
    if query.is_empty() {
        bail!("Provide a non-empty project ID or name.");
    }
    let to_ref = |p: &Value| ProjectRef {
        id: p["id"].as_str().unwrap_or("").to_owned(),
        name: p["name"].as_str().unwrap_or("").to_owned(),
        status: p["status"].as_str().unwrap_or("unknown").to_owned(),
    };

    if let Some(p) = items
        .iter()
        .find(|p| p["id"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(query)))
    {
        return Ok(to_ref(p));
    }

    for exact in [true, false] {
        let matches: Vec<&Value> = items
            .iter()
            .filter(|p| {
                p["name"].as_str().is_some_and(|n| {
                    if exact {
                        n == query
                    } else {
                        n.eq_ignore_ascii_case(query)
                    }
                })
            })
            .collect();
        if matches.len() == 1 {
            return Ok(to_ref(matches[0]));
        }
        if matches.len() > 1 {
            let ids: Vec<&str> = matches.iter().filter_map(|p| p["id"].as_str()).collect();
            bail!(
                "Multiple projects match \"{query}\" ({}). Specify the project ID instead.",
                ids.join(", ")
            );
        }
    }

    bail!("Project not found: \"{query}\". Run `decruft projects` to list projects.");
}

pub async fn delete_projects(targets: &[String], yes: bool) -> Result<()> {
    let (_, client) = require_client()?;
    let resp: Value = client.get_json("/api/projects").await?;
    let items = resp["projects"].as_array().cloned().unwrap_or_default();
    let cwd = std::env::current_dir()?;
    let local_link = project_link::load(&cwd)?;

    let queries: Vec<String> = if targets.is_empty() {
        let Some(link) = local_link.as_ref() else {
            bail!(
                "Specify project ID(s) or name(s), or run inside a linked project directory."
            );
        };
        vec![link.project_id.clone()]
    } else {
        targets.to_vec()
    };

    let mut seen = HashSet::new();
    let mut resolved = Vec::new();
    for query in &queries {
        let proj = resolve_delete_target(&items, query)?;
        if seen.insert(proj.id.clone()) {
            resolved.push(proj);
        }
    }

    if !yes {
        println!("Projects to delete:");
        for proj in &resolved {
            println!("  - {} ({}) [{}]", proj.name, proj.id, proj.status);
        }
        let label = format!(
            "Delete {} project(s)? This cannot be undone. [y/N]: ",
            resolved.len()
        );
        let answer = prompt_line(&label)?;
        if !matches!(answer.to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("Cancelled.");
            return Ok(());
        }
    }

    let mut failed = 0usize;
    for proj in &resolved {
        match client.delete(&format!("/api/projects/{}", proj.id)).await {
            Ok(()) => {
                println!("Deleted {} ({})", proj.name, proj.id);
                if local_link
                    .as_ref()
                    .is_some_and(|l| l.project_id.eq_ignore_ascii_case(&proj.id))
                {
                    let _ = project_link::remove(&cwd);
                }
            }
            Err(err) => {
                eprintln!("Failed to delete {} ({}): {err}", proj.name, proj.id);
                failed += 1;
            }
        }
    }

    if failed > 0 {
        bail!("Failed to delete {failed} project(s)");
    }
    Ok(())
}

pub async fn uninstall() -> Result<()> {
    let _ = crate::commands::auth::logout().await;
    let exe = std::env::current_exe()?;
    if std::fs::remove_file(&exe).is_ok() {
        println!("Removed {} and local credentials.", exe.display());
    } else {
        println!("Removed credentials. Delete {} manually.", exe.display());
    }
    Ok(())
}
