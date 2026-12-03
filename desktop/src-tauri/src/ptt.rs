//! Push-to-talk: hold a shortcut in any app, speak, let go, and the Yiddish is typed where the
//! cursor is (and added to the app's history). The shortcut is the person's choice, saved in
//! state/desktop/settings.json; F9 until they pick another or switch it off.
use crate::{Clip, Core, Transcript, pill, save_take, transcribe_blocking};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};
use three_yiddish::audio::Recorder;

pub const DEFAULT: &str = "F9";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// None: push-to-talk is off. A missing field (a fresh install) means the default key.
    #[serde(default = "default_shortcut")]
    pub push_to_talk: Option<String>,
}
fn default_shortcut() -> Option<String> {
    Some(DEFAULT.into())
}
impl Default for Settings {
    fn default() -> Self {
        Self { push_to_talk: default_shortcut() }
    }
}

fn file() -> PathBuf {
    three_yiddish::paths::at("state/desktop/settings.json")
}
pub fn load() -> Settings {
    std::fs::read(file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub fn save(settings: &Settings) -> anyhow::Result<()> {
    std::fs::create_dir_all(three_yiddish::paths::at("state/desktop"))?;
    std::fs::write(file(), serde_json::to_vec_pretty(settings)?)?;
    Ok(())
}

/// Make `shortcut` the only global shortcut (None: none at all).
pub fn register(app: &AppHandle, shortcut: Option<&str>) -> Result<(), String> {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    held::watch(app, 0)?;
    #[cfg(target_os = "linux")]
    wayland::bind(app, None);
    if let Some(s) = shortcut {
        if let Some(mask) = held::parse(s) {
            return held::watch(app, mask);
        }
        // Wayland gives no app the keyboard of another: the desktop's shortcuts portal does.
        #[cfg(target_os = "linux")]
        if wayland::active() {
            wayland::bind(app, Some(s));
            return Ok(());
        }
        let parsed: Shortcut = s
            .parse()
            .map_err(|e| format!("“{s}” is not a shortcut this app can use ({e})."))?;
        shortcuts.register(parsed).map_err(|_| {
            format!("“{s}” could not be taken; another program may already use it. Try another.")
        })?;
    }
    Ok(())
}

/// What the window hears about a push-to-talk take, as `ptt` events.
#[derive(Serialize, Clone)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Event {
    Recording,
    Cancelled { reason: String },
    Transcribing { clip: Clip },
    Done { id: String, transcript: Transcript, typed: bool },
    Error { id: String, error: String },
}

pub fn handle(app: &AppHandle, event: ShortcutEvent) {
    match event.state {
        ShortcutState::Pressed => pressed(app),
        ShortcutState::Released => released(app),
    }
}

fn pressed(app: &AppHandle) {
    press(app, app.state::<Arc<Core>>().inner())
}

fn released(app: &AppHandle) {
    release(app.clone(), app.state::<Arc<Core>>().inner().clone())
}

/// Another key was pressed with the shortcut (Ctrl + Win + Right to change desktops): that
/// was not talking, so the take goes without a word.
fn cancelled(app: &AppHandle) {
    let core = app.state::<Arc<Core>>();
    if !core.ptt.swap(false, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut slot) = core.recording.lock() {
        *slot = None;
    }
    let _ = app.emit("ptt", Event::Cancelled { reason: String::new() });
    pill::hide(app, Duration::ZERO);
}

fn press(app: &AppHandle, core: &Core) {
    if core.ptt.load(Ordering::SeqCst) {
        return; // the key repeating while held
    }
    // macOS: without the microphone or the permission to paste, ask for it now and record
    // nothing, rather than let the person say a sentence that is then lost.
    if !crate::permissions::ready(true) {
        return;
    }
    let Ok(mut slot) = core.recording.lock() else { return };
    if slot.is_some() {
        return; // a take started in the window is going
    }
    let began = Instant::now();
    *slot = Some((Recorder::start_now(), began));
    core.ptt.store(true, Ordering::SeqCst);
    let _ = app.emit("ptt", Event::Recording);
    pill::show(app);
    // The longest take: it ends there as if the key were let go. A release can go missing
    // (the computer slept, the screen locked, the system kept the key), and the microphone
    // must not stay on until the next press.
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(three_yiddish::audio::MAX_SECONDS.into()));
        let core = app.state::<Arc<Core>>().inner().clone();
        let same = core
            .recording
            .lock()
            .is_ok_and(|s| s.as_ref().is_some_and(|(_, at)| *at == began));
        if same {
            release(app, core);
        }
    });
}

