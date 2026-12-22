//! The Glass theme's view of the screen: a copy of the patch under the
//! island's window, for the glass to bend, frost and tint.
//!
//! Runs only while the Glass theme is on. A thread of its own owns a Direct3D
//! device on the island monitor's adapter and duplicates that output (DXGI
//! Desktop Duplication). The island window is left out of screen capture
//! (`window::exclude_from_capture`), so the copy shows what's under it, never
//! the island itself. Windows hands over a frame only when the desktop
//! changed; the thread has the GPU copy the window's rectangle and, when the
//! pixels under the island itself really differ from the last copy, reads them
//! all and wakes the UI thread.
//!
//! The island's own frames count as desktop changes too (the equalizer's, near
//! 60 a second), and change nothing in the copy. After a few such frames in a
//! row the pixels are looked at every [`QUIET_CHECK`] only; the first real
//! change brings back every frame, so a video or a scroll under the glass
//! stays as smooth as it is.
//!
//! The copy stays in memory and is overwritten each time: never saved, never
//! logged, never sent. Interruptions (the secure desktop of a UAC prompt, a
//! display mode change or reconnect, a GPU reset) are waited out. Only what
//! can't change gives up for good, and the island then draws smoked glass:
//! a rotated display, or a display this PC never let Poni copy (Remote
//! Desktop, or no adapter that shows it can copy it). A display in HDR is
//! copied in half floats and mapped to 8-bit sRGB here (poni_core::hdr);
//! any other display is asked for 8 bits, which Windows converts to even
//! when its colour management composes the desktop in 16 bits. The log
//! says why.

use crate::events::{AppEvent, EventSink};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use poni_core::hdr::{white_from_level, HalfToSrgb, DEFAULT_WHITE};
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::HMONITOR;

/// One copy of the window's rectangle: BGRA, top-down, `w * 4` bytes a row,
/// taken with the window's top-left at (`left`, `top`) screen pixels.
pub struct Frame {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
    pub left: i32,
    pub top: i32,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Starting,
    Running,
    /// Gave up for good (the island draws smoked glass); why, for the log.
    Failed(String),
}

struct Shared {
    /// The island window's rectangle in screen pixels.
    rect: Mutex<RECT>,
    /// Bumped when the rectangle moves: the thread starts a fresh duplication,
    /// which hands over the whole screen at once.
    rect_gen: AtomicU64,
    /// The part of the window the glass shows now, in window pixels: only a
    /// change in here is worth a new copy.
    watch: Mutex<RECT>,
    latest: Mutex<Option<Arc<Frame>>>,
    generation: AtomicU64,
    status: Mutex<Status>,
    stop: AtomicBool,
}

