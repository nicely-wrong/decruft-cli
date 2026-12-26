use anyhow::{Context, Result, bail};
use reqwest::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use std::time::Duration;

#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    pub server: String,
    api_key: String,
}

impl ApiClient {
    pub fn new(server: &str, api_key: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(3600))
            .user_agent(concat!("decruft-cli/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("Building HTTP client")?;
        Ok(Self {
            http,
            server: server.trim().trim_end_matches('/').to_owned(),
            api_key: api_key.trim().to_owned(),
        })
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let url = format!("{}{}", self.server, path);
        self.http.request(method, url).bearer_auth(&self.api_key)
    }

    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let resp = self.request(Method::GET, path).send().await?;
        parse_json(resp).await
    }

    pub async fn post_json<T: DeserializeOwned, B: serde::Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let resp = self.request(Method::POST, path).json(body).send().await?;
        parse_json(resp).await
    }

    pub async fn delete(&self, path: &str) -> Result<()> {
        let resp = self.request(Method::DELETE, path).send().await?;
        check_response(resp).await?;
        Ok(())
    }
}

pub async fn fetch_live_rate(server: &str) -> Option<f64> {
    let url = format!("{}/api/billing/plans", server.trim().trim_end_matches('/'));
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(3))
        .user_agent(concat!("decruft-cli/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    let resp = http.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    body["pricing"]["credits_per_1k_loc"]
        .as_f64()
        .filter(|v| v.is_finite() && *v > 0.0)
}

pub async fn check_response(resp: Response) -> Result<Response> {
    if resp.status().is_success() {
        return Ok(resp);
    }
    let status = resp.status();
    if status == reqwest::StatusCode::PAYLOAD_TOO_LARGE {
        bail!(
            "Upload archive exceeded the 100 MB request limit (HTTP 413). Exclude large directories or files with `-x <pattern>` or `.decruftignore` (run `decruft preview` to inspect file sizes)."
        );
    }
    let text = resp.text().await.unwrap_or_default();
    let msg = text.trim();
    if msg.is_empty() {
        bail!("Server returned HTTP {status}");
    }
    bail!("HTTP {status}: {msg}");
}

pub async fn parse_json<T: DeserializeOwned>(resp: Response) -> Result<T> {
    let resp = check_response(resp).await?;
    resp.json().await.context("Parsing server JSON response")
}