fn release(app: AppHandle, core: Arc<Core>) {
    if !core.ptt.swap(false, Ordering::SeqCst) {
        return;
    }
    let Some((recorder, _)) = core.recording.lock().ok().and_then(|mut s| s.take()) else {
        return;
    };
    std::thread::spawn(move || {
        let clip = match recorder
            .stop()
            .map_err(|e| format!("{e:#}"))
            .and_then(|pcm| save_take(&core, pcm))
        {
            Ok(clip) => clip,
            Err(reason) => {
                let _ = app.emit("ptt", Event::Cancelled { reason });
                pill::hide(&app, pill::MESSAGE);
                return;
            }
        };
        let id = clip.id.clone();
        let path = clip.path.clone();
        let _ = app.emit("ptt", Event::Transcribing { clip });
        match transcribe_blocking(&core, &path, true, None) {
            Ok(transcript) => {
                // Typed into the app the person is in; when that is this window, the text is
                // already on screen and pasting it would go nowhere useful.
                let here = app
                    .get_webview_window("main")
                    .is_some_and(|w| w.is_focused().unwrap_or(false));
                let typed = !transcript.text.is_empty()
                    && !here
                    && three_yiddish::dictate::type_text(&transcript.text).is_ok();
                // Nothing heard: the pill says so for a moment.
                let after = if transcript.text.is_empty() { pill::MESSAGE } else { Duration::ZERO };
                let _ = app.emit("ptt", Event::Done { id, transcript, typed });
                pill::hide(&app, after);
            }
            Err(error) => {
                let _ = app.emit("ptt", Event::Error { id, error });
                pill::hide(&app, pill::MESSAGE);
            }
        }
    });
}

