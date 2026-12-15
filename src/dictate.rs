//! Typing the words into the app the person is in: push-to-talk's last step. The words go on
//! the clipboard and the app presses Paste (Wayland: `wtype` types them).
use anyhow::{Context, Result, bail};

/// Put the text into the focused field. Wayland: `wtype` types it directly. Elsewhere: copy it
/// and press Ctrl+V (Cmd+V on macOS), then restore the old clipboard. Pasting is far more
/// reliable for Yiddish letters than simulating each key.
pub fn type_text(text: &str) -> Result<()> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let status = std::process::Command::new("wtype")
            .arg("--")
            .arg(text)
            .status()
            .context("Install `wtype` to type into apps on Wayland")?;
        if !status.success() {
            bail!("wtype failed");
        }
        return Ok(());
    }
    type_on_desktop(text)
}

/// Whether this app may press keys in other apps, which pasting the words needs. Only macOS
/// asks for it (Privacy & Security > Accessibility); with `ask`, macOS shows its dialog when
/// the permission is missing. Push-to-talk checks this before recording, so nobody says a
/// whole sentence only to find it cannot be pasted.
pub fn can_type(ask: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> bool;
        }
        if unsafe { AXIsProcessTrusted() } {
            return true;
        }
        if ask {
            use std::sync::atomic::{AtomicBool, Ordering};
            static ASKED: AtomicBool = AtomicBool::new(false);
            if !ASKED.swap(true, Ordering::SeqCst) {
                // enigo opens macOS's dialog when it may not type (its default settings),
                // which also puts the app in the Accessibility list.
                let _ = enigo::Enigo::new(&enigo::Settings::default());
            } else {
                // macOS shows that dialog only once; after that, open the list itself.
                let _ = std::process::Command::new("open")
                    .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
                    .spawn();
            }
        }
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ask;
        true
    }
}

fn type_on_desktop(text: &str) -> Result<()> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    let mut clipboard = arboard::Clipboard::new()?;
    let previous = clipboard.get_text().ok();
    clipboard.set_text(text.to_owned())?;
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let modifier = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    };
    enigo
        .key(modifier, Direction::Press)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    // macOS: the V key by its key code (kVK_ANSI_V). Key::Unicode('v') looks the key up in
    // the keyboard layout, which macOS allows only on the main thread; push-to-talk pastes
    // from a worker thread, and the lookup there killed the app. Cmd + this key is Paste
    // under any layout, Hebrew/Yiddish included.
    #[cfg(target_os = "macos")]
    let v = Key::Other(9);
    // Windows: the V key itself (VK_V). Key::Unicode('v') is looked up in the layout of the
    // app being typed into, and a Hebrew/Yiddish layout has no 'v', so enigo sent the letter
    // as text and Ctrl + it pasted nothing: the words went missing whenever that app was on
    // the Yiddish keyboard.
    #[cfg(windows)]
    let v = Key::V;
    #[cfg(not(any(target_os = "macos", windows)))]
    let v = Key::Unicode('v');
    enigo
        .key(v, Direction::Click)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    enigo
        .key(modifier, Direction::Release)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    if let Some(old) = previous {
        let _ = clipboard.set_text(old);
    }
    Ok(())
}
