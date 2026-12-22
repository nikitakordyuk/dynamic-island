//! The Clipboard add-on's Windows side
//! (`specs/clipboard-notifications-privacy`): hears about each copy, reads it
//! and hands it to the UI thread, which keeps the history
//! (`poni_core::clip_history`); and puts an entry back on the clipboard.
//!
//! Windows tells the helper window (`WM_CLIPBOARDUPDATE`), which only wakes
//! the thread here: a picture can be tens of megabytes, and none of that
//! belongs on the UI thread. Between copies the thread sleeps. It exists only
//! while the add-on is on. What was copied is never logged.

use crate::events::{AppEvent, EventSink, SendHwnd};
use crate::gfx::Image;
use crate::services::{clipboard, imaging};
use poni_core::clip_history::{Content, Picture};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};

/// One copy often comes as several notices (a format at a time): the thread
/// reads once this long has passed without another.
const SETTLE: Duration = Duration::from_millis(80);
/// ...but a program that keeps writing is read by then all the same.
const SETTLE_TIMES: u32 = 8;
/// The thumbnail's shorter side, in pixels (rows are 40 DIPs, screens up to 300 %).
const THUMB_PX: u32 = 96;

/// What the thread tells the UI thread.
pub enum ClipEvent {
    /// Something was copied (a picture comes with its thumbnail).
    Copied(Content, Option<Image>),
    /// An entry is back on the clipboard, or couldn't be put there.
    Put { id: u64, ok: bool },
}

enum Msg {
    /// The clipboard changed.
    Changed,
    Put(u64, Content),
}

pub struct ClipWatch {
    tx: Sender<Msg>,
    helper: HWND,
}

impl ClipWatch {
    /// Start listening; `helper` is the window Windows tells.
    pub fn start(sink: EventSink, helper: HWND) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let owner = SendHwnd::new(helper);
        std::thread::Builder::new().name("poni-clipboard".into()).spawn(move || worker(sink, rx, owner)).map_err(|e| e.to_string())?;
        unsafe { AddClipboardFormatListener(helper) }.map_err(|e| e.to_string())?;
        Ok(Self { tx, helper })
    }

    /// `WM_CLIPBOARDUPDATE` came.
    pub fn changed(&self) {
        let _ = self.tx.send(Msg::Changed);
    }

    /// Put an entry back on the clipboard (`ClipEvent::Put` answers).
    pub fn put(&self, id: u64, content: Content) {
        let _ = self.tx.send(Msg::Put(id, content));
    }
}

impl Drop for ClipWatch {
    fn drop(&mut self) {
        // (The channel closing ends the thread.)
        unsafe {
            if let Err(e) = RemoveClipboardFormatListener(self.helper) {
                crate::pwarn!("clipboard: still listening ({e})");
            }
        }
    }
}

fn worker(sink: EventSink, rx: Receiver<Msg>, owner: SendHwnd) {
    let put = |id: u64, content: Content| {
        let ok = match &content {
            Content::Text(t) => clipboard::put_text(owner.hwnd(), t),
            Content::Picture(p) => match imaging::png_to_dib(&p.png) {
                Ok(dib) => clipboard::put_picture(owner.hwnd(), &p.png, &dib),
                Err(e) => {
                    crate::pwarn!("clipboard: a kept picture can't go back: {e}");
                    false
                }
            },
        };
        sink.send(AppEvent::Clip(ClipEvent::Put { id, ok }));
    };
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Put(id, c) => {
                put(id, c);
                continue;
            }
            Msg::Changed => {}
        }
        for _ in 0..SETTLE_TIMES {
            match rx.recv_timeout(SETTLE) {
                Ok(Msg::Changed) => {}
                Ok(Msg::Put(id, c)) => put(id, c),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if let Some((content, thumb)) = read(owner.hwnd()) {
            sink.send(AppEvent::Clip(ClipEvent::Copied(content, thumb)));
        }
    }
}

