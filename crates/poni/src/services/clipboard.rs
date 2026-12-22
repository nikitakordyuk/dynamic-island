//! Clipboard read and write. Plain text ([`read_text`], [`set_text`]) is for
//! pasting into the island's text fields, the Script page's Paste and the
//! Apple Music token: user actions on the UI thread that need the result right
//! away. [`read_copy`], [`put_text`] and [`put_picture`] are the Clipboard
//! add-on's, on its own thread (`services::clip_watch`).
//!
//! The clipboard is a shared, global lock: another process (a clipboard
//! manager, Windows clipboard history, RDP) may hold it for a few
//! milliseconds right after a copy, so opening it is retried briefly instead
//! of failing the first time. Every open is paired with a close through
//! [`OpenGuard`].

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::core::{w, PCWSTR};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

/// Largest clipboard text we read or write: 1 MiB of UTF-16 (512 Ki units).
const MAX_TEXT_UNITS: usize = 1024 * 1024 / 2;

/// Pauses between `OpenClipboard` attempts (at most ~50 ms in total).
const OPEN_RETRY_MS: [u64; 4] = [4, 8, 16, 24];

/// Current clipboard text (for paste into text fields).
pub fn read_text(hwnd: HWND) -> Option<String> {
    let _open = OpenGuard::open(hwnd)?;
    unsafe { read_unicode_text() }
}

/// Put `text` on the clipboard as `CF_UNICODETEXT` (`hwnd` becomes the owner).
pub fn set_text(hwnd: HWND, text: &str) {
    let mut units: Vec<u16> = text.encode_utf16().take(MAX_TEXT_UNITS).collect();
    trim_split_surrogate(&mut units);
    units.push(0);

    // A failed open is logged by the guard.
    let Some(_open) = OpenGuard::open(hwnd) else { return };
    unsafe {
        if let Err(e) = EmptyClipboard() {
            crate::pwarn!("clipboard: EmptyClipboard failed ({e})");
            return;
        }
        let bytes = units.len() * std::mem::size_of::<u16>();
        let mem = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
            Ok(m) => m,
            Err(e) => {
                crate::pwarn!("clipboard: GlobalAlloc({bytes}) failed ({e})");
                return;
            }
        };
        let dst = GlobalLock(mem) as *mut u16;
        if dst.is_null() {
            crate::pwarn!("clipboard: GlobalLock failed ({})", windows::core::Error::from_win32());
            let _ = GlobalFree(mem);
            return;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), dst, units.len());
        // Returns FALSE once the lock count reaches zero; that is success.
        let _ = GlobalUnlock(mem);
        if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), HANDLE(mem.0)) {
            // Ownership only moves to the system on success.
            crate::pwarn!("clipboard: SetClipboardData failed ({e})");
            // GlobalFree's wrapper reports success as an error (it returns NULL); ignore it.
            let _ = GlobalFree(mem);
        }
    }
}

/// What the clipboard holds for the history ([`read_copy`]).
pub enum Copied {
    Text(String),
    /// The program's own PNG.
    Png(Vec<u8>),
    /// A device-independent bitmap (`CF_DIB`): its header, then the pixels.
    Dib(Vec<u8>),
    /// Its program asks clipboard histories and monitors to leave it alone.
    Private,
    /// A text or picture past the limits, left out rather than kept in part.
    TooBig,
    /// Files, an emptied clipboard, or a format of a program's own.
    Other,
}

/// The largest picture taken off the clipboard: 40 megapixels at 4 bytes.
const MAX_PICTURE: usize = 160 * 1024 * 1024;

/// A format only its name identifies (the same number for every program).
fn format(name: PCWSTR) -> u32 {
    unsafe { RegisterClipboardFormatW(name) }
}

