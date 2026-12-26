use crate::client::ApiClient;
use crate::commands::auth::require_client;
use crate::project_link::{self, ProjectLink};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::path::Path;

pub async fn run(path: &Path, name_override: Option<&str>) -> Result<()> {
    let (cfg, client) = require_client()?;
    let root = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let default_name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("project")
        .to_owned();
    let project_name = name_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or(default_name);

    if let Some(existing) = project_link::load(&root)? {
        if client
            .get_json::<Value>(&format!("/api/projects/{}", existing.project_id))
            .await
            .is_ok()
        {
            println!(
                "Already initialized: {} ({})",
                existing.name, existing.project_id
            );
            println!("Dashboard: {}/projects/{}", cfg.server, existing.project_id);
            println!("Next: run `decruft check` to estimate cost.");
            return Ok(());
        }
    }

    let project_id = resolve_or_create_project(&client, &project_name, &root).await?;
    project_link::save(
        &root,
        &ProjectLink {
            project_id: project_id.clone(),
            name: project_name.clone(),
            server: cfg.server.clone(),
        },
    )?;

    println!("Initialized project \"{project_name}\" ({project_id})");
    println!("Saved link: {}/{}", root.display(), project_link::LINK_FILE_NAME);
    println!("Dashboard:  {}/projects/{project_id}", cfg.server);
    println!("Next: run `decruft check` to count LOC and estimate cost.");
    Ok(())
}

pub async fn resolve_or_create_project(
    client: &ApiClient,
    name: &str,
    root: &Path,
) -> Result<String> {
    let list: Value = client.get_json("/api/projects").await?;
    let path_str = root.to_string_lossy();
    if let Some(items) = list["projects"].as_array() {
        if let Some(id) = items
            .iter()
            .find(|p| {
                p["name"].as_str() == Some(name) && p["path"].as_str() == Some(path_str.as_ref())
            })
            .and_then(|found| found["id"].as_str())
        {
            return Ok(id.to_owned());
        }
    }

    let created: Value = client
        .post_json(
            "/api/projects",
            &json!({ "name": name, "path": path_str }),
        )
        .await?;
    let Some(id) = created["project"]["id"].as_str() else {
        bail!("Server did not return project id");
    };
    Ok(id.to_owned())
}
