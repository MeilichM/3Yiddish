//! Desktop pairing. Never put the link in chat, logs, history or generic reports.
use super::{AppWindow, State, Update, panel};
use anyhow::{Context, Result, ensure};
use qrcode::{Color, QrCode};
use serde_json::Value;
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use three_yiddish_client::pairing::{self, Action};

#[derive(Default)]
pub(super) struct Phone {
    // Only close a page that this window opened.
    owned: bool,
    opening: Option<mpsc::Receiver<bool>>,
    pending: Option<mpsc::Receiver<Result<Value>>>,
    next: Option<Instant>,
}

fn code(url: &str) -> Result<Image> {
    let qr = QrCode::new(url.as_bytes()).context("Could not draw phone code")?;
    let edge = qr.width() + 8;
    let scale = 8;
    let side = edge * scale;
    let mut pixels = SharedPixelBuffer::<Rgb8Pixel>::new(side as u32, side as u32);
    for (i, pixel) in pixels.make_mut_slice().iter_mut().enumerate() {
        let x = i % side / scale;
        let y = i / side / scale;
        let ink = (4..edge - 4).contains(&x)
            && (4..edge - 4).contains(&y)
            && qr[(x - 4, y - 4)] == Color::Dark;
        let v = if ink { 0 } else { 255 };
        *pixel = Rgb8Pixel::new(v, v, v);
    }
    Ok(Image::from_rgb8(pixels))
}

impl State {
    pub(super) fn phone_request(&mut self, u: &AppWindow, action: Action) {
        self.phone.pending = None;
        self.phone.next = None;
        let local = self.local.clone();
        // A window can close before its Open response reaches the UI event loop.
        let opened = (action == Action::Open).then(|| {
            let (tx, rx) = mpsc::channel();
            self.phone.opening = Some(rx);
            tx
        });
        self.job(u, async move {
            let value = pairing::request(&local, action).await?;
            if let Some(tx) = opened {
                let _ = tx.send(value["active"] == true);
            }
            Ok(Update::Phone(action, value))
        });
    }

    pub(super) fn show_phone(
        &mut self,
        u: &AppWindow,
        action: Action,
        value: &Value,
    ) -> Result<()> {
        if value["active"] != true {
            self.reset_phone(u);
            if action == Action::Unpair {
                panel(
                    u,
                    "Phone unpaired",
                    "The old link can no longer be used.",
                    "",
                    &["Owner playground", "Close"],
                );
            } else if value["playground"] != true {
                panel(
                    u,
                    "Pair phone",
                    "Enable the owner playground first. Restart the local engine after changing owner mode.",
                    "",
                    &["Enable playground", "Local engine", "Close"],
                );
            } else if value["goal"] == 0 {
                panel(
                    u,
                    "Pair phone",
                    "This engine is using the contributor set. Restart it in owner mode before pairing here.",
                    "",
                    &["Local engine", "Close"],
                );
            } else {
                panel(
                    u,
                    "Pair phone",
                    "Start a private playground page for your phone? The service uses Tailscale when available or plain HTTP on your local network. Anyone with the link can review or change takes. Use a trusted network.",
                    "",
                    &["Start phone page", "Close"],
                );
            }
            return Ok(());
        }
        if action == Action::Open {
            self.phone.owned = true;
            self.phone.opening = None;
        }
        let url = value["url"].as_str().context("Missing phone link")?;
        ensure!(
            url.starts_with("https://") || url.starts_with("http://"),
            "Unexpected phone link"
        );
        // Keep the pairing code intact even when the host name needs its own line.
        let (origin, key) = url
            .trim_end_matches('/')
            .rsplit_once('/')
            .context("Invalid phone link")?;
        let display = format!("{origin}/\n{key}/");
        if u.get_phone_link().as_str() != display {
            u.set_phone_code(code(url)?);
            u.set_phone_link(display.into());
        }
        let status = if value["connected"] == true {
            "Phone connected"
        } else {
            "Scan with your phone"
        };
        if u.get_panel() != "Phone link" {
            panel(u, "Phone link", "", "", &["Unpair phone"]);
        }
        u.set_phone_active(true);
        u.set_detail(
            format!(
                "{status}\n{}\n{}",
                pairing::count(value),
                pairing::transport(value)
            )
            .into(),
        );
        self.phone.next = Some(Instant::now() + Duration::from_secs(1));
        Ok(())
    }

    pub(super) fn poll_phone(&mut self, u: &AppWindow) {
        if u.get_panel() != "Phone link" || u.get_busy() {
            self.phone.pending = None;
            return;
        }
        if let Some(rx) = &self.phone.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.phone.pending = None;
                    if result
                        .and_then(|v| self.show_phone(u, Action::Status, &v))
                        .is_err()
                    {
                        panel(
                            u,
                            "Pair phone",
                            "Connection lost. Check the local engine before using the link.",
                            "",
                            &["Pair phone", "Local engine", "Close"],
                        );
                    }
                }
                Err(mpsc::TryRecvError::Empty) => (),
                Err(_) => self.phone.pending = None,
            }
        } else if self.phone.next.is_some_and(|t| Instant::now() >= t) {
            let (tx, rx) = mpsc::channel();
            self.phone.pending = Some(rx);
            let local = self.local.clone();
            self.rt.spawn(async move {
                let _ = tx.send(pairing::request(&local, Action::Status).await);
            });
        }
    }

    pub(super) fn reset_phone(&mut self, u: &AppWindow) {
        self.phone = Phone::default();
        u.set_phone_active(false);
        u.set_phone_link("".into());
        u.set_phone_code(Image::default());
    }

    pub(super) fn pause_phone(&self) {
        if self.phone.owned
            || self
                .phone
                .opening
                .as_ref()
                .is_some_and(|rx| rx.recv_timeout(Duration::from_secs(21)) == Ok(true))
        {
            self.rt.block_on(async {
                let _ = tokio::time::timeout(
                    Duration::from_secs(5),
                    pairing::request(&self.local, Action::Pause),
                )
                .await;
            });
        }
    }
}