fn has(format: u32) -> bool {
    format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// What was just copied, or None when the clipboard stays busy. `owner` is
/// one of this app's windows: opened for no window, the clipboard isn't kept
/// from another program that does the same.
pub fn read_copy(owner: HWND) -> Option<Copied> {
    let _open = OpenGuard::open(owner)?;
    unsafe {
        // How password managers and the like mark a copy: two marks that say
        // so by being there, one with 0 for "no".
        if has(format(w!("ExcludeClipboardContentFromMonitorProcessing"))) || has(format(w!("Clipboard Viewer Ignore"))) {
            return Some(Copied::Private);
        }
        let can = format(w!("CanIncludeInClipboardHistory"));
        if has(can) {
            let yes = bytes_of(can, 64).and_then(Result::ok).is_some_and(|b| b.get(..4).is_some_and(|b| b != [0; 4]));
            if !yes {
                return Some(Copied::Private);
            }
        }
        if has(u32::from(CF_UNICODETEXT.0)) {
            return Some(match GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok().map(|h| (whole_text(h), h)) {
                Some((false, _)) => Copied::TooBig,
                Some((true, _)) => read_unicode_text().map_or(Copied::Other, Copied::Text),
                None => Copied::Other,
            });
        }
        let png = format(w!("PNG"));
        let (id, wrap): (u32, fn(Vec<u8>) -> Copied) = if has(png) {
            (png, Copied::Png)
        } else if has(u32::from(CF_DIB.0)) {
            (u32::from(CF_DIB.0), Copied::Dib)
        } else {
            return Some(Copied::Other);
        };
        Some(match bytes_of(id, MAX_PICTURE) {
            Some(Ok(b)) => wrap(b),
            Some(Err(())) => Copied::TooBig,
            None => Copied::Other,
        })
    }
}

/// Put `text` back on the clipboard. `owner` is one of this app's windows
/// (Windows refuses data from an open clipboard without one). True: it's there.
pub fn put_text(owner: HWND, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let Some(_open) = OpenGuard::open(owner) else { return false };
    unsafe { EmptyClipboard().is_ok() && put(u32::from(CF_UNICODETEXT.0), std::slice::from_raw_parts(units.as_ptr().cast(), units.len() * 2)) }
}

/// Everything on the clipboard that is plain memory, by format, and its way
/// back (the live test).
#[cfg(test)]
pub fn save_all(owner: HWND) -> Option<Vec<(u32, Vec<u8>)>> {
    use windows::Win32::System::DataExchange::{EnumClipboardFormats, GetClipboardFormatNameW};
    let _open = OpenGuard::open(owner)?;
    let (mut out, mut f) = (Vec::new(), 0);
    unsafe {
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 {
                return Some(out);
            }
            let mut name = [0u16; 64];
            let n = GetClipboardFormatNameW(f, &mut name).max(0) as usize;
            // Pictures' handles (2, 3, 9, 14) come back from the bitmap by
            // themselves; OLE's own two name the program that copied.
            if [2, 3, 9, 14].contains(&f) || ["DataObject", "Ole Private Data"].contains(&String::from_utf16_lossy(&name[..n]).as_str()) {
                continue;
            }
            if let Some(Ok(b)) = bytes_of(f, MAX_PICTURE) {
                out.push((f, b));
            }
        }
    }
}

#[cfg(test)]
pub fn put_all(owner: HWND, all: &[(u32, Vec<u8>)]) -> bool {
    let Some(_open) = OpenGuard::open(owner) else { return false };
    unsafe { EmptyClipboard().is_ok() && all.iter().all(|(f, b)| put(*f, b)) }
}

/// Copy `text` marked as a password manager marks it (the live test).
#[cfg(test)]
pub fn put_private(owner: HWND, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let Some(_open) = OpenGuard::open(owner) else { return false };
    unsafe {
        EmptyClipboard().is_ok()
            && put(u32::from(CF_UNICODETEXT.0), std::slice::from_raw_parts(units.as_ptr().cast(), units.len() * 2))
            && put(format(w!("ExcludeClipboardContentFromMonitorProcessing")), &[0; 4])
            && put(format(w!("CanIncludeInClipboardHistory")), &[0; 4])
    }
}

/// Put a picture back: its PNG (which keeps see-through parts) and a plain
/// bitmap for the programs that take nothing else.
pub fn put_picture(owner: HWND, png: &[u8], dib: &[u8]) -> bool {
    let Some(_open) = OpenGuard::open(owner) else { return false };
    unsafe {
        if EmptyClipboard().is_err() {
            return false;
        }
        let bitmap = put(u32::from(CF_DIB.0), dib);
        put(format(w!("PNG")), png) || bitmap
    }
}

