//! Forum-linked sessions. Only the opaque session ID is a revocation target.
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct List {
    pub sessions: Vec<Device>,
}

#[derive(Deserialize, Clone)]
pub struct Device {
    pub session_id: String,
    pub platform: String,
    device_label: String,
    created_at: i64,
    last_used_at: i64,
    ip_country: Option<String>,
    pub is_current: bool,
}

impl Device {
    pub fn label(&self) -> String {
        let kind = match self.platform.as_str() {
            "cli" => "CLI",
            "desktop" => "Desktop",
            "android" => "Android",
            "web" => "Browser",
            _ => "Device",
        };
        let label: String = self
            .device_label
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let label = label.trim();
        if label.is_empty() || label.eq_ignore_ascii_case(&self.platform) {
            kind.to_owned()
        } else {
            format!("{kind} · {label}")
        }
    }

    pub fn last_used(&self) -> String {
        let date = super::ledger::date(self.last_used_at);
        match self.ip_country.as_deref() {
            Some(code) if code.len() == 2 && code.bytes().all(|b| b.is_ascii_uppercase()) => {
                format!("{date} · {code}")
            }
            _ => date,
        }
    }

    pub fn created(&self) -> String {
        super::ledger::date(self.created_at)
    }
}