impl Shared {
    fn watched(&self) -> RECT {
        *self.watch.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub struct Backdrop {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    taken: u64,
}

impl Backdrop {
    /// Start copying `rect` (screen pixels) on `monitor`.
    pub fn start(sink: EventSink, monitor: isize, rect: RECT) -> Self {
        let shared = Arc::new(Shared {
            rect: Mutex::new(rect),
            rect_gen: AtomicU64::new(0),
            watch: Mutex::new(RECT { left: 0, top: 0, right: rect.right - rect.left, bottom: rect.bottom - rect.top }),
            latest: Mutex::new(None),
            generation: AtomicU64::new(0),
            status: Mutex::new(Status::Starting),
            stop: AtomicBool::new(false),
        });
        let s = shared.clone();
        let tell = sink.clone();
        let thread = std::thread::Builder::new()
            .name("poni-backdrop".into())
            .spawn(move || {
                let status = match run(&s, &sink, monitor) {
                    Ok(()) => return,
                    Err(why) => why,
                };
                crate::pinfo!("glass: screen copy stopped ({status}); smoked glass instead");
                *s.status.lock().unwrap_or_else(|p| p.into_inner()) = Status::Failed(status);
                sink.send(AppEvent::Backdrop);
            })
            .ok();
        if thread.is_none() {
            *shared.status.lock().unwrap_or_else(|p| p.into_inner()) = Status::Failed("couldn't start the copy thread".into());
            tell.send(AppEvent::Backdrop);
        }
        Self { shared, thread, taken: 0 }
    }

    /// The island window moved or changed size.
    pub fn set_rect(&self, rect: RECT) {
        let mut r = self.shared.rect.lock().unwrap_or_else(|p| p.into_inner());
        if *r != rect {
            *r = rect;
            self.shared.rect_gen.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The part of the window the glass shows (window pixels). When it grows,
    /// the next desktop frame (the island's own, as it grows) brings a copy
    /// with whatever changed outside the old part meanwhile.
    pub fn set_watch(&self, area: RECT) {
        *self.shared.watch.lock().unwrap_or_else(|p| p.into_inner()) = area;
        self.wake();
    }

    /// End the thread's pause between two looks.
    fn wake(&self) {
        if let Some(t) = &self.thread {
            t.thread().unpark();
        }
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The newest copy, once each.
    pub fn take_new(&mut self) -> Option<Arc<Frame>> {
        if self.shared.generation.load(Ordering::Acquire) == self.taken {
            return None;
        }
        let f = self.shared.latest.lock().unwrap_or_else(|p| p.into_inner()).clone()?;
        self.taken = f.generation;
        Some(f)
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.wake();
        if let Some(t) = self.thread.take() {
            // The thread wakes at least every 250 ms (frame wait timeout).
            let _ = t.join();
        }
    }
}

/// Every output showing `monitor`, with its adapter. Laptops with two GPUs
/// can list the display under both; only the one that drives it can copy it.
unsafe fn find_outputs(monitor: isize) -> std::result::Result<Vec<(IDXGIAdapter1, IDXGIOutput, DXGI_OUTPUT_DESC)>, String> {
    let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| format!("no DXGI factory: {e}"))?;
    let mut found = Vec::new();
    let mut a = 0;
    while let Ok(adapter) = factory.EnumAdapters1(a) {
        let mut o = 0;
        while let Ok(output) = adapter.EnumOutputs(o) {
            if let Ok(desc) = output.GetDesc() {
                if desc.Monitor == HMONITOR(monitor as *mut core::ffi::c_void) {
                    found.push((adapter.clone(), output, desc));
                }
            }
            o += 1;
        }
        a += 1;
    }
    if found.is_empty() {
        return Err("the island's monitor isn't on any adapter's outputs".into());
    }
    Ok(found)
}

fn luid(adapter: &IDXGIAdapter1) -> Option<(u32, i32)> {
    unsafe { adapter.GetDesc1().ok().map(|d| (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart)) }
}

unsafe fn device_on(adapter: &IDXGIAdapter1) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_9_3];
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, Some(&levels), D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
    match (dev, ctx) {
        (Some(d), Some(c)) => Ok((d, c)),
        _ => Err(windows::Win32::Foundation::E_FAIL.into()),
    }
}

/// The display is in HDR (Windows sends it HDR10).
unsafe fn is_hdr(output: &IDXGIOutput) -> bool {
    output.cast::<IDXGIOutput6>().ok().and_then(|o| o.GetDesc1().ok()).is_some_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
}

/// Windows' SDR content brightness on the display `gdi` ("\\.\DISPLAY1"), in
/// scRGB units (1.0 = 80 nits): where white windows sit on an HDR desktop.
unsafe fn sdr_white(gdi: &str) -> Option<f32> {
    let (mut np, mut nm) = (0u32, 0u32);
    if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm).0 != 0 {
        return None;
    }
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
    if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None).0 != 0 {
        return None;
    }
    for p in paths.iter().take(np as usize) {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: p.sourceInfo.adapterId,
                id: p.sourceInfo.id,
            },
            ..Default::default()
        };
        if DisplayConfigGetDeviceInfo(&mut source.header) != 0 {
            continue;
        }
        if !String::from_utf16_lossy(&source.viewGdiDeviceName).trim_end_matches('\0').eq_ignore_ascii_case(gdi) {
            continue;
        }
        let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL,
                size: std::mem::size_of::<DISPLAYCONFIG_SDR_WHITE_LEVEL>() as u32,
                adapterId: p.targetInfo.adapterId,
                id: p.targetInfo.id,
            },
            ..Default::default()
        };
        if DisplayConfigGetDeviceInfo(&mut white.header) != 0 {
            return None;
        }
        return Some(white_from_level(white.SDRWhiteLevel));
    }
    None
}

