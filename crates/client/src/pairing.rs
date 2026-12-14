//! The existing local playground owns the phone page and its link.
use crate::LocalService;
use anyhow::{Result, ensure};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Status,
    Open,
    Unpair,
    Pause,
}

pub async fn request(service: &LocalService, action: Action) -> Result<Value> {
    let url = format!("{}/pair", service.base);
    let req = match action {
        Action::Status => service.client.get(url),
        Action::Open => service.client.post(url),
        Action::Unpair => service.client.delete(url),
        Action::Pause => service.client.delete(url).query(&[("keep", "true")]),
    };
    let response = req
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|_| anyhow::anyhow!("Check that the local engine is running"))?;
    ensure!(
        response.status().is_success(),
        "The local engine could not change phone pairing"
    );
    let value = response.json::<Value>().await?;
    ensure!(value["active"].is_boolean(), "Invalid phone status");
    Ok(value)
}

pub fn count(pair: &Value) -> String {
    let takes = pair["takes"].as_u64().unwrap_or(0);
    match (pair["goal"].as_u64().unwrap_or(100), takes) {
        (0, 1) => "1 take done".to_owned(),
        (0, _) => format!("{takes} takes done"),
        (goal, _) => format!("{takes} of {goal} takes done"),
    }
}

pub fn transport(pair: &Value) -> &'static str {
    match pair["transport"].as_str() {
        Some("tailscale-https") => "Secure link over Tailscale.",
        Some("tailscale-http") => {
            "Plain link over Tailscale: the phone records with its own recorder."
        }
        _ => "Plain link on this network: the phone records with its own recorder.",
    }
}