/// Shortcuts of modifier keys alone ("Control+Super", held like Wispr Flow's Ctrl + Win)
/// cannot be global shortcuts, which need one ordinary key, so a keyboard hook watches for
/// them instead (Windows only).
pub mod held {
    use super::{cancelled, pressed, released};
    use std::sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
        mpsc,
    };
    use tauri::AppHandle;

    const CONTROL: u8 = 1;
    const ALT: u8 = 2;
    const SHIFT: u8 = 4;
    const SUPER: u8 = 8;

    /// The modifiers watched for (0: none).
    static WANT: AtomicU8 = AtomicU8::new(0);
    /// The person is choosing a shortcut in Settings.
    static CHOOSING: AtomicBool = AtomicBool::new(false);
    static STARTED: OnceLock<()> = OnceLock::new();

    /// A shortcut of two or more modifiers and nothing else, as their bits.
    pub fn parse(shortcut: &str) -> Option<u8> {
        let mut mask = 0;
        for part in shortcut.split('+') {
            mask |= match part.trim().to_ascii_lowercase().as_str() {
                "control" | "ctrl" => CONTROL,
                "alt" | "option" => ALT,
                "shift" => SHIFT,
                "super" | "meta" | "win" | "command" | "cmd" => SUPER,
                _ => return None,
            };
        }
        (mask.count_ones() >= 2).then_some(mask)
    }

    /// Hold these modifiers to talk (0: stop watching).
    pub fn watch(app: &AppHandle, mask: u8) -> Result<(), String> {
        if mask != 0 {
            start(app)?;
        }
        WANT.store(mask, SeqCst);
        Ok(())
    }

    /// While a shortcut is being chosen, Win or Alt let go does not open the Start menu (which
    /// would take the window away mid-choice).
    pub fn choosing(app: &AppHandle, on: bool) {
        if on && start(app).is_err() {
            return;
        }
        CHOOSING.store(on, SeqCst);
    }

    #[cfg(not(windows))]
    fn start(_: &AppHandle) -> Result<(), String> {
        let _ = (&STARTED, cancelled, pressed, released, mpsc::channel::<()>);
        Err("Modifier keys alone work as a shortcut on Windows only. Add a key to them.".into())
    }

    #[cfg(windows)]
    fn start(app: &AppHandle) -> Result<(), String> {
        STARTED.get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            win::hook(tx);
            let app = app.clone();
            std::thread::spawn(move || follow(app, rx));
        });
        Ok(())
    }

    /// The modifier a key is, as its bit.
    #[cfg(windows)]
    fn modifier(vk: u16) -> u8 {
        match vk {
            0x11 | 0xA2 | 0xA3 => CONTROL,
            0x12 | 0xA4 | 0xA5 => ALT,
            0x10 | 0xA0 | 0xA1 => SHIFT,
            0x5B | 0x5C => SUPER,
            _ => 0,
        }
    }

    /// Follows the keys (away from the hook, which must answer at once): the take starts when
    /// exactly the shortcut's modifiers are held, ends when one is let go, and is dropped when
    /// another key joins them.
    #[cfg(windows)]
    fn follow(app: AppHandle, keys: mpsc::Receiver<(u16, bool)>) {
        let (mut held, mut active, mut spoiled) = (0u8, false, false);
        for (vk, down) in keys {
            let want = WANT.load(SeqCst);
            // A key let go where the hook cannot see (the lock screen after Win + L) must not
            // stay held.
            held &= win::held();
            let m = modifier(vk);
            if m == 0 {
                if down {
                    if active {
                        active = false;
                        cancelled(&app);
                    }
                    spoiled |= held != 0;
                }
            } else {
                if down {
                    if held & m == 0 && CHOOSING.load(SeqCst) && m & (ALT | SUPER) != 0 {
                        win::mask();
                    }
                    held |= m;
                } else {
                    held &= !m;
                }
                if active && (want == 0 || held & want != want) {
                    active = false;
                    released(&app);
                } else if !active && !spoiled && want != 0 && held == want {
                    active = true;
                    if want & (ALT | SUPER) != 0 {
                        win::mask();
                    }
                    pressed(&app);
                }
            }
            if held == 0 {
                spoiled = false;
            }
        }
    }

    #[cfg(windows)]
    mod win {
        use super::{ALT, CONTROL, SHIFT, SUPER};
        use std::sync::{OnceLock, mpsc::Sender};
        use windows_sys::Win32::{
            Foundation::{LPARAM, LRESULT, WPARAM},
            UI::{
                Input::KeyboardAndMouse::{
                    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
                    SendInput,
                },
                WindowsAndMessaging::{
                    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW,
                    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
                },
            },
        };

        /// An unassigned key. Pressed while Win or Alt is down, it tells Windows they were
        /// used with another key, so letting go opens no Start menu or menu bar.
        const MASK: u16 = 0xE8;

        static SINK: OnceLock<Sender<(u16, bool)>> = OnceLock::new();

        pub fn hook(sink: Sender<(u16, bool)>) {
            if SINK.set(sink).is_err() {
                return;
            }
            std::thread::spawn(|| unsafe {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), std::ptr::null_mut(), 0);
                if hook.is_null() {
                    return;
                }
                // The hook is called from this thread's message loop.
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            });
        }

        unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if code == HC_ACTION as i32 {
                let key = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
                let vk = key.vkCode as u16;
                if vk != MASK {
                    let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                    if let Some(sink) = SINK.get() {
                        let _ = sink.send((vk, down));
                    }
                }
            }
            unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
        }

        pub fn mask() {
            let key = |flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: MASK, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                },
            };
            let inputs = [key(0), key(KEYEVENTF_KEYUP)];
            unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
        }

        /// The modifiers Windows sees held now, as bits.
        pub fn held() -> u8 {
            let down = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
            let mut bits = 0;
            if down(0x11) {
                bits |= CONTROL;
            }
            if down(0x12) {
                bits |= ALT;
            }
            if down(0x10) {
                bits |= SHIFT;
            }
            if down(0x5B) || down(0x5C) {
                bits |= SUPER;
            }
            bits
        }
    }
}

