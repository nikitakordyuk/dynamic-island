//! A Logitech headset's own mute button, for the crossed-out microphone on
//! the island (`poni_core::centurion` has the protocol and why this is
//! needed). The thread `poni-headset` asks once how things stand and then
//! sleeps until the headset tells of a press: no polling, no microphone
//! open. It lives while the headset's microphone is connected and marks are
//! on (`services::capture_use`).

use poni_core::centurion::{self, Frame, Word, LEN};
use poni_core::power::usb_ids;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Devices::HumanInterfaceDevice::{HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// It answers in about 20 ms.
const ANSWER: Duration = Duration::from_millis(400);
/// Each address, when the usual one stays silent (a right one answers in 1–2 ms).
const PER_ADDRESS: Duration = Duration::from_millis(5);
/// A headset just switched on may not answer yet: ask again this often.
const RETRY_MS: u32 = 1000;
const TRIES: u32 = 6;

const UNKNOWN: u8 = 2;

/// An event of Windows', closed with its last owner.
struct Event(HANDLE);
// A handle is a number any thread may use.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    fn new() -> Option<Self> {
        unsafe { CreateEventW(None, true, false, None) }.ok().map(Self)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub struct Headset {
    muted: Arc<AtomicU8>,
    stop: Arc<Event>,
}

impl Headset {
    /// Follow the button of the headset with these USB ids; `changed` is
    /// called on its thread when [`Headset::muted`] has news.
    pub fn follow(ids: (u16, u16), changed: impl Fn() + Send + 'static) -> Option<Self> {
        let h = Self { muted: Arc::new(AtomicU8::new(UNKNOWN)), stop: Arc::new(Event::new()?) };
        let (muted, stop) = (h.muted.clone(), h.stop.clone());
        let set = move |m: Option<bool>| {
            let v = m.map_or(UNKNOWN, u8::from);
            if muted.swap(v, Ordering::Relaxed) != v {
                changed();
            }
        };
        std::thread::Builder::new().name("poni-headset".into()).spawn(move || follow(ids, &stop, set)).ok()?;
        Some(h)
    }

    /// None: it hasn't said, or can't.
    pub fn muted(&self) -> Option<bool> {
        match self.muted.load(Ordering::Relaxed) {
            UNKNOWN => None,
            v => Some(v == 1),
        }
    }
}

impl Drop for Headset {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
    }
}

fn follow(ids: (u16, u16), stop: &Arc<Event>, set: impl Fn(Option<bool>)) {
    let Some(mut link) = Link::open(ids, stop) else {
        crate::pinfo!("headset: no channel to ask about its mute button");
        return;
    };
    let mut tries = 0;
    loop {
        let Some((bridge, mute, muted)) = link.greet() else {
            tries += 1;
            if tries == TRIES {
                crate::pinfo!("headset: it doesn't tell of its mute button");
                return;
            }
            if unsafe { WaitForSingleObject(stop.0, RETRY_MS) } != WAIT_TIMEOUT {
                return;
            }
            continue;
        };
        crate::pinfo!("headset: following its mute button");
        tries = 0;
        set(Some(muted));
        loop {
            match link.next(INFINITE) {
                Got::Frame(f) => match centurion::word(&f, bridge, mute) {
                    Some(Word::Muted(m)) => set(Some(m)),
                    Some(Word::Connected(false)) => set(None),
                    // On again: ask anew, as if for the first time.
                    Some(Word::Connected(true)) => break,
                    None => {}
                },
                Got::Nothing => {}
                Got::End => return set(None),
            }
        }
    }
}

enum Got {
    Frame(Frame),
    Nothing,
    /// Told to stop, or the device is gone.
    End,
}

/// The channel, with one read always under way.
struct Link {
    file: HANDLE,
    stop: Arc<Event>,
    read: Event,
    written: Event,
    /// Windows writes into these two while `pending`, so they stay put.
    ov: Box<OVERLAPPED>,
    buf: Box<Frame>,
    pending: bool,
}

impl Link {
    fn open(ids: (u16, u16), stop: &Arc<Event>) -> Option<Self> {
        let path = super::psu::hid_paths().into_iter().find(|p| usb_ids(p) == Some(ids) && is_channel(p))?;
        let (read, written) = (Event::new()?, Event::new()?);
        let file = open(&path, (GENERIC_READ | GENERIC_WRITE).0)?;
        let ov = Box::new(OVERLAPPED { hEvent: read.0, ..Default::default() });
        Some(Self { file, stop: stop.clone(), read, written, ov, buf: Box::new([0; LEN]), pending: false })
    }

