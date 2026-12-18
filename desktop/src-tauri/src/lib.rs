//! Shreiber: Yiddish speech to text in a native window, on the engine in the repository root.
//! Everything runs in this process: microphone, model download and transcription. No server,
//! no terminal. Nothing is sent anywhere unless the person says yes to sharing or presses
//! Send under Contribute (`contribute.rs`).
mod contribute;
mod permissions;
mod pill;
mod ptt;
mod update;

use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{
    AppHandle, Emitter, Manager, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use three_yiddish::{
    asr::{self, Compute, Engine},
    audio::{Playback, Recorder},
    model, paths,
};

/// Started by the system at sign-in: stay in the tray instead of opening the window.
const HIDDEN: &str = "--hidden";

/// Bars in a voice note's wave.
const PEAKS: usize = 56;

#[derive(Default)]
pub(crate) struct Core {
    engine: Mutex<Option<Arc<Engine>>>,
    /// Another installed model, loaded to transcribe a message again with it (Transcribe again's
    /// model menu): its version and engine. The active model is not changed.
    other: Mutex<Option<(String, Arc<Engine>)>>,
    /// The take being recorded (from the window or from push-to-talk) and when it began.
    recording: Mutex<Option<(Recorder, Instant)>>,
    /// The take was started by the push-to-talk shortcut.
    ptt: AtomicBool,
    /// The push-to-talk shortcut in use, and why the saved one could not be used.
    shortcut: Mutex<Option<String>>,
    shortcut_error: Mutex<Option<String>>,
    /// The last decoded audio, so importing then transcribing a file decodes it once.
    decoded: Mutex<Option<(PathBuf, Arc<Vec<f32>>)>>,
    contribute: contribute::Contribute,
    /// The voice note playing on the speakers (Linux; see `play_start`) and its number.
    playback: Mutex<Option<(u32, Playback)>>,
    plays: AtomicU32,
}

type Shared<'a> = State<'a, Arc<Core>>;
type Out<T> = Result<T, String>;

fn fail(e: impl std::fmt::Display) -> String {
    format!("{e:#}")
}
fn plain(e: anyhow::Error) -> String {
    model::plain_error(&e)
}

impl Core {
    /// The loaded engine, loading the active model on first use.
    fn engine(&self) -> anyhow::Result<Arc<Engine>> {
        let mut slot = self.engine.lock().map_err(|_| anyhow::anyhow!("engine lock"))?;
        if let Some(engine) = slot.as_ref() {
            return Ok(engine.clone());
        }
        let (_, model, vad) = model::current(&paths::models())
            .ok_or_else(|| anyhow::anyhow!("No speech model yet. Download it first."))?;
        let engine = Arc::new(Engine::load(&model, vad.as_deref(), asr::preferred())?);
        *slot = Some(engine.clone());
        Ok(engine)
    }
    /// The engine for one installed model: the active one's, or another kept loaded beside it.
    fn engine_for(&self, version: Option<&str>) -> anyhow::Result<Arc<Engine>> {
        let root = paths::models();
        let active = model::current(&root).map(|(v, ..)| v);
        let Some(version) = version.filter(|v| active.as_deref() != Some(*v)) else {
            return self.engine();
        };
        let mut slot = self.other.lock().map_err(|_| anyhow::anyhow!("engine lock"))?;
        if let Some((v, engine)) = slot.as_ref()
            && v == version
        {
            return Ok(engine.clone());
        }
        *slot = None; // one model at a time beside the active one
        if !model::installed(&root).iter().any(|(v, _)| v == version) {
            anyhow::bail!("That model is no longer on this computer.");
        }
        let dir = root.join(version);
        let manifest: model::Manifest = serde_json::from_slice(&std::fs::read(dir.join("model.json"))?)?;
        let file = |role: &str| {
            manifest.files.iter().find(|f| f.role == role).map(|f| dir.join(&f.name)).filter(|p| p.is_file())
        };
        let transcribe = file("transcribe").ok_or_else(|| anyhow::anyhow!("That model is incomplete."))?;
        let engine = Arc::new(Engine::load(&transcribe, file("vad").as_deref(), asr::preferred())?);
        *slot = Some((version.to_owned(), engine.clone()));
        Ok(engine)
    }
    fn drop_engine(&self) {
        if let Ok(mut slot) = self.engine.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = self.other.lock() {
            *slot = None;
        }
    }
    /// 16 kHz mono samples of an audio file, reusing the last decode.
    fn decode(&self, path: &Path) -> anyhow::Result<Arc<Vec<f32>>> {
        if let Ok(cache) = self.decoded.lock()
            && let Some((p, pcm)) = cache.as_ref()
            && p == path
        {
            return Ok(pcm.clone());
        }
        let pcm = Arc::new(asr::decode(std::fs::read(path)?)?);
        if let Ok(mut cache) = self.decoded.lock() {
            *cache = Some((path.to_owned(), pcm.clone()));
        }
        Ok(pcm)
    }
}

fn recordings() -> anyhow::Result<PathBuf> {
    let dir = std::path::absolute(paths::at("state/desktop/recordings"))?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn new_id() -> String {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:03}", t.as_secs(), t.subsec_millis())
}

/// The loudest moment in each of `PEAKS` slices, scaled so the loudest bar is full height.
fn peaks(pcm: &[f32]) -> Vec<f32> {
    if pcm.is_empty() {
        return vec![0.0; PEAKS];
    }
    let size = pcm.len().div_ceil(PEAKS).max(1);
    let raw: Vec<f32> = pcm
        .chunks(size)
        .map(|c| c.iter().fold(0f32, |m, v| m.max(v.abs())))
        .collect();
    let top = raw.iter().copied().fold(0f32, f32::max).max(1e-4);
    raw.into_iter().map(|v| (v / top).sqrt()).collect()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    app_version: &'static str,
    model: Option<String>,
    /// Every model on disk that can be run, for the model tag's menu.
    models: Vec<Installed>,
    /// The active model runs on the processor only (the Omnilingual-based one), so the
    /// graphics card is not offered while it is in use.
    cpu_only: bool,
    compute: &'static str,
    gpu_available: bool,
    gpu_name: Option<String>,
}

#[derive(Serialize)]
struct Installed {
    version: String,
    /// The name to show: the model's own label, else its version.
    label: String,
}

/// A model that can be picked in the model tag's menu: on disk, or published and not yet
/// downloaded (`size` is what a download takes).
#[derive(Serialize)]
struct Listed {
    version: String,
    label: String,
    size: u64,
    installed: bool,
    /// A word on what it is good at ("fast", "slow"), from the catalog.
    tag: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Family {
    label: String,
    version: String,
    older: Option<String>,
    active: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Clip {
    id: String,
    path: String,
    name: String,
    seconds: f32,
    peaks: Vec<f32>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Transcript {
    text: String,
    ms: u64,
    compute: &'static str,
    /// The model that wrote it (its version).
    model: Option<String>,
}

/// Keep a finished take as a WAV file: the voice note.
pub(crate) fn save_take(core: &Core, pcm: Vec<f32>) -> Out<Clip> {
    if pcm.len() < 16_000 / 4 {
        return Err("That was too short to hear anything.".into());
    }
    let id = new_id();
    let path = recordings().map_err(fail)?.join(format!("{id}.wav"));
    std::fs::write(&path, asr::wav(&pcm).map_err(fail)?).map_err(fail)?;
    let clip = Clip {
        id,
        name: "Recording".into(),
        path: path.to_string_lossy().into_owned(),
        seconds: pcm.len() as f32 / 16_000.0,
        peaks: peaks(&pcm),
    };
    *core.decoded.lock().map_err(fail)? = Some((path, Arc::new(pcm)));
    Ok(clip)
}

/// Transcribe one file. `recorded`: made in the app (else a file brought in), which sharing
/// is told when it is on.
/// `version`: the installed model to transcribe with; None for the active one.
pub(crate) fn transcribe_blocking(
    core: &Core,
    path: &str,
    recorded: bool,
    version: Option<&str>,
) -> Out<Transcript> {
    let began = Instant::now();
    let mut engine_name = None;
    let result = (|| {
        let engine = core.engine_for(version).map_err(fail)?;
        let model = version
            .map(str::to_owned)
            .or_else(|| model::current(&paths::models()).map(|(v, ..)| v));
        engine_name = Some(engine.compute().name());
        let pcm = core.decode(Path::new(path)).map_err(fail)?;
        let began = Instant::now();
        let text = engine.transcribe(&pcm).map_err(fail)?;
        // The GPU may have given way to the CPU on first use.
        engine_name = Some(engine.compute().name());
        Ok(Transcript {
            text: text.trim().to_owned(),
            ms: began.elapsed().as_millis() as u64,
            compute: engine.compute().name(),
            model,
        })
    })();
    contribute::shared(
        Path::new(path),
        recorded,
        began.elapsed(),
        engine_name,
        &result.as_ref().map(|t| t.text.clone()).map_err(Clone::clone),
    );
    result
}

#[derive(Serialize, Clone)]
struct Progress {
    file: String,
    done: u64,
    total: u64,
}

#[derive(Serialize)]
struct Level {
    level: f32,
    seconds: f32,
    failed: Option<String>,
}

#[tauri::command]
fn status(core: Shared) -> Status {
    let current = model::current(&paths::models());
    let cpu_only = current
        .as_ref()
        .is_some_and(|(_, file, _)| model::settings(file).omnilingual);
    let loaded = core.engine.lock().ok().and_then(|e| e.as_ref().map(|e| e.compute()));
    let compute = loaded.unwrap_or_else(|| {
        if asr::gpu_usable() && !cpu_only { asr::preferred() } else { Compute::Cpu }
    });
    Status {
        app_version: env!("CORE_VERSION"),
        model: current.map(|(v, ..)| v),
        models: model::installed(&paths::models())
            .into_iter()
            .map(|(version, label)| Installed { version, label })
            .collect(),
        cpu_only,
        compute: compute.name(),
        gpu_available: asr::gpu_usable(),
        gpu_name: asr::gpu_name(),
    }
}

/// Is there a newer version of a model already on this computer? A model nobody downloaded is
/// not an update (it is offered in the menu instead), and a model put in by hand is never
/// offered a replacement. Silent when offline.
#[tauri::command]
async fn newer_model() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        let root = paths::models();
        !model::current_is_local(&root) && model::wanted(&root).unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

/// Every model this computer can run, downloaded or not, the main one first. Without a
/// connection, the models this build knows of, and what is on disk.
#[tauri::command]
async fn model_catalog() -> Vec<Listed> {
    tauri::async_runtime::spawn_blocking(|| {
        model::catalog(&paths::models())
            .into_iter()
            .map(|l| Listed { version: l.version, label: l.label, size: l.size, installed: l.installed, tag: l.tag })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Sends download progress to the window as `model-progress` events, ten a second at most.
fn progress_to(app: AppHandle) -> impl FnMut(&str, u64, u64) {
    let mut last = Instant::now();
    move |file, done, total| {
        if done == total || last.elapsed().as_millis() > 100 {
            last = Instant::now();
            let _ = app.emit("model-progress", Progress { file: file.into(), done, total });
        }
    }
}

/// The first model, or the newer versions of the models on this computer. Never a model
/// nobody asked for: that one comes from `download_model`.
#[tauri::command]
async fn pull_model(app: AppHandle, core: Shared<'_>) -> Out<String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let version = model::pull_updates(&paths::models(), &mut progress_to(app)).map_err(plain)?;
        core.drop_engine();
        Ok(version)
    })
    .await
    .map_err(fail)?
}

/// Download one published model (asked for in the model tag's menu) and make it the active one.
#[tauri::command]
async fn download_model(version: String, app: AppHandle, core: Shared<'_>) -> Out<String> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let version = model::pull_one(&paths::models(), &version, &mut progress_to(app)).map_err(plain)?;
        core.drop_engine();
        Ok(version)
    })
    .await
    .map_err(fail)?
}

/// Each kind of model on this computer (Whisper, Omnilingual), for Settings: the version in
/// use and the one Roll back goes to.
#[tauri::command]
fn model_families() -> Vec<Family> {
    model::families(&paths::models())
        .into_iter()
        .map(|f| Family { label: f.label, version: f.version, older: f.older, active: f.active })
        .collect()
}

/// Roll one kind of model back to `older` (from `model_families`), which becomes the active one.
#[tauri::command]
fn rollback_model(older: String, core: Shared) -> Out<()> {
    model::roll_back_to(&paths::models(), &older).map_err(fail)?;
    core.drop_engine();
    Ok(())
}

/// Make one of the installed models the active one; returns its name. Nothing is deleted, and
/// the one it replaces is what Roll back returns to (as with any model switch).
#[tauri::command]
fn switch_model(version: String, core: Shared) -> Out<String> {
    let root = paths::models();
    let label = model::installed(&root)
        .into_iter()
        .find(|(v, _)| *v == version)
        .map(|(_, label)| label)
        .ok_or("That model is not installed.")?;
    let now = model::current(&root).map(|(v, ..)| v);
    if now.as_deref() != Some(version.as_str()) {
        if let Some(old) = now {
            write_atomic(&root.join("previous"), &old).map_err(fail)?;
        }
        write_atomic(&root.join("current"), &version).map_err(fail)?;
        core.drop_engine();
    }
    Ok(label)
}

/// The core's model folder keeps `current` and `previous` as one-line files; replace one whole.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

/// Load the model in the background so the first transcription does not wait for it.
#[tauri::command]
async fn warm(core: Shared<'_>) -> Out<()> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || core.engine().map(|_| ()).map_err(fail))
        .await
        .map_err(fail)?
}

#[tauri::command]
fn set_compute(mode: String, core: Shared) -> Out<()> {
    let compute = Compute::parse(&mode).ok_or("mode must be gpu or cpu")?;
    if compute == Compute::Gpu && !asr::gpu_usable() {
        return Err("No usable graphics card on this computer.".into());
    }
    if compute == Compute::Gpu
        && model::current(&paths::models()).is_some_and(|(_, file, _)| model::settings(&file).omnilingual)
    {
        return Err("This model runs on the processor only; switch to the Whisper-based model to use the graphics card.".into());
    }
    asr::remember(compute).map_err(fail)?;
    core.drop_engine();
    Ok(())
}

#[tauri::command]
fn record_start(core: Shared) -> Out<()> {
    let mut slot = core.recording.lock().map_err(fail)?;
    if slot.is_some() {
        return Err("Already recording.".into());
    }
    *slot = Some((Recorder::start_now(), Instant::now()));
    Ok(())
}

#[tauri::command]
fn record_level(core: Shared) -> Level {
    let mut slot = match core.recording.lock() {
        Ok(slot) => slot,
        Err(_) => return Level { level: 0.0, seconds: 0.0, failed: None },
    };
    match slot.as_mut() {
        Some((rec, began)) => Level {
            level: rec.level(),
            seconds: began.elapsed().as_secs_f32(),
            failed: rec.failed(),
        },
        None => Level { level: 0.0, seconds: 0.0, failed: None },
    }
}

#[tauri::command]
fn record_cancel(app: AppHandle, core: Shared) {
    if let Ok(mut slot) = core.recording.lock() {
        *slot = None;
    }
    if core.ptt.swap(false, Ordering::SeqCst) {
        pill::hide(&app, Duration::ZERO);
    }
}

/// Stop the microphone and keep the take as a WAV file: the voice note.
#[tauri::command]
async fn record_stop(app: AppHandle, core: Shared<'_>) -> Out<Clip> {
    let (rec, _) = core
        .recording
        .lock()
        .map_err(fail)?
        .take()
        .ok_or("Not recording")?;
    // A push-to-talk take stopped from the window: the window transcribes it, not the pill.
    if core.ptt.swap(false, Ordering::SeqCst) {
        pill::hide(&app, Duration::ZERO);
    }
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || save_take(&core, rec.stop().map_err(fail)?))
    .await
    .map_err(fail)?
}

/// A file from disk (drag and drop): decode it to check it is audio and draw its wave.
#[tauri::command]
async fn import_path(path: String, core: Shared<'_>) -> Out<Clip> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(path);
        let pcm = core
            .decode(&path)
            .map_err(|_| "That file is not audio this app can read (try WAV, MP3, M4A, OGG or FLAC).")?;
        Ok(Clip {
            id: new_id(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: path.to_string_lossy().into_owned(),
            seconds: pcm.len() as f32 / 16_000.0,
            peaks: peaks(&pcm),
        })
    })
    .await
    .map_err(fail)?
}

/// A file handed over as bytes (the + button or Ctrl+V): saved next to the recordings first.
#[tauri::command]
async fn import_bytes(request: tauri::ipc::Request<'_>, core: Shared<'_>) -> Out<Clip> {
    // The bytes come raw over Tauri's ipc: protocol (allowed in tauri.conf.json's CSP). If the
    // webview ever falls back to postMessage, they arrive as a JSON array of numbers instead.
    let bytes: Vec<u8> = match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => bytes.clone(),
        tauri::ipc::InvokeBody::Json(json) => {
            serde_json::from_value(json.clone()).map_err(|_| "Expected the file's bytes")?
        }
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_else(|| "audio".into());
    let ext = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("bin")
        .to_owned();
    let path = recordings().map_err(fail)?.join(format!("{}.{ext}", new_id()));
    std::fs::write(&path, bytes).map_err(fail)?;
    let mut clip = import_path(path.to_string_lossy().into_owned(), core).await?;
    clip.name = name;
    Ok(clip)
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
async fn transcribe(
    path: String,
    recorded: bool,
    model: Option<String>,
    core: Shared<'_>,
) -> Out<Transcript> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        transcribe_blocking(&core, &path, recorded, model.as_deref())
    })
        .await
        .map_err(fail)?
}