/// Duplicate `output`: a display in HDR in half floats (Windows' own 8-bit
/// version of it comes out pale), any other in the 8-bit BGRA the glass
/// samples. Windows' colour management can compose an SDR desktop in 16
/// bits too; asking for 8 bits has Windows convert it.
unsafe fn duplicate(output: &IDXGIOutput, dev: &ID3D11Device, hdr: bool) -> std::result::Result<IDXGIOutputDuplication, String> {
    let formats: &[DXGI_FORMAT] = if hdr { &[DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM] } else { &[DXGI_FORMAT_B8G8R8A8_UNORM] };
    let dup = match output.cast::<IDXGIOutput5>() {
        Ok(o5) => o5.DuplicateOutput1(dev, 0, formats),
        Err(_) => output.cast::<IDXGIOutput1>().map_err(|e| format!("no IDXGIOutput1: {e}"))?.DuplicateOutput(dev),
    };
    dup.map_err(|e| {
        if e.code() == DXGI_ERROR_UNSUPPORTED {
            format!("Windows can't copy this display from the adapter that drives it ({e})")
        } else if e.code() == DXGI_ERROR_NOT_CURRENTLY_AVAILABLE {
            format!("too many screen copies running ({e})")
        } else {
            format!("screen copy refused ({e})")
        }
    })
}

/// `r` minus `origin`, clipped to `w`×`h`.
fn local(r: RECT, origin: (i32, i32), w: i32, h: i32) -> RECT {
    RECT {
        left: (r.left - origin.0).clamp(0, w),
        top: (r.top - origin.1).clamp(0, h),
        right: (r.right - origin.0).clamp(0, w),
        bottom: (r.bottom - origin.1).clamp(0, h),
    }
}

