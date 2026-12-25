//! Cairn desktop: the web UI in a window, a tray icon, Ctrl+Shift+Space for a
//! one-line bar over whatever you're reading (with what's highlighted there and the
//! window's title), a bigger window for whole notes, and a corner card for things
//! put on the Shelf from your other devices.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod front;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

#[cfg(windows)]
use front::Front;

/// Reading the window in front is only done on Windows so far.
#[cfg(not(windows))]
mod front {
    #[derive(Debug, Clone)]
    pub struct Front {
        pub title: String,
    }
    impl Front {
        pub fn highlighted(&self) -> Option<String> {
            None
        }
        pub fn focus(&self) {}
    }
    pub fn window() -> Option<Front> {
        None
    }
}
#[cfg(not(windows))]
use front::Front;

/// The window the bar was opened over, to give the keyboard back to.
#[derive(Default)]
struct Before(Mutex<Option<Front>>);

/// The bar's width, and how far down the screen it sits.
const STRIP_WIDTH: f64 = 640.0;
const STRIP_DOWN: f64 = 0.22;

/// The corner card's width and its gap from the screen edges, in logical pixels.
const CARD_WIDTH: f64 = 380.0;
const CARD_MARGIN: f64 = 16.0;

fn quick_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space)
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Open the main window on a page, e.g. `#/shelf`.
fn show_page(app: &AppHandle, hash: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let script = format!(
            "location.hash = {};",
            serde_json::to_string(hash).unwrap_or_default()
        );
        let _ = w.eval(&script);
    }
    show_main(app);
}

/// Open one of the small windows on its page. The number makes every address
/// different, so the page notices being opened again.
fn go_to(w: &WebviewWindow, page: &str, params: &[(&str, &str)]) {
    static OPENED: AtomicU32 = AtomicU32::new(1);
    let mut hash = format!("#/{page}?n={}", OPENED.fetch_add(1, Ordering::Relaxed));
    for (name, value) in params.iter().filter(|(_, v)| !v.is_empty()) {
        hash.push_str(&format!("&{name}={}", encode(value)));
    }
    let script = format!(
        "location.hash = {};",
        serde_json::to_string(&hash).unwrap_or_default()
    );
    let _ = w.eval(&script);
}

/// Open the bar over the window in front.
fn open_strip(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("strip")
        && w.is_visible().unwrap_or(false)
    {
        let _ = w.set_focus();
        return;
    }
    // Which window it is must be asked now; what's highlighted there may take a
    // moment, so that's done off the main thread.
    let front = front::window();
    let app = app.clone();
    thread::spawn(move || {
        let quote = front.as_ref().and_then(Front::highlighted);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || show_strip(&handle, front, quote));
    });
}

fn show_strip(app: &AppHandle, front: Option<Front>, quote: Option<String>) {
    let Some(w) = app.get_webview_window("strip") else {
        return;
    };
    let title = front.as_ref().map(|f| f.title.clone()).unwrap_or_default();
    *app.state::<Before>().0.lock().unwrap() = front;
    go_to(
        &w,
        "strip",
        &[("from", &title), ("quote", &quote.unwrap_or_default())],
    );
    // On the screen the mouse is on.
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| w.primary_monitor().ok().flatten());
    if let Some(m) = monitor {
        let area = m.work_area();
        let width = (STRIP_WIDTH * m.scale_factor()).round() as i32;
        let _ = w.set_position(PhysicalPosition::new(
            area.position.x + (area.size.width as i32 - width) / 2,
            area.position.y + (f64::from(area.size.height) * STRIP_DOWN) as i32,
        ));
    }
    let _ = w.show();
    let _ = w.set_focus();
}

/// Hide a small window and carry on where you were.
fn put_away(app: &AppHandle, label: &str) {
    let Some(w) = app.get_webview_window(label) else {
        return;
    };
    let before = app.state::<Before>().0.lock().unwrap().take();
    if let Some(front) = before
        && w.is_focused().unwrap_or(false)
    {
        front.focus();
    }
    let _ = w.hide();
}

/// Called by the bar after saving or on Esc.
#[tauri::command]
fn hide_strip(app: AppHandle) {
    put_away(&app, "strip");
}

/// Called by the bar when what's in it changes height.
#[tauri::command]
fn size_strip(app: AppHandle, height: f64) -> Result<(), String> {
    let w = app.get_webview_window("strip").ok_or("no bar window")?;
    w.set_size(LogicalSize::new(STRIP_WIDTH, height.clamp(40.0, 480.0)))
        .map_err(|e| e.to_string())
}

/// Tab in the bar: carry on in the full capture window.
#[tauri::command]
fn expand_strip(app: AppHandle, text: String, from: String, subject: String) {
    show_quick(
        &app,
        &[("text", &text), ("from", &from), ("subject", &subject)],
    );
    if let Some(w) = app.get_webview_window("strip") {
        let _ = w.hide();
    }
}

