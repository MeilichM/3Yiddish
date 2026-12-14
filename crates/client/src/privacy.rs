//! Hosted account consent. Neither flag authorizes the separate local sharing queue.
use super::{API, Hosted, request};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;

#[derive(Clone, Copy, Deserialize, Debug, PartialEq)]
pub struct Preferences {
    pub consent_diagnostics: bool,
    pub consent_model_sharing: bool,
}

#[derive(Clone, Copy)]
pub enum Change {
    Diagnostics(bool),
    ModelSharing(bool),
}

impl Hosted {
    pub fn with_home(mut self, home: &Path) -> Self {
        self.protected_machine = protected_machine(home);
        self
    }
    /// Explicit withdrawal is distinct from changing either preference.
    pub async fn delete_telemetry(&self) -> Result<Preferences> {
        let response = super::send(
            self.client
                .delete(format!("{API}/v1/account/telemetry"))
                .bearer_auth(&self.token),
        )
        .await?;
        ensure!(
            response.status() == reqwest::StatusCode::NO_CONTENT,
            "Deletion unconfirmed. Check Hosted privacy."
        );
        Ok(Preferences {
            consent_diagnostics: false,
            consent_model_sharing: false,
        })
    }

    pub async fn privacy(&self, change: Option<Change>) -> Result<Preferences> {
        let Some(change) = change else {
            return self
                .ledger()
                .await?
                .preferences()
                .context("Hosted privacy settings unavailable");
        };
        ensure!(
            !self.protected_machine
                || !matches!(
                    change,
                    Change::ModelSharing(true) | Change::Diagnostics(true)
                ),
            "Sharing is disabled on benchmark machines. You can still turn it off across your account."
        );
        // Patch only the chosen field, even if the other setting changed on another device.
        let body = match change {
            Change::Diagnostics(on) => json!({"consent_diagnostics":on}),
            Change::ModelSharing(on) => json!({"consent_model_sharing":on}),
        };
        let response = request(
            self.client
                .patch(format!("{API}/v1/account/preferences"))
                .bearer_auth(&self.token)
                .json(&body),
        )
        .await?;
        let saved: Preferences = serde_json::from_value(response)
            .context("Could not confirm privacy settings. Reopen Hosted privacy to check.")?;
        ensure!(
            match change {
                Change::Diagnostics(on) => saved.consent_diagnostics == on,
                Change::ModelSharing(on) => saved.consent_model_sharing == on,
            },
            "The server did not confirm the change. Check Hosted privacy again."
        );
        Ok(saved)
    }
}

use std::path::{Path, PathBuf};

/// Resolve the same state directory as the companion, before either client changes directory.
pub fn resolve_home(data: impl FnOnce() -> Result<PathBuf>) -> Result<PathBuf> {
    if let Some(h) = std::env::var_os("THREE_YIDDISH_HOME") {
        return Ok(PathBuf::from(h));
    }
    let here = std::env::current_dir()?;
    let data = data()?;
    if here.join("state").is_dir() && here != data {
        return Ok(here);
    }
    // A `home` file in the per-user folder points the app at another folder, e.g. a
    // developer checkout, so it finds the same data from wherever it is started.
    if let Ok(target) = std::fs::read_to_string(data.join("home")) {
        let target = PathBuf::from(target.trim());
        if target.join("state").is_dir() {
            return Ok(target);
        }
    }
    Ok(data)
}

pub fn protected_machine(home: &Path) -> bool {
    ["state/playground-on", "state/free-bench"]
        .iter()
        .any(|name| home.join(name).try_exists().unwrap_or(true))
}

#[test]
fn either_owner_marker_protects_the_machine() -> Result<()> {
    for name in ["playground-on", "free-bench"] {
        let home = tempfile::tempdir()?;
        assert!(!protected_machine(home.path()));
        std::fs::create_dir_all(home.path().join("state").join(name))?;
        assert!(protected_machine(home.path()));
    }
    Ok(())
}