/// Let the window stream one audio file (a voice note, or a file brought in) for playback.
/// The asset scope starts empty; only files the app shows are added.
#[tauri::command]
fn allow_audio(path: String, app: AppHandle) -> Out<()> {
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err("The recording is no longer on this computer.".into());
    }
    app.asset_protocol_scope().allow_file(&path).map_err(fail)
}

/// Where a voice note playing on the speakers has got.
#[derive(Serialize)]
struct Played {
    at: f32,
    done: bool,
}

/// Play a voice note on the speakers from `at` seconds, stopping any other; returns its number
/// and length. Linux uses this instead of the window's own audio, which needs GStreamer's
/// audio plugins and takes the window down when they are missing. Mac and Windows play in
/// the window.
#[tauri::command]
async fn play_start(path: String, at: f32, core: Shared<'_>) -> Out<(u32, Option<f32>)> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = PathBuf::from(path);
        if !path.is_file() {
            return Err("The recording is no longer on this computer.".into());
        }
        if let Some((_, mut old)) = core.playback.lock().map_err(fail)?.take() {
            old.stop();
        }
        let playback = Playback::start(&path).map_err(fail)?;
        if at > 0.0 {
            playback.seek(at);
        }
        let seconds = playback.seconds();
        let id = core.plays.fetch_add(1, Ordering::Relaxed) + 1;
        *core.playback.lock().map_err(fail)? = Some((id, playback));
        Ok((id, seconds))
    })
    .await
    .map_err(fail)?
}