/// Open the full capture window. What was left in it last time is still there.
fn show_quick(app: &AppHandle, params: &[(&str, &str)]) {
    if let Some(w) = app.get_webview_window("quick") {
        go_to(&w, "quick", params);
        let _ = w.center();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Called by the full capture window after saving or on Esc.
#[tauri::command]
fn hide_quick(app: AppHandle) {
    put_away(&app, "quick");
}

/// Show the Shelf card in the bottom-right corner, `height` logical pixels tall,
/// without taking focus from whatever you're typing in. Called by the card page
/// whenever its cards change.
#[tauri::command]
fn show_card(app: AppHandle, height: f64) -> Result<(), String> {
    let w = app.get_webview_window("card").ok_or("no card window")?;
    let monitor = w
        .primary_monitor()
        .map_err(|e| e.to_string())?
        .ok_or("no monitor")?;
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let width = (CARD_WIDTH * scale).round() as u32;
    let height = (height.clamp(80.0, 640.0) * scale).round() as u32;
    let margin = (CARD_MARGIN * scale).round() as i32;
    w.set_size(PhysicalSize::new(width, height))
        .map_err(|e| e.to_string())?;
    w.set_position(PhysicalPosition::new(
        area.position.x + area.size.width as i32 - width as i32 - margin,
        area.position.y + area.size.height as i32 - height as i32 - margin,
    ))
    .map_err(|e| e.to_string())?;
    show_without_focus(&w);
    Ok(())
}

#[tauri::command]
fn hide_card(app: AppHandle) {
    if let Some(w) = app.get_webview_window("card") {
        hide_shown_without_focus(&w);
    }
}

/// Open a web link in the default browser. Only http(s), so a Shelf item can't
/// start a program or open a local file.
#[tauri::command]
fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err("only web links can be opened".into());
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(|e| e.to_string())
}

/// Tauri's `show()` activates the window, which would steal the keyboard from
/// whatever you're typing in. Show it on top without activating it.
#[cfg(windows)]
fn show_without_focus(w: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
        ShowWindow,
    };
    let Ok(hwnd) = w.hwnd() else { return };
    // SAFETY: the handle belongs to a live window of ours; plain Win32 calls.
    unsafe {
        ShowWindow(hwnd.0 as _, SW_SHOWNOACTIVATE);
        SetWindowPos(
            hwnd.0 as _,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

/// Hide a window shown with [`show_without_focus`] (Tauri doesn't know it's showing).
#[cfg(windows)]
fn hide_shown_without_focus(w: &WebviewWindow) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
    let Ok(hwnd) = w.hwnd() else { return };
    // SAFETY: as above.
    unsafe {
        ShowWindow(hwnd.0 as _, SW_HIDE);
    }
}

#[cfg(not(windows))]
fn show_without_focus(w: &WebviewWindow) {
    let _ = w.show();
}

#[cfg(not(windows))]
fn hide_shown_without_focus(w: &WebviewWindow) {
    let _ = w.hide();
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn main() {
    tauri::Builder::default()
        // A second launch just brings the running app forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app)
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if shortcut == &quick_shortcut() && event.state() == ShortcutState::Pressed {
                        open_strip(app);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            hide_strip,
            size_strip,
            expand_strip,
            hide_quick,
            show_card,
            hide_card,
            open_link,
            copy_text
        ])
        .manage(Before::default())
        .setup(|app| {
            if let Err(e) = app.global_shortcut().register(quick_shortcut()) {
                eprintln!("couldn't register Ctrl+Shift+Space (another app may own it): {e}");
            }

            let open = MenuItem::with_id(app, "open", "Open Cairn", true, None::<&str>)?;
            let point = MenuItem::with_id(
                app,
                "point",
                "Study point  (Ctrl+Shift+Space)",
                true,
                None::<&str>,
            )?;
            let quick = MenuItem::with_id(app, "quick", "New note", true, None::<&str>)?;
            let shelf = MenuItem::with_id(app, "shelf", "Shelf", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Cairn", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &point, &quick, &shelf, &quit])?;
            let mut tray = TrayIconBuilder::with_id("cairn")
                .tooltip("Cairn")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "point" => open_strip(app),
                    "quick" => show_quick(app, &[]),
                    "shelf" => show_page(app, "#/shelf"),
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
                        show_main(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Closing hides to the tray, so the hotkey keeps working. Quit from the tray.
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            // Clicking elsewhere puts these away; what's typed in them is kept.
            WindowEvent::Focused(false) if matches!(window.label(), "strip" | "quick") => {
                let _ = window.hide();
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Cairn");
}
