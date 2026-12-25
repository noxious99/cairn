//! The window you were in when the hotkey was pressed: its title, and the text
//! highlighted there.
//!
//! Highlighted text is read through UI Automation, the interface screen readers
//! use, which leaves the other program and the clipboard alone. PDF and ebook
//! readers mostly don't offer it, so for those (and only those) Ctrl+C is pressed
//! and the clipboard put back. That must never happen in a terminal, where Ctrl+C
//! stops the running program; hence a list of programs where it may, rather than
//! one where it may not.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationTextPattern, UIA_TextPatternId,
};
use windows_sys::Win32::Foundation::{CloseHandle, GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_SHIFT,
    VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

/// Longest highlight worth keeping; the core cuts it to the same length.
const MAX_CHARS: usize = 10_000;

/// How long the bar may wait for the highlight before opening without it.
const ASK_FOR: Duration = Duration::from_millis(250);
/// Programs that have to be sent Ctrl+C get longer.
const COPY_FOR: Duration = Duration::from_millis(700);

/// Programs that may be sent Ctrl+C. None of them runs commands.
const MAY_COPY: [&str; 11] = [
    "acrobat.exe",
    "acrord32.exe",
    "foxitpdfreader.exe",
    "foxitpdfeditor.exe",
    "foxitreader.exe",
    "kindle.exe",
    "calibre.exe",
    "ebook-viewer.exe",
    "pdfxedit.exe",
    "pdfxcview.exe",
    "sumatrapdf.exe",
];

/// A window of another program.
#[derive(Debug, Clone)]
pub struct Front {
    /// The window's handle, as a number so it can be kept between threads.
    window: isize,
    pub title: String,
    program: String,
}

/// The window in front. `None` if there is none, or it's one of ours.
pub fn window() -> Option<Front> {
    // SAFETY: plain Win32 calls; the buffer outlives the call and its length is passed.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        if process == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        Some(Front {
            window: window as isize,
            title: String::from_utf16_lossy(&buf[..n]),
            program: program_name(process).unwrap_or_default(),
        })
    }
}

/// A process's file name, in lower case.
fn program_name(process: u32) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: the handle is checked, used once and closed; `len` is the buffer's length.
    let ok = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        ok
    };
    let path = (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))?;
    Some(file_name(&path))
}

fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_lowercase()
}

fn may_copy(program: &str) -> bool {
    MAY_COPY.contains(&program)
}

impl Front {
    /// The highlighted text, if the program tells within a moment.
    pub fn highlighted(&self) -> Option<String> {
        let copying = may_copy(&self.program);
        let limit = if copying { COPY_FOR } else { ASK_FOR };
        let deadline = Instant::now() + limit;
        let (answer, wait) = mpsc::channel();
        let front = self.clone();
        // On its own thread: a program that hangs would otherwise hang us too.
        thread::spawn(move || {
            let text = ask().or_else(|| copying.then(|| front.copy(deadline)).flatten());
            let _ = answer.send(text);
        });
        wait.recv_timeout(limit)
            .ok()
            .flatten()
            .and_then(|t| tidy(&t))
    }

    /// Give the keyboard back to this window.
    pub fn focus(&self) {
        let window = self.window as HWND;
        // SAFETY: checked to still be a window; if it goes away meanwhile, the call fails.
        unsafe {
            if IsWindow(window) != 0 {
                SetForegroundWindow(window);
            }
        }
    }

    /// Press Ctrl+C there, read what was copied, and put the clipboard back.
    fn copy(&self, deadline: Instant) -> Option<String> {
        let in_front = || unsafe { GetForegroundWindow() } as isize == self.window;
        let saved = Clipboard::open()?.save();
        // Late, or another window by now: the keys would go to the wrong place.
        if Instant::now() + Duration::from_millis(150) > deadline || !in_front() {
            return None;
        }
        // SAFETY: a plain query.
        let before = unsafe { GetClipboardSequenceNumber() };
        press_copy();
        while unsafe { GetClipboardSequenceNumber() } == before {
            if Instant::now() > deadline {
                return None; // nothing was highlighted
            }
            thread::sleep(Duration::from_millis(10));
        }
        // The program may still be writing the other formats.
        thread::sleep(Duration::from_millis(20));
        let clipboard = Clipboard::open()?;
        let text = clipboard.text();
        clipboard.restore(saved);
        text
    }
}

/// Ask the control that has the keyboard, or one around it, for its selection.
fn ask() -> Option<String> {
    // SAFETY: COM is started and stopped on this thread, and every interface is
    // dropped (in `selection`) before it stops.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let text = selection();
        CoUninitialize();
        text
    }
}