/// Where voice note `id` has got; `None` once another one took the speakers or it stopped.
#[tauri::command]
fn play_position(id: u32, core: Shared) -> Option<Played> {
    let mut slot = core.playback.lock().ok()?;
    let (playing, playback) = slot.as_mut()?;
    if *playing != id {
        return None;
    }
    let done = playback.done();
    let at = playback.position().unwrap_or(0.0);
    if done {
        *slot = None;
    }
    Some(Played { at, done })
}

/// Pause or resume voice note `id`; false when it no longer holds the speakers.
#[tauri::command]
fn play_pause(id: u32, paused: bool, core: Shared) -> bool {
    if let Ok(slot) = core.playback.lock()
        && let Some((playing, playback)) = slot.as_ref()
        && *playing == id
    {
        playback.set_paused(paused);
        return true;
    }
    false
}

#[tauri::command]
fn play_seek(id: u32, at: f32, core: Shared) {
    if let Ok(slot) = core.playback.lock()
        && let Some((playing, playback)) = slot.as_ref()
        && *playing == id
    {
        playback.seek(at);
    }
}

/// Delete a recording the app made (never a file the user dropped in from elsewhere).
#[tauri::command]
fn forget_audio(path: String) -> Out<()> {
    let dir = recordings().map_err(fail)?;
    let path = PathBuf::from(path);
    if path.parent() == Some(dir.as_path()) {
        let _ = std::fs::remove_file(path);
    }
    Ok(())
}