/// Hand `bytes` to the open, emptied clipboard as `format`.
unsafe fn put(format: u32, bytes: &[u8]) -> bool {
    let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
    let dst = GlobalLock(mem) as *mut u8;
    if dst.is_null() {
        let _ = GlobalFree(mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    let _ = GlobalUnlock(mem);
    // Ownership only moves to the system on success.
    let ok = SetClipboardData(format, HANDLE(mem.0)).is_ok();
    if !ok {
        let _ = GlobalFree(mem);
    }
    ok
}

/// `format`'s bytes on the open clipboard: Err when there are more than `max`.
unsafe fn bytes_of(format: u32, max: usize) -> Option<Result<Vec<u8>, ()>> {
    let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
    let size = GlobalSize(mem);
    if size > max {
        return Some(Err(()));
    }
    let ptr = GlobalLock(mem) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(mem);
    Some(Ok(bytes))
}

/// The clipboard text at `handle` ends within what [`read_unicode_text`]
/// reads, so nothing of it would be cut off.
unsafe fn whole_text(handle: HANDLE) -> bool {
    GlobalSize(HGLOBAL(handle.0)) <= MAX_TEXT_UNITS * 2 || with_locked(handle, |b| b.chunks_exact(2).any(|u| u == [0, 0])).unwrap_or(false)
}

/// An open clipboard; closed on drop. One at a time in this process: Windows
/// would let the UI thread and the history's in together, as they open it
/// for the same window.
struct OpenGuard(#[allow(dead_code)] MutexGuard<'static, ()>);

static ONE: Mutex<()> = Mutex::new(());

impl OpenGuard {
    fn open(hwnd: HWND) -> Option<Self> {
        let one = ONE.lock().unwrap_or_else(|p| p.into_inner());
        let mut last = None;
        for (i, pause) in std::iter::once(0).chain(OPEN_RETRY_MS).enumerate() {
            if i > 0 {
                std::thread::sleep(Duration::from_millis(pause));
            }
            match unsafe { OpenClipboard(hwnd) } {
                Ok(()) => return Some(Self(one)),
                Err(e) => last = Some(e),
            }
        }
        if let Some(e) = last {
            crate::pwarn!("clipboard: OpenClipboard failed after {} attempts ({e})", OPEN_RETRY_MS.len() + 1);
        }
        None
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        unsafe {
            if let Err(e) = CloseClipboard() {
                crate::pwarn!("clipboard: CloseClipboard failed ({e})");
            }
        }
    }
}

/// Reads `CF_UNICODETEXT` (the system converts from `CF_TEXT`/`CF_OEMTEXT`).
/// Must be called with the clipboard open.
unsafe fn read_unicode_text() -> Option<String> {
    if IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT.0)).is_err() {
        return None;
    }
    let handle = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
    with_locked(handle, |bytes| {
        if bytes.as_ptr().align_offset(std::mem::align_of::<u16>()) == 0 {
            // Global memory is 8-byte aligned: read the UTF-16 in place.
            decode_clipboard_text(std::slice::from_raw_parts(bytes.as_ptr().cast::<u16>(), bytes.len() / 2))
        } else {
            let units: Vec<u16> =
                (0..bytes.len() / 2).map(|i| u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])).collect();
            decode_clipboard_text(&units)
        }
    })
    .flatten()
}

/// Locks a clipboard `HGLOBAL` and lends its bytes (at most 1 MiB) to `f`.
/// The clipboard keeps ownership; we only lock and unlock.
unsafe fn with_locked<R>(handle: HANDLE, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
    let mem = HGLOBAL(handle.0);
    let size = GlobalSize(mem).min(MAX_TEXT_UNITS * 2);
    let ptr = GlobalLock(mem) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let r = f(std::slice::from_raw_parts(ptr, size));
    let _ = GlobalUnlock(mem);
    Some(r)
}

/// UTF-16 clipboard text up to the first NUL (or the end of the buffer).
/// A surrogate pair cut by the size cap is dropped instead of becoming U+FFFD.
fn decode_clipboard_text(units: &[u16]) -> Option<String> {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    let mut text = units[..end].to_vec();
    trim_split_surrogate(&mut text);
    if text.is_empty() {
        return None;
    }
    Some(String::from_utf16_lossy(&text))
}

/// Drops a trailing lone high surrogate (left over from truncation).
fn trim_split_surrogate(units: &mut Vec<u16>) {
    if units.last().is_some_and(|u| (0xD800..=0xDBFF).contains(u)) {
        units.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn reads_up_to_the_nul() {
        let mut u = utf16("hello");
        u.push(0);
        u.extend(utf16("garbage after nul"));
        assert_eq!(decode_clipboard_text(&u).as_deref(), Some("hello"));
    }

    #[test]
    fn missing_nul_reads_the_whole_buffer() {
        assert_eq!(decode_clipboard_text(&utf16("no terminator")).as_deref(), Some("no terminator"));
    }

    #[test]
    fn empty_text_is_none() {
        assert_eq!(decode_clipboard_text(&[0, 65, 66]), None);
        assert_eq!(decode_clipboard_text(&[]), None);
    }

    #[test]
    fn split_surrogate_pair_is_dropped() {
        let mut u = utf16("ok \u{1F600}");
        u.pop(); // cut the low surrogate, as a size cap would
        assert_eq!(decode_clipboard_text(&u).as_deref(), Some("ok "));
    }
}