/// What is on the clipboard now, if it's something to keep.
fn read(owner: HWND) -> Option<(Content, Option<Image>)> {
    let kept = match clipboard::read_copy(owner)? {
        // (An emptied text: what "Use token from clipboard" leaves behind.)
        clipboard::Copied::Text(t) if t.is_empty() => return None,
        clipboard::Copied::Text(t) => return Some((Content::Text(t.into()), None)),
        clipboard::Copied::Png(b) => imaging::keep(b, true, THUMB_PX),
        clipboard::Copied::Dib(b) => imaging::dib_to_bmp(&b).ok_or_else(|| "not a bitmap Windows describes".to_string()).and_then(|b| imaging::keep(b, false, THUMB_PX)),
        clipboard::Copied::TooBig => {
            crate::pinfo!("clipboard: a copy too big to keep was left out");
            return None;
        }
        clipboard::Copied::Private | clipboard::Copied::Other => return None,
    };
    match kept {
        Ok(k) => {
            let picture = Picture { png: k.png, w: k.w, h: k.h, thumb_bytes: k.thumb.pixels.len() };
            Some((Content::Picture(Arc::new(picture)), Some(k.thumb)))
        }
        Err(e) => {
            crate::pinfo!("clipboard: a copied picture was left out ({e})");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, HWND_MESSAGE, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE,
        WM_CLIPBOARDUPDATE,
    };

    /// A picture of four colours, as PNG.
    fn picture() -> Vec<u8> {
        let mut dib = Vec::new();
        for v in [40u32, 2, 2] {
            dib.extend_from_slice(&v.to_le_bytes());
        }
        dib.extend_from_slice(&[1, 0, 32, 0]);
        dib.extend_from_slice(&[0; 24]);
        // Bottom row first: blue, white; then red, green.
        dib.extend_from_slice(&[255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0]);
        imaging::keep(imaging::dib_to_bmp(&dib).unwrap(), false, 2).unwrap().png
    }

    #[test]
    fn a_picture_survives_the_way_through_png_and_back() {
        let png = picture();
        let dib = imaging::png_to_dib(&png).unwrap();
        assert_eq!(&dib[..12], &[40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&dib[40..], &[255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 255, 0, 0]);
        let k = imaging::keep(png.clone(), true, 2).unwrap();
        assert_eq!((k.w, k.h, k.png == png), (2, 2, true));
        assert!(imaging::keep(vec![1, 2, 3], true, 2).is_err());
        assert!(imaging::dib_to_bmp(&[0; 20]).is_none());
    }

    /// The real clipboard: what is on it goes back at the end.
    #[test]
    #[ignore = "writes to the real clipboard for a second"]
    fn clip_live() {
        unsafe {
            let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None).unwrap();
            let Some(before) = clipboard::save_all(hwnd) else {
                eprintln!("skipped: the clipboard is busy");
                return;
            };
            let (tx, rx) = std::sync::mpsc::channel();
            let watch = ClipWatch::start(EventSink::for_test(tx), hwnd).unwrap();
            let wait = |n: usize| {
                let (mut got, end) = (Vec::new(), Instant::now() + Duration::from_millis(1500));
                while Instant::now() < end && got.len() < n {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        if m.message == WM_CLIPBOARDUPDATE {
                            watch.changed();
                        }
                        DispatchMessageW(&m);
                    }
                    while let Ok(AppEvent::Clip(ev)) = rx.try_recv() {
                        got.push(ev);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                got
            };
            let t0 = Instant::now();
            watch.put(1, Content::Text("Dynamic Island clipboard test".into()));
            let got = wait(2);
            eprintln!("text back after {:?}", t0.elapsed());
            let text = matches!(&got[..], [ClipEvent::Put { id: 1, ok: true }, ClipEvent::Copied(Content::Text(t), None)] if &**t == "Dynamic Island clipboard test");
            let png = picture();
            let p = Content::Picture(Arc::new(Picture { png: png.clone(), w: 2, h: 2, thumb_bytes: 0 }));
            watch.put(2, p);
            let got = wait(2);
            let pic = matches!(&got[..], [ClipEvent::Put { id: 2, ok: true }, ClipEvent::Copied(Content::Picture(p), Some(_))] if p.png == png);
            // A copy marked private, as password managers do.
            clipboard::put_private(hwnd, "secret");
            let private = wait(1).is_empty();
            drop(watch);
            let back = clipboard::put_all(hwnd, &before) && clipboard::save_all(hwnd).is_some_and(|now| before.iter().all(|b| now.contains(b)));
            eprintln!("{} formats that were there are back: {back}", before.len());
            let _ = DestroyWindow(hwnd);
            assert!(back && text && pic && private, "text {text}, picture {pic}, private left out {private}");
        }
    }
}