#[derive(Serialize)]
struct ShortcutInfo {
    shortcut: Option<String>,
    default: &'static str,
    error: Option<String>,
}

#[tauri::command]
fn shortcut_get(core: Shared) -> ShortcutInfo {
    ShortcutInfo {
        shortcut: core.shortcut.lock().ok().and_then(|s| s.clone()),
        default: ptt::DEFAULT,
        error: core.shortcut_error.lock().ok().and_then(|e| e.clone()),
    }
}

/// Use a new push-to-talk shortcut (None: switch push-to-talk off) and remember it. When the
/// new one cannot be taken, the old one stays.
#[tauri::command]
fn shortcut_set(shortcut: Option<String>, app: AppHandle, core: Shared) -> Out<()> {
    let shortcut = shortcut.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    let old = core.shortcut.lock().map_err(fail)?.clone();
    if let Err(e) = ptt::register(&app, shortcut.as_deref()) {
        let _ = ptt::register(&app, old.as_deref());
        return Err(e);
    }
    ptt::save(&ptt::Settings { push_to_talk: shortcut.clone() }).map_err(fail)?;
    // Turning push-to-talk on: ask now for the microphone and the permission to paste
    // (macOS), not mid-take.
    if shortcut.is_some() {
        permissions::ready(true);
    }
    *core.shortcut_error.lock().map_err(fail)? = None;
    set_tray_tooltip(&app, shortcut.as_deref());
    *core.shortcut.lock().map_err(fail)? = shortcut;
    Ok(())
}

