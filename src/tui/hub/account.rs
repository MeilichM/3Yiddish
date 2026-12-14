use super::*;
#[cfg(not(target_os = "android"))]
pub(super) async fn session() -> Result<Option<Api>> {
    let token = tokio::task::spawn_blocking(|| client::desktop::token("cli")).await??;
    token
        .map(|t| Ok(Api::new(t)?.with_home(&crate::paths::home()?)))
        .transpose()
}
#[cfg(target_os = "android")]
pub(super) async fn session() -> Result<Option<Api>> {
    bail!("Use the Android app for secure JTech sign-in")
}
pub(super) async fn connected() -> Result<Api> {
    session().await?.context("Sign in with JTech Forums first")
}
pub(super) async fn balance() -> Result<Reply> {
    let Some(h) = session().await? else {
        return Ok(Reply::SignedOut);
    };
    let (name, n) = match h.credits().await {
        Ok(pair) => pair,
        Err(e) if e.is::<client::SessionExpired>() => return Err(e),
        Err(_) => return Ok(Reply::UnknownBalance),
    };
    Ok(Reply::Balance(name, n))
}

pub(super) async fn request(
    action: Action,
    devices: Vec<client::devices::Device>,
    input: String,
    locked: bool,
) -> Result<Reply> {
    #[cfg(not(target_os = "android"))]
    use client::desktop;
    if action == Balance {
        return balance().await;
    }
    #[cfg(not(target_os = "android"))]
    if action == Login {
        return Ok(Reply::LoginReturn(desktop::tui_login().await?));
    }
    let h = connected().await?;
    match action {
        #[cfg(not(target_os = "android"))]
        Logout | All => {
            let result = if action == All {
                h.revoke_all().await?;
                Ok(())
            } else {
                h.revoke().await
            };
            tokio::task::spawn_blocking(|| desktop::forget("cli")).await??;
            if result.is_err() {
                return Ok(Reply::LocalLogout);
            }
            Ok(Reply::SignedOut)
        }
        #[cfg(not(target_os = "android"))]
        Renew => {
            h.renew(|old, new| desktop::replace("cli", old, new))
                .await?;
            Ok(Reply::Message("This session was renewed.".into()))
        }
        Devices | Revoke(_) => {
            if let Revoke(i) = action {
                h.revoke_device(devices.get(i).context("Refresh devices first")?)
                    .await?;
            }
            Ok(Reply::Devices(h.devices().await?))
        }
        History => {
            let (title, lines) = match h.ledger().await? {
                Ledger::BalanceOnly(user, n) => (
                    format!("@{user} · {} credits", format_credits(n)),
                    vec!["Activity is unavailable on this server.".into()],
                ),
                Ledger::Available(l) => {
                    let mut lines = vec![format!(
                        "Daily audio limit · {} minutes",
                        l.daily_audio_limit_min
                    )];
                    if l.entries.is_empty() {
                        lines.push("No activity yet.".into())
                    }
                    lines.extend(l.entries.iter().map(|entry| {
                        format!(
                            "{}  {}  {}  ·  {}",
                            entry.date(),
                            entry.change(),
                            entry.label(),
                            entry.balance_label()
                        )
                    }));
                    (
                        format!(
                            "@{} · {} credits",
                            l.jtech_username,
                            format_credits(l.balance_credits)
                        ),
                        lines,
                    )
                }
            };
            Ok(Reply::Page(Panel::info(&title, &lines.join("\n"))))
        }
        Privacy | Diagnostics(_) | Sharing(_) | Delete => {
            let p = match action {
                Delete => h.delete_telemetry().await?,
                Diagnostics(v) => h.privacy(Some(Change::Diagnostics(v))).await?,
                Sharing(v) => h.privacy(Some(Change::ModelSharing(v))).await?,
                _ => h.privacy(None).await?,
            };
            let mut page = Panel::new("Hosted privacy", "Optional sharing for your JTech account");
            if locked {
                page.body =
                    "Private Note is required on this device. New sharing is disabled.".into();
            }
            if !locked || p.consent_diagnostics {
                page.toggle(
                    "Diagnostics",
                    p.consent_diagnostics,
                    Diagnostics(!p.consent_diagnostics),
                );
            }
            if !locked || p.consent_model_sharing {
                page.toggle(
                    "Model sharing",
                    p.consent_model_sharing,
                    Sharing(!p.consent_model_sharing),
                );
            }
            page.add("Turn off both and delete telemetry", Delete);
            Ok(Reply::Page(page))
        }
        Job => Ok(Reply::Job(h.job(&input).await?)),
        Clip => Ok(Reply::Clip(h.clip().await?)),
        _ => bail!("This operation requires the desktop client"),
    }
}