/// Push-to-talk on Wayland, where the global-shortcut plugin (X11 only) hears nothing: the
/// shortcut is bound through the desktop's GlobalShortcuts portal, which says when it is
/// pressed and let go. KDE and GNOME show the key the app asks for; Hyprland takes its key
/// from its own config (`bind = , F9, global, <app>:push-to-talk`).
#[cfg(target_os = "linux")]
mod wayland {
    use super::{pressed, released};
    use crate::Core;
    use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
    use futures_util::{StreamExt, stream};
    use std::sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering::SeqCst},
    };
    use tauri::{AppHandle, Manager};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

    const ID: &str = "push-to-talk";
    /// Push-to-talk is on (the portal's session stays open while it is off).
    static ON: AtomicBool = AtomicBool::new(false);
    /// The key last asked of the portal, and where to ask for another.
    static ASKED: Mutex<Option<String>> = Mutex::new(None);
    static REBIND: OnceLock<UnboundedSender<String>> = OnceLock::new();

    pub fn active() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    /// Hear `shortcut` (None: stop hearing it). The portal answers later, so a failure shows
    /// as the shortcut's error in Settings rather than here.
    pub fn bind(app: &AppHandle, shortcut: Option<&str>) {
        ON.store(shortcut.is_some(), SeqCst);
        let Some(s) = shortcut else { return };
        let trigger = trigger(s);
        {
            let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
            if asked.as_deref() == Some(trigger.as_str()) {
                return;
            }
            *asked = Some(trigger.clone());
        }
        if let Some(tx) = REBIND.get() {
            let _ = tx.send(trigger);
            return;
        }
        let (tx, rx) = unbounded_channel();
        let _ = tx.send(trigger);
        let _ = REBIND.set(tx);
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = listen(&app, rx).await {
                eprintln!("3Yiddish: push-to-talk through the desktop's shortcuts: {e}");
                let core = app.state::<Arc<Core>>();
                *core.shortcut_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!(
                    "This desktop did not give push-to-talk a shortcut ({e}). \
                     Recording in the window still works."
                ));
            }
        });
    }

    enum Heard {
        Down(bool),
        Up(bool),
        Bind(String),
    }

    async fn listen(app: &AppHandle, rx: UnboundedReceiver<String>) -> ashpd::Result<()> {
        // The portal gives shortcuts only to an app it can name; outside a sandbox the app says
        // its name itself (portals older than 1.19 cannot be told, and do not ask).
        let name = &app.config().identifier;
        entry(name);
        if let Ok(id) = name.parse()
            && let Err(e) = ashpd::register_host_app(id).await
        {
            eprintln!("3Yiddish: the desktop portal did not take the app's name: {e}");
        }
        let portal = GlobalShortcuts::new().await?;
        let session = portal.create_session().await?;
        let down = portal.receive_activated().await?.map(|a| Heard::Down(a.shortcut_id() == ID));
        let up = portal.receive_deactivated().await?.map(|a| Heard::Up(a.shortcut_id() == ID));
        let binds = stream::unfold(rx, |mut rx| async {
            rx.recv().await.map(|t| (Heard::Bind(t), rx))
        });
        let mut heard = std::pin::pin!(stream::select(stream::select(down, up), binds));
        while let Some(event) = heard.next().await {
            match event {
                Heard::Bind(trigger) => {
                    let shortcut = NewShortcut::new(ID, "Push-to-talk: hold to speak Yiddish")
                        .preferred_trigger(trigger.as_str());
                    portal.bind_shortcuts(&session, &[shortcut], None).await?.response()?;
                }
                Heard::Down(true) if ON.load(SeqCst) => pressed(app),
                Heard::Up(true) => released(app),
                _ => {}
            }
        }
        Ok(())
    }

    /// The portal knows an app by its desktop entry, named after the app's id. The packages'
    /// entry has another name (an AppImage has none), so the app writes a hidden one of its own.
    fn entry(id: &str) {
        let Some(data) = std::env::var_os("XDG_DATA_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".local/share")))
        else {
            return;
        };
        let Ok(program) = std::env::current_exe() else { return };
        // An AppImage is started by its own file, not the program inside it (when the program
        // is in this one: an AppImage that started the app passes its variables on).
        let inside = std::env::var_os("APPDIR").is_some_and(|dir| program.starts_with(dir));
        let exe = match std::env::var_os("APPIMAGE") {
            Some(image) if inside => std::path::PathBuf::from(image),
            _ => program,
        };
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=3Yiddish\nExec=\"{}\"\nIcon=3yiddish-desktop\nNoDisplay=true\n",
            exe.display()
        );
        let file = data.join("applications").join(format!("{id}.desktop"));
        if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
            let _ = std::fs::create_dir_all(data.join("applications"));
            let _ = std::fs::write(&file, text);
        }
    }

    /// "Control+Shift+KeyD" (the app's format) as the portal writes keys: "CTRL+SHIFT+d".
    fn trigger(shortcut: &str) -> String {
        shortcut
            .split('+')
            .map(|part| match part.trim().to_ascii_lowercase().as_str() {
                "control" | "ctrl" => "CTRL".to_owned(),
                "alt" | "option" => "ALT".to_owned(),
                "shift" => "SHIFT".to_owned(),
                "super" | "meta" | "win" | "command" | "cmd" => "LOGO".to_owned(),
                _ => {
                    let key = part.trim();
                    let key = key.strip_prefix("Key").or(key.strip_prefix("Digit")).unwrap_or(key);
                    if key.len() == 1 { key.to_ascii_lowercase() } else { key.to_owned() }
                }
            })
            .collect::<Vec<_>>()
            .join("+")
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn shortcuts_are_written_as_the_portal_writes_them() {
            assert_eq!(super::trigger("F9"), "F9");
            assert_eq!(super::trigger("Control+Shift+KeyD"), "CTRL+SHIFT+d");
            assert_eq!(super::trigger("Super+Digit1"), "LOGO+1");
            assert_eq!(super::trigger("Alt+Space"), "ALT+Space");
        }
    }
}