/// Let go of the shortcut while the person presses keys to choose a new one, so pressing the
/// current one does not start a recording.
#[tauri::command]
fn shortcut_pause(paused: bool, app: AppHandle, core: Shared) -> Out<()> {
    let current = core.shortcut.lock().map_err(fail)?.clone();
    ptt::held::choosing(&app, paused);
    ptt::register(&app, if paused { None } else { current.as_deref() })
}

fn set_tray_tooltip(app: &AppHandle, shortcut: Option<&str>) {
    if let Some(tray) = app.tray_by_id("main") {
        let tip = match shortcut {
            Some(s) => format!("Shreiber: hold {s} to talk"),
            None => "Shreiber".into(),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}

#[tauri::command]
fn autostart_get(app: AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// Start Shreiber (in the tray) when the person signs in, so push-to-talk is always there.
#[tauri::command]
fn autostart_set(on: bool, app: AppHandle) -> Out<()> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    if on { launcher.enable() } else { launcher.disable() }.map_err(fail)
}

/// Shreiber was called 3Yiddish up to 0.7.2, and the system starts apps at sign-in by name: an
/// entry under the old name (pointing at the old program) becomes Shreiber's. Windows moves it
/// in the installer instead (windows/hooks.nsh).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn move_autostart(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
    #[cfg(target_os = "macos")]
    let old = home.join("Library/LaunchAgents/3Yiddish.plist");
    #[cfg(target_os = "linux")]
    let old = home.join(".config/autostart/3Yiddish.desktop");
    if old.exists() && std::fs::remove_file(&old).is_ok() {
        let _ = app.autolaunch().enable();
    }
}

fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        // macOS: in the Dock only while the window is open (see hide_window).
        #[cfg(target_os = "macos")]
        let _ = app.set_dock_visibility(true);
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Close the window but keep running in the tray (the menu bar on macOS), so push-to-talk
/// goes on working. On macOS the app also leaves the Dock until the window is opened again.
fn hide_window(window: &tauri::Window) {
    let _ = window.hide();
    #[cfg(target_os = "macos")]
    let _ = window.app_handle().set_dock_visibility(false);
}

/// The menu bar icon on macOS: the app icon's pixel shin (ש) with its dot, as a template image
/// (black on transparent; macOS draws it white or black to match the bar and the other icons).
/// The icon is 18 points tall (36 pixels at 2x); like most menu bar icons the drawing is about
/// 14 points of it, centred: each pixel is 3x3, so the 9 rows are 27 pixels, sharp.
#[cfg(target_os = "macos")]
fn menu_bar_icon() -> tauri::image::Image<'static> {
    const ROWS: [&str; 9] = [
        ".........#",
        "..........",
        "##..##..##",
        ".#...#...#",
        ".#...#...#",
        ".#..#....#",
        ".#.#.....#",
        ".##.....#.",
        ".#######..",
    ];
    const CELL: usize = 3;
    const TOP: usize = (36 - ROWS.len() * CELL) / 2;
    let (w, h) = (ROWS[0].len() * CELL, 36);
    let mut rgba = vec![0u8; w * h * 4];
    for (r, row) in ROWS.iter().enumerate() {
        for (c, b) in row.bytes().enumerate() {
            if b != b'#' {
                continue;
            }
            for y in TOP + r * CELL..TOP + (r + 1) * CELL {
                for x in c * CELL..(c + 1) * CELL {
                    rgba[(y * w + x) * 4 + 3] = 255;
                }
            }
        }
    }
    tauri::image::Image::new_owned(rgba, w as u32, h as u32)
}