fn overlaps(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// Whether any dirty or moved rectangle of the current frame touches `area`.
/// `meta` is the frame's metadata size in bytes, which bounds both lists.
unsafe fn frame_touches(dup: &IDXGIOutputDuplication, meta: u32, area: &RECT, moves: &mut Vec<DXGI_OUTDUPL_MOVE_RECT>, dirty: &mut Vec<RECT>) -> bool {
    if meta == 0 {
        return true;
    }
    let move_size = std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>();
    moves.resize(meta as usize / move_size + 1, DXGI_OUTDUPL_MOVE_RECT::default());
    let mut used = 0u32;
    if dup.GetFrameMoveRects((moves.len() * move_size) as u32, moves.as_mut_ptr(), &mut used).is_err() {
        return true;
    }
    if moves[..(used as usize / move_size).min(moves.len())].iter().any(|m| overlaps(&m.DestinationRect, area)) {
        return true;
    }
    let rect_size = std::mem::size_of::<RECT>();
    dirty.resize(meta as usize / rect_size + 1, RECT::default());
    let mut used = 0u32;
    if dup.GetFrameDirtyRects((dirty.len() * rect_size) as u32, dirty.as_mut_ptr(), &mut used).is_err() {
        return true;
    }
    dirty[..(used as usize / rect_size).min(dirty.len())].iter().any(|d| overlaps(d, area))
}

/// This many desktop frames in a row that changed nothing under the island...
const QUIET_AFTER: u32 = 8;
/// ...and its pixels are looked at this often, until something does change.
const QUIET_CHECK: Duration = Duration::from_millis(40);

/// When to take the next desktop frame: at once while the pixels change, every
/// [`QUIET_CHECK`] after [`QUIET_AFTER`] frames that changed nothing. Windows
/// adds up what changed meanwhile, so a frame left waiting loses nothing.
#[derive(Default)]
struct Pace {
    /// Frames in a row that changed nothing.
    same: u32,
    looked: Option<Instant>,
}

impl Pace {
    /// How long until the next look (zero: now).
    fn wait(&self, now: Instant) -> Duration {
        match self.looked {
            Some(at) if self.same >= QUIET_AFTER => (at + QUIET_CHECK).saturating_duration_since(now),
            _ => Duration::ZERO,
        }
    }

    fn looked(&mut self, now: Instant, changed: bool) {
        self.looked = Some(now);
        self.same = if changed { 0 } else { self.same.saturating_add(1) };
    }
}

/// Interruptions are waited out with a growing pause; a display that never
/// once let itself be copied gives up after this long.
const NEVER_WORKED: Duration = Duration::from_secs(10);

/// Pause before trying again after an interruption (`tries` so far).
fn backoff(s: &Shared, tries: u32) -> bool {
    let wait = Duration::from_millis((100u64 << tries.min(4)).min(1000));
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if s.stop.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

/// Copy loop. Ok(()) when asked to stop; Err(why) when it can't go on.
fn run(s: &Shared, sink: &EventSink, monitor: isize) -> std::result::Result<(), String> {
    unsafe {
        let started = Instant::now();
        let mut device: Option<(ID3D11Device, ID3D11DeviceContext)> = None;
        // The adapter `device` lives on.
        let mut device_on_luid = None;
        let mut staging: Option<(ID3D11Texture2D, i32, i32, DXGI_FORMAT)> = None;
        // Half floats to 8-bit sRGB, for the SDR white it was made for.
        let mut to_srgb: Option<HalfToSrgb> = None;
        let (mut moves, mut dirty) = (Vec::new(), Vec::new());
        let mut last: Option<Arc<Frame>> = None;
        let mut announced = false;
        let mut tries = 0u32;
        // Retry after an interruption, unless stopping or this display never
        // once worked (then `why` is the reason to give up).
        let retry = |tries: &mut u32, announced: bool, why: String| -> std::result::Result<bool, String> {
            if !announced && started.elapsed() > NEVER_WORKED {
                return Err(why);
            }
            *tries += 1;
            Ok(backoff(s, *tries))
        };
        'dup: loop {
            if s.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            // Displays move, rotate and reconnect: find this one afresh each time.
            let found = match find_outputs(monitor) {
                Ok(v) => v,
                Err(why) => {
                    if !retry(&mut tries, announced, why)? {
                        return Ok(());
                    }
                    continue;
                }
            };
            let rect_gen = s.rect_gen.load(Ordering::Relaxed);
            // The adapter that worked last time first, then the others.
            let mut order: Vec<usize> = (0..found.len()).collect();
            order.sort_by_key(|&i| luid(&found[i].0) != device_on_luid);
            let mut why = String::new();
            let mut got = None;
            for i in order {
                let (adapter, output, odesc) = &found[i];
                if !matches!(odesc.Rotation, DXGI_MODE_ROTATION_IDENTITY | DXGI_MODE_ROTATION_UNSPECIFIED) {
                    return Err("the display is rotated".into());
                }
                if device.is_none() || luid(adapter) != device_on_luid {
                    match device_on(adapter) {
                        Ok(d) => {
                            device = Some(d);
                            device_on_luid = luid(adapter);
                            staging = None;
                        }
                        Err(e) => {
                            why = format!("no Direct3D device on the display's adapter: {e}");
                            device = None;
                            continue;
                        }
                    }
                }
                let Some((dev, _)) = device.as_ref() else { continue };
                let hdr = is_hdr(output);
                match duplicate(output, dev, hdr) {
                    Ok(d) => {
                        got = Some((d, *odesc, hdr));
                        break;
                    }
                    Err(e) => {
                        // Refused while a UAC prompt or the lock screen is up, or a
                        // mode change runs; the device may be from before a reset;
                        // or this adapter only lists the display another GPU drives.
                        why = e;
                        device = None;
                    }
                }
            }
            let Some((dup, odesc, hdr)) = got else {
                if !retry(&mut tries, announced, why)? {
                    return Ok(());
                }
                continue;
            };
            let Some((dev, ctx)) = device.clone() else { continue };
            let origin = (odesc.DesktopCoordinates.left, odesc.DesktopCoordinates.top);
            let name = String::from_utf16_lossy(&odesc.DeviceName).trim_end_matches('\0').to_string();
            // SDR windows sit at Windows' SDR brightness on an HDR desktop;
            // anything else arriving in half floats has white at 1.0.
            let white = if hdr { sdr_white(&name).unwrap_or(DEFAULT_WHITE) } else { 1.0 };
            if to_srgb.as_ref().map(|t| t.white()) != Some(white) {
                to_srgb = Some(HalfToSrgb::new(white));
            }
            let ddesc = dup.GetDesc();
            let (ow, oh) = (ddesc.ModeDesc.Width as i32, ddesc.ModeDesc.Height as i32);
            let mut fresh = true; // a new duplication starts with the whole screen
            let mut pace = Pace::default();
            // The part of the window the last look covered.
            let mut seen = RECT::default();
            loop {
                if s.stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                if s.rect_gen.load(Ordering::Relaxed) != rect_gen {
                    continue 'dup;
                }
                // (Woken early when the island grows or the copy stops.)
                let pause = pace.wait(Instant::now());
                if !pause.is_zero() && within(&s.watched(), &seen) {
                    std::thread::park_timeout(pause);
                    continue;
                }
                let rect = *s.rect.lock().unwrap_or_else(|p| p.into_inner());
                let area = local(rect, origin, ow, oh);
                let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
                let mut unread = false;
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut res: Option<IDXGIResource> = None;
                match dup.AcquireNextFrame(250, &mut info, &mut res) {
                    Ok(()) => {
                        let wanted = w > 0 && h > 0 && area.right > area.left && area.bottom > area.top
                            && info.LastPresentTime != 0
                            && (fresh || frame_touches(&dup, info.TotalMetadataBufferSize, &area, &mut moves, &mut dirty));
                        if wanted {
                            if let Some(tex) = res.as_ref().and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                                let mut tdesc = D3D11_TEXTURE2D_DESC::default();
                                tex.GetDesc(&mut tdesc);
                                if tdesc.Format != DXGI_FORMAT_B8G8R8A8_UNORM && tdesc.Format != DXGI_FORMAT_R16G16B16A16_FLOAT {
                                    let _ = dup.ReleaseFrame();
                                    return Err(format!("the display sends {:?} pixels", tdesc.Format));
                                }
                                match copy_area(&dev, &ctx, &tex, tdesc.Format, &mut staging, area, rect, origin) {
                                    Ok(()) => {
                                        unread = true;
                                        fresh = false;
                                    }
                                    Err(e) => crate::pwarn!("glass: copying the screen failed ({e})"),
                                }
                            }
                        }
                        let _ = dup.ReleaseFrame();
                        tries = 0;
                    }
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                    Err(e) => {
                        // Lost (desktop switch, mode change) or the GPU was reset:
                        // start over from the display, after a pause.
                        if e.code() == DXGI_ERROR_DEVICE_REMOVED || e.code() == DXGI_ERROR_DEVICE_RESET {
                            device = None;
                        }
                        if !retry(&mut tries, announced, format!("frame wait failed: {e}"))? {
                            return Ok(());
                        }
                        continue 'dup;
                    }
                }
                if fresh {
                    // Whatever the texture holds is from before this duplication.
                    continue;
                }
                // The glass shows more than it did (the island grew): what
                // changed out there since the last copy is due at once.
                let watched = s.watched();
                let grew = !within(&watched, &seen);
                let Some((st, .., format)) = staging.as_ref().filter(|st| st.1 == w && st.2 == h) else { continue };
                if !grew && !unread {
                    continue;
                }
                let mut read = Reader { ctx: &ctx, st, w, h, to_srgb: (*format == DXGI_FORMAT_R16G16B16A16_FLOAT).then_some(to_srgb.as_ref()).flatten() };
                let before = last.as_deref().filter(|l| l.w == w && l.h == h && l.left == rect.left && l.top == rect.top);
                // Frames also come for redraws that changed nothing.
                let px = match read.changed(before, clip(watched, w, h)) {
                    Ok(px) => px,
                    Err(e) => {
                        crate::pwarn!("glass: reading the screen copy failed ({e})");
                        continue;
                    }
                };
                seen = watched;
                pace.looked(Instant::now(), px.is_some());
                if let Some(px) = px {
                    let generation = s.generation.load(Ordering::Relaxed) + 1;
                    let f = Arc::new(Frame { w, h, px, left: rect.left, top: rect.top, generation });
                    *s.latest.lock().unwrap_or_else(|p| p.into_inner()) = Some(f.clone());
                    s.generation.store(generation, Ordering::Release);
                    last = Some(f);
                    if !announced {
                        announced = true;
                        *s.status.lock().unwrap_or_else(|p| p.into_inner()) = Status::Running;
                        let mode = if hdr { format!(", HDR, SDR white {:.0} nits", white * 80.0) } else { String::new() };
                        crate::pinfo!("glass: screen copy on ({name}, {ow}x{oh}{mode}, window {w}x{h} px)");
                    }
                    sink.send(AppEvent::Backdrop);
                }
            }
        }
    }
}

