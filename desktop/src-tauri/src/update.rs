//! Updating the app itself: a newer release on GitHub shows an Update button; one click
//! downloads the right file for this computer, installs it and opens the new version.
//!
//! The release carries `latest.json` (made by desktop-release.yml): each system's file and its
//! signature. Every file is signed with the project's private key and checked here against the
//! public key in tauri.conf.json, so only files the project made are ever installed.
//! To test against another `latest.json`, build with `--config` setting `plugins.updater.endpoints`
//! (plus `dangerousInsecureTransportProtocol` for a plain http one).
use crate::{Out, contribute, fail, talk};
use serde::Serialize;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The newer version found by the last check, ready to install.
static FOUND: Mutex<Option<Update>> = Mutex::new(None);
/// The app is closing to open its new version.
static RESTARTING: AtomicBool = AtomicBool::new(false);

/// Before the app closes for its new version: what quitting does anyway (shared
/// transcriptions go, chat's helpers stop), since on Windows the installer closes the app
/// without the usual goodbye.
fn tidy() {
    contribute::flush();
    talk::stop();
}

fn updater(app: &AppHandle) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
    app.updater_builder().on_before_exit(tidy).build()
}

/// The newer version's number, when GitHub has one; None when this is the latest (or offline).
#[tauri::command]
pub(crate) async fn update_check(app: AppHandle) -> Out<Option<String>> {
    let found = updater(&app).map_err(fail)?.check().await.map_err(fail)?;
    let version = found.as_ref().map(|u| u.version.clone());
    *FOUND.lock().map_err(fail)? = found;
    Ok(version)
}

#[derive(Serialize, Clone)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

/// Download the newer version (telling the window how far it got, `update-progress`), install
/// it and open it. Windows: the installer takes over, closes this app and opens the new one.
#[tauri::command]
pub(crate) async fn update_install(app: AppHandle) -> Out<()> {
    let update = FOUND
        .lock()
        .map_err(fail)?
        .take()
        .ok_or("Look for the update again.")?;
    let mut done = 0u64;
    let mut last = std::time::Instant::now();
    let progress = app.clone();
    let result = update
        .download_and_install(
            |chunk, total| {
                done += chunk as u64;
                if last.elapsed().as_millis() > 100 {
                    last = std::time::Instant::now();
                    let _ = progress.emit("update-progress", Progress { done, total });
                }
            },
            || {},
        )
        .await;
    if let Err(e) = result {
        // Kept, so Update can be tried again.
        *FOUND.lock().map_err(fail)? = Some(update);
        return Err(fail(e));
    }
    RESTARTING.store(true, Ordering::SeqCst);
    app.restart()
}

/// macOS: the app leaves with `_exit` (see the Exit handler in lib.rs), which skips Tauri's own
/// restart, so when it is closing for its new version it opens that itself first.
#[cfg(target_os = "macos")]
pub(crate) fn relaunch_if_updating() {
    if !RESTARTING.load(Ordering::SeqCst) {
        return;
    }
    // .../3Yiddish.app/Contents/MacOS/3yiddish-desktop → .../3Yiddish.app
    let bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.ancestors().nth(3).map(|p| p.to_path_buf()));
    if let Some(bundle) = bundle.filter(|b| b.extension().is_some_and(|e| e == "app")) {
        let _ = std::process::Command::new("/usr/bin/open")
            .arg("-n")
            .arg(bundle)
            .spawn();
    }
}