/// The tray icon: it keeps push-to-talk reachable while the window is closed.
fn tray(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Shreiber", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Shreiber")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        // macOS: a click opens the menu, as with the other menu bar icons. Elsewhere a
        // left click opens the window and the right click the menu.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_window(tray.app_handle());
            }
        });
    #[cfg(target_os = "macos")]
    {
        builder = builder.icon(menu_bar_icon()).icon_as_template(true);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // All of the app's files (models, settings) live under its home folder, still called
    // 3yiddish, so the models earlier versions downloaded are found.
    // On Linux it stays in the folder it was started from: see `paths::use_home`.
    #[cfg(target_os = "linux")]
    let home = paths::use_home();
    #[cfg(not(target_os = "linux"))]
    let home = paths::enter_home();
    if let Err(e) = home {
        eprintln!("Shreiber: cannot open its data folder: {e:#}");
    }
    tauri::Builder::default()
        // Opening the app again while it runs in the tray brings back its window instead of
        // starting a second copy (which would fight over the microphone and the shortcut).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![HIDDEN]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| ptt::handle(app, event))
                .build(),
        )
        .manage(Arc::new(Core::default()))
        .setup(|app| {
            tray(app)?;
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            move_autostart(app.handle());
            // On Windows the header draws the window buttons itself (window-controls.tsx),
            // like the Mac's overlay title bar, so the system title bar goes. The shadow keeps
            // Windows 11's rounded corners and the edges for resizing.
            #[cfg(windows)]
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_decorations(false);
                let _ = window.set_shadow(true);
            }
            // The window is created hidden (no flash of an empty frame) and shown here,
            // unless the app was started at sign-in.
            if !std::env::args().any(|a| a == HIDDEN) {
                show_window(app.handle());
            } else {
                #[cfg(target_os = "macos")]
                let _ = app.handle().set_dock_visibility(false);
            }
            let core = app.state::<Arc<Core>>();
            let saved = ptt::load().push_to_talk;
            match ptt::register(app.handle(), saved.as_deref()) {
                Ok(()) => {
                    set_tray_tooltip(app.handle(), saved.as_deref());
                    *core.shortcut.lock().unwrap_or_else(|e| e.into_inner()) = saved;
                }
                Err(e) => *core.shortcut_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e),
            }
            // Shared transcriptions that have waited an hour go now.
            contribute::nudge(false);
            pill::create(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // With push-to-talk on, closing the window keeps the app in the tray, so the
            // shortcut goes on working. Quit from the tray icon. On macOS closing a window
            // never quits (it stays in the menu bar); Cmd+Q or the menu's Quit does.
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
            {
                let core = window.state::<Arc<Core>>();
                let listening = core.shortcut.lock().is_ok_and(|s| s.is_some());
                if listening || cfg!(target_os = "macos") {
                    api.prevent_close();
                    hide_window(window);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            autostart_get,
            autostart_set,
            shortcut_get,
            shortcut_set,
            shortcut_pause,
            status,
            newer_model,
            pull_model,
            model_catalog,
            download_model,
            model_families,
            rollback_model,
            switch_model,
            warm,
            set_compute,
            record_start,
            record_level,
            record_cancel,
            record_stop,
            import_path,
            import_bytes,
            transcribe,
            allow_audio,
            forget_audio,
            play_start,
            play_position,
            play_pause,
            play_seek,
            contribute::contribute_state,
            contribute::contribute_set,
            contribute::take_from,
            contribute::idea_next,
            contribute::take_finish,
            contribute::take_retry,
            contribute::take_review,
            contribute::take_delete,
            contribute::take_clip,
            contribute::send_takes,
            update::update_check,
            update::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Shreiber")
        .run(|_app, event| {
            // macOS: opening the app again (Finder, Spotlight, Dock) while it runs in the menu
            // bar brings back its window.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_window(_app);
            }
            // Quitting: shared transcriptions still waiting go now.
            if let tauri::RunEvent::Exit = event {
                contribute::flush();
                // macOS: AppKit's quit calls exit(), whose C++ static destructors include
                // ggml-metal's, which aborts when a model is still loaded on the GPU
                // (GGML_ASSERT rsets count == 0) and shows the "quit unexpectedly" box. A
                // speech model stays loaded for the app's lifetime (and a worker may hold one),
                // so leave without the destructors; everything worth keeping is written above.
                #[cfg(target_os = "macos")]
                {
                    update::relaunch_if_updating();
                    unsafe { libc::_exit(0) };
                }
            }
        });
}
