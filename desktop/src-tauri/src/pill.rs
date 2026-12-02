//! The push-to-talk pill: a small box at the bottom of the screen while the shortcut is held,
//! with the voice's waveform, then "Transcribing" until the words are typed. It floats over
//! every app and never takes the focus, so the words still go where the cursor is.
use std::{
    sync::atomic::{AtomicU64, Ordering::SeqCst},
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

const LABEL: &str = "pill";
/// The window: the 200 × 40 pill with room around it for its shadow.
const WIDTH: f64 = 224.0;
const HEIGHT: f64 = 64.0;
/// Above the taskbar.
const GAP: f64 = 16.0;
/// How long "Didn't catch that" stays.
pub const MESSAGE: Duration = Duration::from_millis(1600);

/// Counts the times the pill was shown, so a late hide never hides the next take's pill.
static SHOWN: AtomicU64 = AtomicU64::new(0);

/// Made at start, so it is ready the moment the shortcut is pressed. On Windows it is shown
/// once, off the screen, and only moved on and off it after: a window hidden and shown again is
/// not drawn again by its web view.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title("3Yiddish push-to-talk")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    // Clicks go through it to whatever is underneath. On Linux this waits for the first
    // show: a GTK window not shown yet has no surface, and tao panics (aborting the app).
    #[cfg(not(target_os = "linux"))]
    let _ = window.set_ignore_cursor_events(true);
    win::prepare(&window);
    Ok(())
}

/// Show it at the bottom of the screen the mouse is on.
pub fn show(app: &AppHandle) {
    SHOWN.fetch_add(1, SeqCst);
    let Some(window) = app.get_webview_window(LABEL) else { return };
    // Wayland: the layer is always there, see-through until its page shows the pill (or there
    // is no pill at all).
    #[cfg(target_os = "linux")]
    if win::layered().is_some() {
        return;
    }
    let Ok(at) = app.cursor_position() else { return };
    let Some(screen) = app
        .monitor_from_point(at.x, at.y)
        .ok()
        .flatten()
        .or_else(|| app.primary_monitor().ok().flatten())
    else {
        return;
    };
    let area = screen.work_area();
    let scale = screen.scale_factor();
    let (w, h) = ((WIDTH * scale).round() as i32, (HEIGHT * scale).round() as i32);
    let x = area.position.x + (area.size.width as i32 - w) / 2;
    let y = area.position.y + area.size.height as i32 - h - (GAP * scale).round() as i32;
    // On the app's main thread: there the pixels are the screen's own, wherever it is scaled.
    let _ = app.run_on_main_thread(move || win::place(&window, x, y, w, h));
}

/// Hide it now, or after `after` unless another take has shown it since.
pub fn hide(app: &AppHandle, after: Duration) {
    if after.is_zero() {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = app.run_on_main_thread(move || win::away(&window));
        }
        return;
    }
    let shown = SHOWN.load(SeqCst);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        if SHOWN.load(SeqCst) == shown {
            hide(&app, Duration::ZERO);
        }
    });
}

