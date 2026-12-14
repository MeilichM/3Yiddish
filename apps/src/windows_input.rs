//! Wine can report a letter as e.g. F21 while still providing correct WM_CHAR
//! text. Slint prioritizes the named key, dropping that text and its shortcuts.
use slint::{
    ComponentHandle,
    platform::WindowEvent as SlintEvent,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            event::{KeyEvent, WindowEvent},
            keyboard::{Key, KeyCode, PhysicalKey},
            platform::modifier_supplement::KeyEventExtModifierSupplement,
        },
    },
};
use std::collections::HashMap;

fn letter(event: &KeyEvent) -> Option<slint::SharedString> {
    use KeyCode::*;
    if !matches!(event.logical_key, Key::Named(_))
        || !matches!(
            event.physical_key,
            PhysicalKey::Code(
                KeyA | KeyB
                    | KeyC
                    | KeyD
                    | KeyE
                    | KeyF
                    | KeyG
                    | KeyH
                    | KeyI
                    | KeyJ
                    | KeyK
                    | KeyL
                    | KeyM
                    | KeyN
                    | KeyO
                    | KeyP
                    | KeyQ
                    | KeyR
                    | KeyS
                    | KeyT
                    | KeyU
                    | KeyV
                    | KeyW
                    | KeyX
                    | KeyY
                    | KeyZ
            )
        )
    {
        return None;
    }
    if let Some(text) = event
        .text
        .as_deref()
        .filter(|t| !t.is_empty() && !t.contains(char::is_control))
    {
        return Some(text.into());
    }
    // Ctrl+A through Ctrl+Z generate ASCII 1..26. Slint tracks Ctrl itself.
    match event.text_with_all_modifiers()?.as_bytes() {
        [code @ 1..=26] => Some(char::from(b'a' + code - 1).to_string().into()),
        _ => None,
    }
}

pub(super) fn bind(ui: &super::AppWindow, distance: f32) {
    let mut held = HashMap::new();
    // The Windows event loop can run startup timers before the first resize.
    // Wait for the initial paint before restoring the replacement window's scroll.
    let mut restore = (distance > 0.).then(|| ui.as_weak());
    ui.window().on_winit_window_event(move |window, input| {
        if matches!(input, WindowEvent::RedrawRequested)
            && let Some(weak) = restore.take()
        {
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_history_distance(distance);
                    ui.set_jump(!ui.get_jump());
                }
            });
        }
        if matches!(input, WindowEvent::Focused(false)) {
            held.clear();
        }
        let WindowEvent::KeyboardInput {
            event,
            is_synthetic: false,
            ..
        } = input
        else {
            return EventResult::Propagate;
        };
        let key = event.physical_key;
        let corrected = if event.state.is_pressed() {
            let Some(text) = letter(event) else {
                return EventResult::Propagate;
            };
            held.insert(key, text.clone());
            if event.repeat {
                SlintEvent::KeyPressRepeated { text }
            } else {
                SlintEvent::KeyPressed { text }
            }
        } else if let Some(text) = held.remove(&key) {
            SlintEvent::KeyReleased { text }
        } else {
            return EventResult::Propagate;
        };
        window.dispatch_event(corrected);
        EventResult::PreventDefault
    });
}

pub(super) fn mic_failure(u: &super::AppWindow, error: &anyhow::Error) {
    // WASAPI may surface a permission failure as a generic backend error.
    let busy = error
        .downcast_ref::<cpal::Error>()
        .is_some_and(|e| e.kind() == cpal::ErrorKind::DeviceBusy);
    super::panel(
        u,
        "Microphone access",
        if busy {
            "Another app is using the microphone. Close it or choose another input in Sound settings."
        } else {
            "Windows couldn’t start recording. Allow microphone access for desktop apps and check the input in Sound settings."
        },
        "",
        if busy {
            &["Sound settings", "Close"]
        } else {
            &["Microphone privacy", "Sound settings", "Close"]
        },
    );
}

pub(super) fn open_mic_settings(action: &str) -> anyhow::Result<()> {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        w,
    };
    let page = match action {
        "Microphone privacy" => w!("ms-settings:privacy-microphone"),
        "Sound settings" => w!("ms-settings:sound"),
        _ => return Ok(()),
    };
    // SAFETY: Only static, NUL-terminated Windows Settings URIs are passed.
    let result =
        unsafe { ShellExecuteW(null_mut(), w!("open"), page, null(), null(), SW_SHOWNORMAL) };
    anyhow::ensure!(result as isize > 32, "Open Windows Settings manually.");
    Ok(())
}