    /// Find the way to the mute feature and ask it: the bridge's index, the
    /// feature's, and whether it is muted.
    fn greet(&mut self) -> Option<(u8, u8, bool)> {
        let at = self.ask(&centurion::hello(centurion::USUAL_ADDRESS), ANSWER, centurion::address);
        let at = at.or_else(|| (0..=255).find_map(|a| self.ask(&centurion::hello(a), PER_ADDRESS, centurion::address)))?;
        let bridge = self.ask(&centurion::find_bridge(at), ANSWER, centurion::bridge).filter(|b| *b != 0)?;
        let mute = self.ask(&centurion::find_mute(at, bridge), ANSWER, |f| centurion::mute(f, bridge)).filter(|m| *m != 0)?;
        self.ask(&centurion::is_muted(at, bridge, mute), ANSWER, |f| match centurion::word(f, bridge, mute) {
            Some(Word::Muted(m)) => Some((bridge, mute, m)),
            _ => None,
        })
    }

    fn ask<T>(&mut self, question: &Frame, wait: Duration, answer: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
        self.send(question)?;
        let end = Instant::now() + wait;
        loop {
            let left = end.saturating_duration_since(Instant::now()).as_millis() as u32;
            match self.next(left) {
                Got::Frame(f) => {
                    if let Some(a) = answer(&f[..]) {
                        return Some(a);
                    }
                }
                Got::Nothing | Got::End => return None,
            }
        }
    }

    /// The next frame, waiting up to `ms`.
    fn next(&mut self, ms: u32) -> Got {
        unsafe {
            if !self.pending {
                let _ = ResetEvent(self.read.0);
                *self.ov = OVERLAPPED { hEvent: self.read.0, ..Default::default() };
                match ReadFile(self.file, Some(&mut self.buf[..]), None, Some(&mut *self.ov)) {
                    Ok(()) => {}
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                    Err(_) => return Got::End,
                }
                self.pending = true;
            }
            match WaitForMultipleObjects(&[self.stop.0, self.read.0], false, ms) {
                WAIT_TIMEOUT => Got::Nothing,
                w if w.0 == WAIT_OBJECT_0.0 + 1 => {
                    self.pending = false;
                    let mut n = 0;
                    match GetOverlappedResult(self.file, &*self.ov, &mut n, false) {
                        Ok(()) => {
                            self.buf[(n as usize).min(LEN)..].fill(0);
                            Got::Frame(*self.buf)
                        }
                        Err(_) => Got::End,
                    }
                }
                _ => Got::End,
            }
        }
    }

    fn send(&self, f: &Frame) -> Option<()> {
        let mut ov = OVERLAPPED { hEvent: self.written.0, ..Default::default() };
        let mut n = 0;
        unsafe {
            let _ = ResetEvent(self.written.0);
            match WriteFile(self.file, Some(&f[..]), None, Some(&mut ov)) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
                Err(_) => return None,
            }
            if WaitForSingleObject(self.written.0, ANSWER.as_millis() as u32) != WAIT_OBJECT_0 {
                let _ = CancelIoEx(self.file, Some(&ov));
            }
            // (A cancelled write ends before its buffer goes.)
            GetOverlappedResult(self.file, &ov, &mut n, true).ok()
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        unsafe {
            if self.pending {
                let _ = CancelIoEx(self.file, Some(&*self.ov));
                let mut n = 0;
                let _ = GetOverlappedResult(self.file, &*self.ov, &mut n, true);
            }
            let _ = CloseHandle(self.file);
        }
    }
}

fn open(path: &str, access: u32) -> Option<HANDLE> {
    unsafe { CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, HANDLE::default()) }.ok()
}

/// This HID interface is the channel (a headset has others: its volume
/// wheel's, and one for updates).
fn is_channel(path: &str) -> bool {
    let Some(file) = open(path, 0) else { return false };
    let (mut data, mut caps) = (PHIDP_PREPARSED_DATA::default(), HIDP_CAPS::default());
    unsafe {
        let ok = HidD_GetPreparsedData(file, &mut data).as_bool();
        if ok {
            if HidP_GetCaps(data, &mut caps) != HIDP_STATUS_SUCCESS {
                caps = HIDP_CAPS::default();
            }
            let _ = HidD_FreePreparsedData(data);
        }
        let _ = CloseHandle(file);
    }
    caps.UsagePage == centurion::USAGE_PAGE && usize::from(caps.InputReportByteLength) == LEN && usize::from(caps.OutputReportByteLength) == LEN
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// The connected headset says whether it is muted (questions only).
    #[test]
    #[ignore = "asks the real headset"]
    fn headset_live() {
        let Some(ids) = super::super::psu::hid_paths().iter().filter(|p| is_channel(p)).find_map(|p| usb_ids(p)) else {
            eprintln!("skipped: no headset with such a channel");
            return;
        };
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        let h = Headset::follow(ids, move || drop(tx.send(()))).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).expect("an answer");
        eprintln!("muted: {:?}, known after {:?}", h.muted(), t0.elapsed());
        assert!(h.muted().is_some());
    }
}