#[cfg(windows)]
mod win {
    use tauri::WebviewWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongW, HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SetWindowLongW, SetWindowPos, ShowWindow, WS_EX_APPWINDOW,
        WS_EX_TOOLWINDOW,
    };

    /// Where it waits, out of sight.
    const AWAY: i32 = -32000;

    fn hwnd(window: &WebviewWindow) -> Option<windows_sys::Win32::Foundation::HWND> {
        window.hwnd().ok().map(|h| h.0 as _)
    }

    /// Kept out of Alt + Tab, and shown once, off the screen, without taking the focus.
    pub fn prepare(window: &WebviewWindow) {
        let Some(hwnd) = hwnd(window) else { return };
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            SetWindowLongW(hwnd, GWL_EXSTYLE, ((style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as i32);
            SetWindowPos(hwnd, HWND_TOPMOST, AWAY, AWAY, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }

    /// On the screen at this place and size (physical pixels), above everything, focus untouched.
    pub fn place(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
        let Some(hwnd) = hwnd(window) else { return };
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    pub fn away(window: &WebviewWindow) {
        let Some(hwnd) = hwnd(window) else { return };
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, AWAY, AWAY, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

#[cfg(target_os = "macos")]
mod win {
    use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

    pub fn prepare(_: &WebviewWindow) {}

    pub fn place(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(PhysicalSize::new(w as u32, h as u32));
        let _ = window.show();
    }

    pub fn away(window: &WebviewWindow) {
        let _ = window.hide();
    }
}

/// X11 places windows where the app asks. Wayland does not: there the pill is a layer
/// (gtk-layer-shell, the way panels and on-screen displays float), anchored to the bottom of
/// the screen, above every window and never focused. gtk-layer-shell is loaded when the app
/// starts, not linked, so the app also opens where it is missing (GNOME has no layers): there
/// push-to-talk goes on without the pill, rather than with a window the desktop tiles.
#[cfg(target_os = "linux")]
mod win {
    use gtk::{glib::translate::ToGlibPtr, prelude::*};
    use std::{ffi::c_int, sync::OnceLock};
    use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

    /// On Wayland: whether the pill is a layer. None on X11.
    static LAYER: OnceLock<Option<bool>> = OnceLock::new();

    pub fn layered() -> Option<bool> {
        LAYER.get().copied().flatten()
    }

    pub fn prepare(window: &WebviewWindow) {
        let wayland = window.gtk_window().is_ok_and(|w| WidgetExt::display(&w).backend().is_wayland());
        let _ = LAYER.set(wayland.then(|| unsafe { layer(window) }.is_some()));
    }

    /// The pill's page moves out of the app's window (which stays hidden: as a layer, a window
    /// made by the app's toolkit is never drawn) into a plain GTK window made a layer. The layer
    /// stays on the screen, like the Windows pill (a web view hidden and shown again is not
    /// drawn again): while nothing is said the page is empty and clear, and clicks and keys go
    /// through it.
    unsafe fn layer(window: &WebviewWindow) -> Option<()> {
        type Win = *mut gtk::ffi::GtkWindow;
        // The layer-shell protocol's values.
        const OVERLAY: c_int = 3;
        const BOTTOM: c_int = 3;
        const NO_KEYBOARD: c_int = 0;
        unsafe {
            let lib = libloading::Library::new("libgtk-layer-shell.so.0").ok()?;
            let supported = lib.get::<unsafe extern "C" fn() -> c_int>(b"gtk_layer_is_supported\0").ok()?;
            if supported() == 0 {
                return None;
            }
            let init = lib.get::<unsafe extern "C" fn(Win)>(b"gtk_layer_init_for_window\0").ok()?;
            let namespace = lib
                .get::<unsafe extern "C" fn(Win, *const std::ffi::c_char)>(b"gtk_layer_set_namespace\0")
                .ok()?;
            let level = lib.get::<unsafe extern "C" fn(Win, c_int)>(b"gtk_layer_set_layer\0").ok()?;
            let anchor = lib.get::<unsafe extern "C" fn(Win, c_int, c_int)>(b"gtk_layer_set_anchor\0").ok()?;
            let margin = lib.get::<unsafe extern "C" fn(Win, c_int, c_int)>(b"gtk_layer_set_margin\0").ok()?;
            let keyboard =
                lib.get::<unsafe extern "C" fn(Win, c_int)>(b"gtk_layer_set_keyboard_mode\0").ok()?;

            let page = window.gtk_window().ok()?.child()?;
            let pill = gtk::Window::new(gtk::WindowType::Toplevel);
            pill.set_title("3Yiddish push-to-talk");
            if let Some(visual) = GtkWindowExt::screen(&pill).and_then(|s| s.rgba_visual()) {
                pill.set_visual(Some(&visual));
            }
            pill.set_app_paintable(true);
            pill.connect_draw(|_, cr| {
                cr.set_operator(gtk::cairo::Operator::Clear);
                let _ = cr.paint();
                gtk::glib::Propagation::Proceed
            });
            pill.set_size_request(super::WIDTH as i32, super::HEIGHT as i32);
            let w: Win = pill.to_glib_none().0;
            init(w);
            namespace(w, c"3yiddish-pill".as_ptr());
            level(w, OVERLAY);
            anchor(w, BOTTOM, 1);
            margin(w, BOTTOM, super::GAP as c_int);
            keyboard(w, NO_KEYBOARD);
            if let Some(parent) = page.parent().and_downcast::<gtk::Container>() {
                parent.remove(&page);
            }
            pill.add(&page);
            pill.show_all();
            // Clicks go through it to whatever is underneath.
            pill.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
            // Both stay for as long as the app.
            std::mem::forget(pill);
            std::mem::forget(lib);
        }
        Some(())
    }

    pub fn place(window: &WebviewWindow, x: i32, y: i32, w: i32, h: i32) {
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(PhysicalSize::new(w as u32, h as u32));
        let _ = window.show();
        let _ = window.set_ignore_cursor_events(true);
    }

    pub fn away(window: &WebviewWindow) {
        if layered().is_none() {
            let _ = window.hide();
        }
    }
}