unsafe fn selection() -> Option<String> {
    // SAFETY: COM is running (see `ask`); the interfaces are counted by the crate.
    unsafe {
        let automation: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let parents = automation.ControlViewWalker().ok()?;
        let mut element = automation.GetFocusedElement().ok()?;
        // In a web page the keyboard can be on a link, inside the document that
        // knows the selection.
        for _ in 0..8 {
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
                && let Ok(ranges) = pattern.GetSelection()
            {
                let mut parts = Vec::new();
                for i in 0..ranges.Length().unwrap_or(0) {
                    if let Ok(text) = ranges
                        .GetElement(i)
                        .and_then(|r| r.GetText(MAX_CHARS as i32))
                    {
                        parts.push(text.to_string());
                    }
                }
                let text = parts.join("\n");
                if !text.trim().is_empty() {
                    return Some(text);
                }
            }
            element = parents.GetParentElement(&element).ok()?;
        }
        None
    }
}

/// Trim it, and drop the odd characters some programs put in their text.
fn tidy(text: &str) -> Option<String> {
    let text: String = text
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| !matches!(c, '\u{fffc}' | '\0'))
        .take(MAX_CHARS)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Ctrl+C, whatever keys of the hotkey are still held down.
fn press_copy() {
    const C: u16 = b'C' as u16;
    let key = |vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let keys = [
        key(VK_SPACE, KEYEVENTF_KEYUP),
        key(VK_SHIFT, KEYEVENTF_KEYUP),
        key(VK_CONTROL, 0),
        key(C, 0),
        key(C, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // SAFETY: the array and its length and element size are passed together.
    unsafe {
        SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32);
    }
}

/// The clipboard, open. Dropping it closes it, so it can't be left locked.
struct Clipboard;

impl Clipboard {
    fn open() -> Option<Clipboard> {
        // Another program may have it open for a moment.
        for _ in 0..10 {
            // SAFETY: closed again in `drop`.
            if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
                return Some(Clipboard);
            }
            thread::sleep(Duration::from_millis(5));
        }
        None
    }

    /// The bytes of one format.
    fn read(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the clipboard is open, so the memory stays valid until it's
        // closed; exactly `GlobalSize` bytes are read while it's locked.
        unsafe {
            let handle = GetClipboardData(format);
            if handle.is_null() {
                return None;
            }
            let size = GlobalSize(handle);
            let data = GlobalLock(handle) as *const u8;
            if data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(data, size).to_vec();
            GlobalUnlock(handle);
            Some(bytes)
        }
    }

    fn text(&self) -> Option<String> {
        const CF_UNICODETEXT: u32 = 13;
        let bytes = self.read(CF_UNICODETEXT)?;
        let units: Vec<u16> = bytes
            .as_chunks()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|u| *u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    /// Everything on it, except formats that aren't plain memory (Windows makes
    /// the bitmap and metafile ones again from those that are).
    fn save(&self) -> Vec<(u32, Vec<u8>)> {
        let mut out = Vec::new();
        let mut format = 0;
        loop {
            // SAFETY: the clipboard is open.
            format = unsafe { EnumClipboardFormats(format) };
            if format == 0 {
                return out;
            }
            // CF_BITMAP, CF_METAFILEPICT, CF_PALETTE, CF_ENHMETAFILE, and the
            // owner-drawn, private and GDI-object ranges.
            let handles = matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x8E | 0x200..=0x3FF);
            if !handles && let Some(bytes) = self.read(format) {
                out.push((format, bytes));
            }
        }
    }

    fn restore(&self, saved: Vec<(u32, Vec<u8>)>) {
        // SAFETY: the clipboard is open; memory that Windows doesn't take is freed.
        unsafe {
            EmptyClipboard();
            for (format, bytes) in &saved {
                put(*format, bytes);
            }
            // Don't list it a second time in the clipboard history (Win+V).
            let name: Vec<u16> = "CanIncludeInClipboardHistory\0".encode_utf16().collect();
            put(RegisterClipboardFormatW(name.as_ptr()), &0u32.to_le_bytes());
        }
    }
}

/// Put bytes on the open, emptied clipboard.
unsafe fn put(format: u32, bytes: &[u8]) {
    // SAFETY: the block is as long as what's copied into it, and belongs to
    // Windows once SetClipboardData succeeds.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1));
        if handle.is_null() {
            return;
        }
        let to = GlobalLock(handle) as *mut u8;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            GlobalUnlock(handle);
            if !SetClipboardData(format, handle).is_null() {
                return;
            }
        }
        GlobalFree(handle);
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: opened in `open`.
        unsafe {
            CloseClipboard();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_c_only_goes_to_readers() {
        assert!(may_copy(&file_name(
            r"C:\Program Files\SumatraPDF\SumatraPDF.exe"
        )));
        for program in [
            "windowsterminal.exe",
            "cmd.exe",
            "powershell.exe",
            "code.exe",
            "chrome.exe",
            "putty.exe",
            "",
        ] {
            assert!(!may_copy(program), "{program}");
        }
    }

    #[test]
    fn tidies_text() {
        assert_eq!(tidy(" a\r\nb\u{fffc}\r").as_deref(), Some("a\nb"));
        assert_eq!(tidy(" \r\n "), None);
    }
}
