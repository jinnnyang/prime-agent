// @fork-change: native-windows-runtime | MODIFY | symbols=clipboard | why=Carry the native Windows runtime changes on the rebased base | ref=base:ed568f8de
//! The clipboard plain-text write as a hand-declared user32/kernel32 extern
//! wall (repo policy: pinned constants and externs, no windows-sys
//! dependency). `pa-tui` forbids `unsafe`, so the wall lives here and the
//! TUI calls [`set_clipboard_text`] directly.

use std::ffi::c_void;

/// `winuser.h` `CF_UNICODETEXT`.
const CF_UNICODETEXT: u32 = 13;
/// `winbase.h` `GMEM_MOVEABLE`.
const GMEM_MOVEABLE: u32 = 0x0002;

extern "system" {
    fn OpenClipboard(owner: *mut c_void) -> i32;
    fn EmptyClipboard() -> i32;
    fn CloseClipboard() -> i32;
    fn SetClipboardData(format: u32, memory: *mut c_void) -> *mut c_void;
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(memory: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(memory: *mut c_void) -> i32;
    fn GlobalFree(memory: *mut c_void) -> *mut c_void;
}

/// Put `text` on the Windows clipboard as `CF_UNICODETEXT`, BOM-free by
/// construction (the clipboard stores exactly the UTF-16 code units given).
/// Returns false when the clipboard is held by another process or the
/// allocation/write fails; a successful `SetClipboardData` hands the
/// allocation to the system, so it is not freed here.
#[must_use]
pub fn set_clipboard_text(text: &str) -> bool {
    // SAFETY: every call below uses the clipboard/allocation handles and
    // buffers for their documented lifetime; the wide buffer outlives the
    // copy, and a failed `SetClipboardData` keeps ownership of `memory`.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        let written = write_clipboard_text(text);
        CloseClipboard();
        written
    }
}

unsafe fn write_clipboard_text(text: &str) -> bool {
    if EmptyClipboard() == 0 {
        return false;
    }
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let Some(bytes) = wide.len().checked_mul(std::mem::size_of::<u16>()) else {
        return false;
    };
    let memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
    if memory.is_null() {
        return false;
    }
    let destination = GlobalLock(memory);
    if destination.is_null() {
        GlobalFree(memory);
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<c_void>(), destination, bytes);
    GlobalUnlock(memory);
    if SetClipboardData(CF_UNICODETEXT, memory).is_null() {
        GlobalFree(memory);
        return false;
    }
    true
}
