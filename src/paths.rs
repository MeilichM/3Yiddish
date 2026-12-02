//! Where 3Yiddish keeps its files.
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The home folder, once `use_home` has found it.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// The app's home: `$THREE_YIDDISH_HOME`, else the current folder when it already has
/// `state/` (running from a checkout), else the per-user data folder
/// (~/.local/share/3yiddish, %APPDATA%\3yiddish, ~/Library/Application Support/3yiddish),
/// or the folder named in that folder's `home` file.
pub fn home() -> Result<PathBuf> {
    if let Some(h) = std::env::var_os("THREE_YIDDISH_HOME") {
        return Ok(PathBuf::from(h));
    }
    let here = std::env::current_dir()?;
    let data = directories::ProjectDirs::from("", "", "3yiddish")
        .context("No home folder for this user")?
        .data_dir()
        .to_path_buf();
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

/// Move into the home folder so every `state/...` path resolves there.
// ponytail: one chdir at startup instead of threading a base path through every file path.
pub fn enter_home() -> Result<PathBuf> {
    let home = home()?;
    std::fs::create_dir_all(home.join("state"))?;
    std::env::set_current_dir(&home)?;
    Ok(home)
}

/// Find the home folder and point every path below at it, without moving into it. The desktop
/// app does this: on Linux its web view starts its helper programs from a path relative to the
/// folder the app started in (inside the AppImage), so moving away breaks the window.
pub fn use_home() -> Result<PathBuf> {
    let home = std::path::absolute(home()?)?;
    std::fs::create_dir_all(home.join("state"))?;
    let _ = ROOT.set(home.clone());
    Ok(home)
}

/// `rel` inside the home folder: absolute after `use_home`, else relative to the current
/// folder (the terminal app, which moved into the home folder with `enter_home`).
pub fn at(rel: impl AsRef<Path>) -> PathBuf {
    match ROOT.get() {
        Some(root) => root.join(rel),
        None => rel.as_ref().to_path_buf(),
    }
}

/// Downloaded models: state/models/<version>/ plus `current`/`previous` version files.
pub fn models() -> PathBuf {
    at("state/models")
}

/// The user's saved GPU/CPU choice (`gpu` or `cpu`); no file means automatic.
pub fn compute() -> PathBuf {
    at("state/compute")
}

/// Present where the playground (the phone benchmark) is switched on:
/// `3yiddish playground on`.
pub fn playground_marker() -> PathBuf {
    at("state/playground-on")
}

/// Written when someone reads the Contribute explanation and accepts it (the number of the
/// text they accepted). From then on the app's Contribute button opens the playground.
pub fn contribute_accepted() -> PathBuf {
    at("state/contribute-accepted")
}

/// The name a contributor last sent takes under.
pub fn contributor_name() -> PathBuf {
    at("state/contributor-name")
}

/// A contributor's takes, kept apart from the owner's own set in `free_bench`.
pub fn contributions() -> PathBuf {
    at("state/contributions")
}

/// The playground's takes: `items.jsonl` and `audio/`. A held-out exam, never training data.
pub fn free_bench() -> PathBuf {
    at("state/free-bench")
}

/// The code in the phone's pairing link (owner-only file).
pub fn pair_code() -> PathBuf {
    at("state/phone-pair-code")
}

/// The Tailscale HTTPS port a pairing set up, so it can be taken down after a crash.
pub fn pair_serve() -> PathBuf {
    at("state/phone-pair-serve")
}

/// The answer to "Share what you transcribe?": `yes` or `no`; no file means never asked.
pub fn share() -> PathBuf {
    at("state/share")
}

/// What sharing has queued and not sent yet (deleted when sharing is switched off).
pub fn share_queue() -> PathBuf {
    at("state/share-queue")
}
