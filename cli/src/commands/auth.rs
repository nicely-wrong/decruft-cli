use crate::client::ApiClient;
use crate::config::CliConfig;
use anyhow::{Result, bail};
use serde_json::Value;
use std::io::{self, Write};

pub async fn login(server: Option<String>, api_key: Option<String>) -> Result<()> {
    let existing = CliConfig::load()?;
    let default_server = existing
        .as_ref()
        .map(|c| c.server.clone())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://decruft.io".into());

    let server = match server {
        Some(s) if !s.trim().is_empty() => s.trim().trim_end_matches('/').to_owned(),
        _ => prompt_line(&format!("Server URL [{default_server}]: "))
            .map(|v| if v.is_empty() { default_server } else { v })?,
    };

    let api_key = match api_key {
        Some(k) if !k.trim().is_empty() => k.trim().to_owned(),
        _ => {
            println!("Create a personal token at {server}/settings");
            let entered = prompt_line("API key (dc_...): ")?;
            if entered.is_empty() {
                bail!("Missing API key; supply --api-key or paste your dc_ token.");
            }
            entered
        }
    };

    let client = ApiClient::new(&server, &api_key)?;
    let whoami: Value = client.get_json("/api/auth/whoami").await?;
    let email = whoami["user"]["email"].as_str().unwrap_or("unknown");
    let balance = whoami["user"]["credits_balance"].as_f64().unwrap_or(0.0);
    let plan = whoami["user"]["plan_tier"].as_str().unwrap_or("free");

    let saved = CliConfig {
        server: client.server.clone(),
        api_key,
    }
    .save()?;

    println!("Authenticated as {email} (plan: {plan}, balance: {balance:.2} credits)");
    println!("Saved credentials to {}", saved.display());
    Ok(())
}

pub async fn status() -> Result<()> {
    let Some(cfg) = CliConfig::load()? else {
        println!("Not logged in. Run `decruft auth login`.");
        return Ok(());
    };
    let client = ApiClient::new(&cfg.server, &cfg.api_key)?;
    let whoami: Value = client.get_json("/api/auth/whoami").await?;
    let email = whoami["user"]["email"].as_str().unwrap_or("unknown");
    let balance = whoami["user"]["credits_balance"].as_f64().unwrap_or(0.0);
    let plan = whoami["user"]["plan_tier"].as_str().unwrap_or("free");
    let prefix = whoami["prefix"].as_str().unwrap_or("dc_...");
    println!("Server:   {}", cfg.server);
    println!("Account:  {email}");
    println!("API Key:  {prefix}");
    println!("Plan:     {plan}");
    println!("Credits:  {balance:.2} credits (${balance:.2})");
    Ok(())
}

pub async fn logout() -> Result<()> {
    if let Ok(Some(cfg)) = CliConfig::load() {
        if let Ok(client) = ApiClient::new(&cfg.server, &cfg.api_key) {
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(2),
                client
                    .request(reqwest::Method::POST, "/api/auth/cli-logout")
                    .send(),
            )
            .await;
        }
    }
    CliConfig::clear()?;
    println!("Removed saved decruft credentials.");
    Ok(())
}

pub fn require_client() -> Result<(CliConfig, ApiClient)> {
    let Some(cfg) = CliConfig::load()? else {
        bail!("Not authenticated. Run `decruft auth login` first.");
    };
    let client = ApiClient::new(&cfg.server, &cfg.api_key)?;
    Ok((cfg, client))
}

pub fn prompt_line(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush()?;
    let mut buf = String::new();
    io::stdin().read_line(&mut buf)?;
    Ok(buf.trim().to_owned())
}
