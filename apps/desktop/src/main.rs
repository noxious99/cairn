//! Cairn desktop: the web UI in a window, a tray icon, Ctrl+Shift+Space to
//! capture a note from anywhere (pre-filled with the clipboard and the title of
//! the window you were in), and a corner card for things put on the Shelf from
//! your other devices.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

/// Clipboard text longer than this isn't pre-filled (probably not meant as a note).
const MAX_PREFILL: usize = 20_000;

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

/// Open the quick-capture window, filled with the clipboard and the title of
/// whatever window was in front.
fn open_quick(app: &AppHandle) {
    let from = foreground_title().unwrap_or_default();
    let mut text = app.clipboard().read_text().unwrap_or_default();
    if text.len() > MAX_PREFILL {
        text.clear();
    }
    let Some(w) = app.get_webview_window("quick") else {
        return;
    };
    let from = if from == "Quick note" || from == "Cairn" {
        String::new()
    } else {
        from
    };
    let hash = format!("#/quick?text={}&from={}", encode(&text), encode(&from));
    let script = format!(
        "location.hash = {};",
        serde_json::to_string(&hash).unwrap_or_default()
    );
    let _ = w.eval(&script);
    let _ = w.center();
    let _ = w.show();
    let _ = w.set_focus();
}

/// Called by the quick window after saving or on Esc.
#[tauri::command]
fn hide_quick(app: AppHandle) {
    if let Some(w) = app.get_webview_window("quick") {
        let _ = w.hide();
    }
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

/// Title of the window in front (e.g. "Rust lifetimes - Google Chrome").
#[cfg(windows)]
fn foreground_title() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    // SAFETY: plain Win32 calls; the buffer outlives the call and its length is passed.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}

#[cfg(not(windows))]
fn foreground_title() -> Option<String> {
    None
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
                        open_quick(app);
                    }
                })
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            hide_quick, show_card, hide_card, open_link, copy_text
        ])
        .setup(|app| {
            if let Err(e) = app.global_shortcut().register(quick_shortcut()) {
                eprintln!("couldn't register Ctrl+Shift+Space (another app may own it): {e}");
            }

            let open = MenuItem::with_id(app, "open", "Open Cairn", true, None::<&str>)?;
            let quick = MenuItem::with_id(
                app,
                "quick",
                "Quick note  (Ctrl+Shift+Space)",
                true,
                None::<&str>,
            )?;
            let shelf = MenuItem::with_id(app, "shelf", "Shelf", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Cairn", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quick, &shelf, &quit])?;
            let mut tray = TrayIconBuilder::with_id("cairn")
                .tooltip("Cairn")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "quick" => open_quick(app),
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
            WindowEvent::Focused(false) if window.label() == "quick" => {
                let _ = window.hide();
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Cairn");
}