/// `r` inside a `w`×`h` picture.
fn clip(r: RECT, w: i32, h: i32) -> RECT {
    local(r, (0, 0), w, h)
}

/// All of `a` lies in `b` (an empty `a` always does).
fn within(a: &RECT, b: &RECT) -> bool {
    a.left >= a.right || a.top >= a.bottom || (a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom)
}

/// Whether two rows of BGRA pixels show the same colours. The desktop's alpha
/// means nothing.
fn same_colors(a: &[u8], b: &[u8]) -> bool {
    let differ = a.chunks_exact(4).zip(b.chunks_exact(4)).fold(0u32, |d, (a, b)| d | (u32::from_le_bytes([a[0], a[1], a[2], a[3]]) ^ u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
    differ & 0x00ff_ffff == 0
}

/// Copy the window's rectangle out of the desktop image into `staging`, on the
/// GPU. (The window sits on this display; a part off it would keep an older
/// copy.)
#[allow(clippy::too_many_arguments)]
unsafe fn copy_area(
    dev: &ID3D11Device,
    ctx: &ID3D11DeviceContext,
    desktop: &ID3D11Texture2D,
    format: DXGI_FORMAT,
    staging: &mut Option<(ID3D11Texture2D, i32, i32, DXGI_FORMAT)>,
    area: RECT,
    rect: RECT,
    origin: (i32, i32),
) -> Result<()> {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if !staging.as_ref().is_some_and(|s| s.1 == w && s.2 == h && s.3 == format) {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut tex = None;
        dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
        *staging = tex.map(|t| (t, w, h, format));
    }
    let Some((st, ..)) = staging.as_ref() else { return Err(windows::Win32::Foundation::E_FAIL.into()) };
    // Where the visible part of the window lands inside the window.
    let (dx, dy) = ((area.left + origin.0 - rect.left) as u32, (area.top + origin.1 - rect.top) as u32);
    let src = D3D11_BOX { left: area.left as u32, top: area.top as u32, front: 0, right: area.right as u32, bottom: area.bottom as u32, back: 1 };
    ctx.CopySubresourceRegion(st, 0, dx, dy, 0, desktop, 0, Some(&src));
    Ok(())
}

/// Reads the staging texture: `w`×`h`, 8-bit BGRA, or half floats mapped
/// through `to_srgb`.
struct Reader<'a> {
    ctx: &'a ID3D11DeviceContext,
    st: &'a ID3D11Texture2D,
    w: i32,
    h: i32,
    to_srgb: Option<&'a HalfToSrgb>,
}

impl Reader<'_> {
    /// The whole picture as opaque 8-bit BGRA, if it differs from `before`
    /// inside `watch` (or there is no `before`); None when it doesn't.
    unsafe fn changed(&mut self, before: Option<&Frame>, watch: RECT) -> Result<Option<Vec<u8>>> {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx.Map(self.st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let row = self.w as usize * 4;
        // Bytes a pixel takes in the texture.
        let size = if self.to_srgb.is_some() { 8 } else { 4 };
        let line = |y: usize, x: usize, n: usize| std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize + x * size), n * size);
        let same = before.is_some_and(|f| {
            let (x, n) = (watch.left as usize, (watch.right - watch.left).max(0) as usize);
            let mut mapped = vec![0u8; if self.to_srgb.is_some() { n * 4 } else { 0 }];
            (watch.top as usize..watch.bottom.max(watch.top) as usize).all(|y| {
                let old = &f.px[y * row + x * 4..][..n * 4];
                match self.to_srgb {
                    Some(t) => {
                        t.convert_row(line(y, x, n), &mut mapped);
                        same_colors(&mapped, old)
                    }
                    None => same_colors(line(y, x, n), old),
                }
            })
        });
        let out = (!same).then(|| {
            let mut out = vec![0u8; row * self.h as usize];
            for (y, dst) in out.chunks_exact_mut(row).enumerate() {
                match self.to_srgb {
                    Some(t) => t.convert_row(line(y, 0, self.w as usize), dst),
                    None => dst.copy_from_slice(line(y, 0, self.w as usize)),
                }
            }
            // The desktop's alpha means nothing; the frosting treats the copy as opaque.
            for a in out.iter_mut().skip(3).step_by(4) {
                *a = 255;
            }
            out
        });
        self.ctx.Unmap(self.st, 0);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_at_every_frame_until_a_few_in_a_row_change_nothing() {
        let t0 = Instant::now();
        let mut p = Pace::default();
        assert!(p.wait(t0).is_zero(), "the first frame at once");
        for _ in 0..QUIET_AFTER {
            assert!(p.wait(t0).is_zero());
            p.looked(t0, false);
        }
        assert_eq!(p.wait(t0), QUIET_CHECK);
        assert!(p.wait(t0 + QUIET_CHECK).is_zero(), "then now and again");
        p.looked(t0 + QUIET_CHECK, true);
        assert!(p.wait(t0 + QUIET_CHECK).is_zero(), "a change brings back every frame");
    }

    #[test]
    fn alpha_is_not_a_change() {
        assert!(same_colors(&[1, 2, 3, 0, 4, 5, 6, 9], &[1, 2, 3, 255, 4, 5, 6, 255]));
        assert!(!same_colors(&[1, 2, 3, 0, 4, 5, 6, 9], &[1, 2, 3, 0, 4, 5, 7, 9]));
    }

    #[test]
    fn a_growing_island_is_noticed_a_shrinking_one_is_not() {
        let r = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        assert!(within(&r(10, 0, 20, 5), &r(5, 0, 25, 9)));
        assert!(!within(&r(4, 0, 20, 5), &r(5, 0, 25, 9)));
        assert!(within(&r(4, 0, 4, 5), &r(5, 0, 25, 9)), "nothing to show");
        assert_eq!(clip(r(-5, -5, 900, 40), 692, 352), r(0, 0, 692, 40));
    }

    /// On a real screen: a small window changes colour under the copied area.
    /// `cargo test -p poni backdrop_live -- --ignored --nocapture`
    #[test]
    #[ignore = "shows a small window for a few seconds"]
    fn backdrop_live() {
        use crate::events::SendHwnd;
        use windows::core::w;
        use windows::Win32::Foundation::{COLORREF, HWND};
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let (x, y, w, h) = (200, 200, 400, 200);
            let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), w!(""), WS_POPUP, x, y, w, h, None, None, None, None).unwrap();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // Paint the part from `from` to `to` white or black (colour
            // management may shift anything between).
            let paint = |from: i32, to: i32, white: bool| {
                // (The window's own painting first, or it goes over ours.)
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                let dc = GetDC(hwnd);
                let brush = CreateSolidBrush(COLORREF(if white { 0x00ff_ffff } else { 0 }));
                FillRect(dc, &RECT { left: from, top: 0, right: to, bottom: h }, brush);
                let _ = DeleteObject(brush);
                ReleaseDC(hwnd, dc);
            };
            let (tx, _rx) = std::sync::mpsc::channel();
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut copy = Backdrop::start(EventSink::new(tx, SendHwnd::new(HWND::default())), monitor.0 as isize, RECT { left: x, top: y, right: x + w, bottom: y + h });
            // How long until the copy shows white or black at column `at`.
            let wait = |copy: &mut Backdrop, at: i32, white: bool, limit: Duration| {
                let t = Instant::now();
                while t.elapsed() < limit {
                    if copy.take_new().is_some_and(|f| (f.px[((h / 2 * w + at) * 4) as usize] > 127) == white) {
                        return Some(t.elapsed());
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                None
            };
            paint(0, w, false);
            assert!(wait(&mut copy, 50, false, Duration::from_secs(3)).is_some(), "the first copy: {:?}", copy.status());
            // The same picture again and again: frames that change nothing.
            let mut slowest = Duration::ZERO;
            for round in 0..6 {
                for _ in 0..40 {
                    paint(0, w, round % 2 == 1);
                    std::thread::sleep(Duration::from_millis(10));
                }
                while copy.take_new().is_some() {}
                paint(0, w, round % 2 == 0);
                let took = wait(&mut copy, 50, round % 2 == 0, Duration::from_secs(1)).expect("a change after a quiet spell");
                slowest = slowest.max(took);
            }
            println!("after a quiet spell a change is copied within {slowest:?}");
            assert!(slowest < QUIET_CHECK + Duration::from_millis(60));
            // Moving content: each step in turn.
            let mut total = Duration::ZERO;
            for i in 0..60 {
                paint(0, w, i % 2 == 0);
                total += wait(&mut copy, 50, i % 2 == 0, Duration::from_secs(1)).expect("a step of a moving picture");
            }
            println!("in a moving picture each step is copied in {:?} on average", total / 60);
            assert!(total / 60 < Duration::from_millis(25));
            // Outside the watched part nothing wakes the island; growing brings it.
            // (The last step left it black.)
            copy.set_watch(RECT { left: 0, top: 0, right: 100, bottom: h });
            std::thread::sleep(Duration::from_millis(400));
            while copy.take_new().is_some() {}
            paint(200, w, true);
            assert!(wait(&mut copy, 300, true, Duration::from_millis(400)).is_none(), "a change outside the watched part");
            copy.set_watch(RECT { left: 0, top: 0, right: w, bottom: h });
            let took = wait(&mut copy, 300, true, Duration::from_secs(1)).expect("what changed outside, once it grows");
            println!("grown: the rest is there after {took:?}");
            drop(copy);
            let _ = DestroyWindow(hwnd);
        }
    }
}
