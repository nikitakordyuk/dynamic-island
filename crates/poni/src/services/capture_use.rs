//! Who uses a microphone or a camera, for the marks on the island
//! (`specs/clipboard-notifications-privacy`; rules: `poni_core::capture`).
//!
//! One thread, asleep between Windows' own notices:
//! - microphones: Core Audio's sessions on each connected capture device. A
//!   program recording has an active one. Watching opens no stream, so it
//!   neither counts as use nor switches a Bluetooth headset to its call mode.
//! - muted: Windows' own switch tells of itself, and a Logitech headset of
//!   its button (`services::headset`). Another headset's button may tell
//!   nothing; then the signal is exact zeros (`poni_core::capture::Silence`),
//!   so its level is read, only while another program listens and someone is
//!   there.
//! - cameras: Media Foundation's sensor activity monitor, loaded only once a
//!   camera is connected.
//!
//! Without a device of a kind there is nothing to follow and no mark. The
//! thread runs only while one of the two switches is on. The callbacks only
//! wake it: Core Audio must not be called back from inside them.

use crate::events::{AppEvent, EventSink};
use crate::services::headset::Headset;
use crate::services::sysmon::app_name;
use poni_core::capture::{names, InUse, Silence};
use poni_core::{centurion, power};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::{implement, Interface, Result, GUID, PCWSTR, PWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_List_SizeW, CM_Register_Notification, CM_Unregister_Notification, CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_NOTIFY_ACTION,
    CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl, IAudioMeterInformation};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback, IMFSensorActivitiesReportCallback_Impl, IMFSensorActivityMonitor,
    MFCreateSensorActivityMonitor, MFShutdown, MFStartup, MFSTARTUP_LITE, MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// Starting a call opens and closes the device a few times: look once this
/// long has passed since the first notice.
const SETTLE: Duration = Duration::from_millis(60);
/// Between two reads of a listening microphone's level: the mark follows a
/// headset's mute button within half a second, for about 6 Mcycles a second.
const LEVEL: Duration = Duration::from_millis(100);
/// KSCATEGORY_VIDEO_CAMERA: the class every camera programs can use is in.
const CAMERAS: GUID = GUID::from_u128(0xe5323777_f976_4f5b_9b55_b94699c46e44);

enum Msg {
    /// A session began, stopped or ended, or a microphone was muted or not.
    Sessions,
    /// A microphone was plugged in or taken out.
    Mics,
    /// A camera was.
    Cameras,
    /// Each camera in the report (its link) and the processes streaming from it.
    Streaming(Vec<(String, Vec<u32>)>),
    /// Nobody is there to see the marks: read no levels.
    Rest(bool),
    Stop,
}

pub struct CaptureUse {
    tx: Sender<Msg>,
}

impl CaptureUse {
    /// Follow the microphones and/or the cameras; every change comes as
    /// `AppEvent::Capture`.
    pub fn start(sink: EventSink, mic: bool, cam: bool) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let word = tx.clone();
        std::thread::Builder::new().name("poni-capture".into()).spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            follow(sink, word, rx, mic, cam, std::process::id());
            if com {
                CoUninitialize();
            }
        })?;
        Ok(Self { tx })
    }

    /// Nobody at the PC, or battery saver: levels aren't read then.
    pub fn rest(&self, rest: bool) {
        let _ = self.tx.send(Msg::Rest(rest));
    }
}

impl Drop for CaptureUse {
    fn drop(&mut self) {
        // (The callbacks hold senders, so the channel wouldn't close by itself.)
        let _ = self.tx.send(Msg::Stop);
    }
}

/// The thread; `own` is the process that never counts.
fn follow(sink: EventSink, tx: Sender<Msg>, rx: Receiver<Msg>, mic: bool, cam: bool, own: u32) {
    let mut mics = mic.then(|| Mics::start(&tx)).and_then(|m| m.map_err(|e| crate::pwarn!("capture: microphones can't be followed ({e})")).ok());
    let mut cams = cam.then(|| Cams::start(&tx));
    crate::pinfo!("capture: following {} microphones, camera connected: {}", mics.as_ref().map_or(0, |m| m.list.len()), cams.as_ref().is_some_and(|c| c.monitor.is_some()));
    let (mut shown, mut before, mut rest) = (InUse::default(), None, false);
    let t0 = Instant::now();
    loop {
        // Names are read from files: only when who uses what changed.
        let pids = (mics.as_ref().map(Mics::recording).unwrap_or_default(), cams.as_ref().map(Cams::streaming).unwrap_or_default());
        let (muted, level) = mics.as_mut().map_or((false, false), |m| m.muted(own, rest, t0.elapsed().as_millis() as u64));
        if before.as_ref() != Some(&pids) || muted != shown.muted {
            let now = InUse { mic: names(&pids.0, own, app_name), cam: names(&pids.1, own, app_name), muted };
            before = Some(pids);
            if now != shown {
                if now.muted != shown.muted {
                    crate::pinfo!("capture: microphone {}", if now.muted { "muted" } else { "no longer muted" });
                }
                shown = now.clone();
                sink.send(AppEvent::Capture(now));
            }
        }
        let next = if level { rx.recv_timeout(LEVEL) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        let first = match next {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if matches!(first, Msg::Stop) {
            return;
        }
        std::thread::sleep(SETTLE);
        for m in std::iter::once(first).chain(rx.try_iter().collect::<Vec<_>>()) {
            match m {
                Msg::Stop => return,
                Msg::Sessions => {}
                Msg::Rest(r) => rest = r,
                Msg::Mics => {
                    if let Some(m) = &mut mics {
                        m.find();
                    }
                }
                Msg::Cameras => {
                    if let Some(c) = &mut cams {
                        c.find();
                    }
                }
                Msg::Streaming(l) => {
                    if let Some(c) = &mut cams {
                        c.users.extend(l);
                    }
                }
            }
        }
        if let Some(m) = &mut mics {
            m.list.iter_mut().for_each(|m| m.look(&tx));
        }
    }
}

// ---------------------------------------------------------------- microphones

struct Mics {
    devices: IMMDeviceEnumerator,
    client: IMMNotificationClient,
    list: Vec<Mic>,
    tx: Sender<Msg>,
}

impl Mics {
    fn start(tx: &Sender<Msg>) -> Result<Self> {
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IMMNotificationClient = Plugged(tx.clone()).into();
            devices.RegisterEndpointNotificationCallback(&client)?;
            let mut m = Self { devices, client, list: Vec::new(), tx: tx.clone() };
            m.find();
            Ok(m)
        }
    }

    /// Follow what is connected now: new ones begin, gone ones end.
    fn find(&mut self) {
        let found = match unsafe { connected(&self.devices) } {
            Ok(f) => f,
            Err(e) => {
                crate::pinfo!("capture: microphones can't be listed ({e})");
                return;
            }
        };
        self.list.retain(|m| found.iter().any(|f| f.0 == m.id));
        for (id, device) in found {
            if self.list.iter().any(|m| m.id == id) {
                continue;
            }
            match unsafe { Mic::follow(id, &device, &self.tx) } {
                Ok(m) => self.list.push(m),
                Err(e) => crate::pinfo!("capture: a microphone can't be followed ({e})"),
            }
        }
    }

    fn recording(&self) -> Vec<u32> {
        let mut pids: Vec<u32> = self.list.iter().flat_map(|m| &m.sessions).filter(|s| s.state() == Some(AudioSessionStateActive)).map(|s| s.pid).collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }

    /// Every microphone other programs listen to gives nothing; with none
    /// listened to, the default one is off. And whether
    /// a level has to be read again to know.
    fn muted(&mut self, own: u32, rest: bool, ms: u64) -> (bool, bool) {
        let (mut used, mut all, mut again) = (false, true, false);
        for m in &mut self.list {
            if !m.sessions.iter().any(|s| s.pid != own && s.state() == Some(AudioSessionStateActive)) {
                m.silence = Silence::default();
                continue;
            }
            used = true;
            if m.off() {
                continue;
            }
            // It says it isn't muted: no level to read.
            if m.button().is_some() {
                all = false;
                continue;
            }
            // At rest the mark isn't crossed: rather "it may listen" than a
            // mute that no longer holds.
            let silent = match (rest, m.level()) {
                (false, Some(peak)) => {
                    again = true;
                    m.silence.read(peak, ms)
                }
                _ => false,
            };
            all &= silent;
        }
        if used {
            return (all, again);
        }
        let default = unsafe { self.devices.GetDefaultAudioEndpoint(eCapture, eConsole).and_then(|d| d.GetId()).map(|id| taken(id)) };
        (default.is_ok_and(|id| self.list.iter().any(|m| m.id == id && m.off())), false)
    }
}

impl Drop for Mics {
    fn drop(&mut self) {
        unsafe {
            let _ = self.devices.UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

/// The capture devices that are plugged in and enabled.
unsafe fn connected(devices: &IMMDeviceEnumerator) -> Result<Vec<(String, IMMDevice)>> {
    let all = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
    let mut out = Vec::new();
    for i in 0..all.GetCount()? {
        let device = all.Item(i)?;
        out.push((taken(device.GetId()?), device));
    }
    Ok(out)
}

/// The USB ids of the device a microphone is part of.
unsafe fn usb_of(device: &IMMDevice) -> Option<(u16, u16)> {
    let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).ok()?;
    let path = taken(topology.GetConnector(0).ok()?.GetDeviceIdConnectedTo().ok()?);
    power::usb_ids(&path)
}

/// A string Windows allocated for us.
unsafe fn taken(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}

/// One microphone and the programs' sessions on it.
struct Mic {
    id: String,
    manager: IAudioSessionManager2,
    begun: IAudioSessionNotification,
    sessions: Vec<Session>,
    /// Windows' switch for it, with the notice of a change.
    volume: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
    meter: Option<IAudioMeterInformation>,
    silence: Silence,
    /// Its own mute button, where it tells of it.
    headset: Option<Headset>,
}

impl Mic {
    unsafe fn follow(id: String, device: &IMMDevice, tx: &Sender<Msg>) -> Result<Self> {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let begun: IAudioSessionNotification = Begun(tx.clone()).into();
        manager.RegisterSessionNotification(&begun)?;
        // (Without these two it is followed all the same, never as muted.)
        let volume = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).and_then(|v| {
            let off = v.GetMute()?.as_bool();
            let cb: IAudioEndpointVolumeCallback = Switched(tx.clone(), AtomicBool::new(off)).into();
            v.RegisterControlChangeNotify(&cb)?;
            Ok((v, cb))
        });
        let meter = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None);
        let word = tx.clone();
        let headset = usb_of(device).filter(|ids| ids.0 == centurion::VENDOR).and_then(|ids| Headset::follow(ids, move || drop(word.send(Msg::Sessions))));
        let mut m = Self { id, manager, begun, sessions: Vec::new(), volume: volume.ok(), meter: meter.ok(), silence: Silence::default(), headset };
        // (New sessions are told of only after the list was read once.)
        m.look(tx);
        Ok(m)
    }

    /// Switched off in Windows, or by its own button.
    fn off(&self) -> bool {
        self.button() == Some(true) || self.volume.as_ref().is_some_and(|(v, _)| unsafe { v.GetMute() }.is_ok_and(|m| m.as_bool()))
    }

    fn button(&self) -> Option<bool> {
        self.headset.as_ref()?.muted()
    }

    /// The peak of the last few milliseconds, from the stream the listening
    /// program has open.
    fn level(&self) -> Option<f32> {
        unsafe { self.meter.as_ref()?.GetPeakValue() }.ok()
    }

    /// Drop the sessions that ended, follow the new ones.
    fn look(&mut self, tx: &Sender<Msg>) {
        self.sessions.retain(|s| s.state().is_some_and(|s| s != AudioSessionStateExpired));
        let mut find = || -> Result<()> {
            unsafe {
                let all = self.manager.GetSessionEnumerator()?;
                for i in 0..all.GetCount()? {
                    let control: IAudioSessionControl2 = all.GetSession(i)?.cast()?;
                    let key = taken(control.GetSessionInstanceIdentifier()?);
                    if control.GetState()? == AudioSessionStateExpired || self.sessions.iter().any(|s| s.key == key) {
                        continue;
                    }
                    let events: IAudioSessionEvents = Changed(tx.clone()).into();
                    control.RegisterAudioSessionNotification(&events)?;
                    // (A session several processes share answers with a
                    // success code of its own, which reads as 0 here.)
                    let pid = control.GetProcessId().unwrap_or(0);
                    self.sessions.push(Session { key, pid, control, events });
                }
            }
            Ok(())
        };
        if let Err(e) = find() {
            crate::pinfo!("capture: a microphone's programs can't be read ({e})");
        }
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        unsafe {
            let _ = self.manager.UnregisterSessionNotification(&self.begun);
            if let Some((v, cb)) = &self.volume {
                let _ = v.UnregisterControlChangeNotify(cb);
            }
        }
    }
}

struct Session {
    key: String,
    pid: u32,
    control: IAudioSessionControl2,
    events: IAudioSessionEvents,
}

impl Session {
    fn state(&self) -> Option<AudioSessionState> {
        unsafe { self.control.GetState() }.ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = self.control.UnregisterAudioSessionNotification(&self.events);
        }
    }
}

#[implement(IMMNotificationClient)]
struct Plugged(Sender<Msg>);

impl IMMNotificationClient_Impl for Plugged_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        let _ = self.0.send(Msg::Mics);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Msg::Mics);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        let _ = self.0.send(Msg::Mics);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, _: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eCapture {
            let _ = self.0.send(Msg::Mics);
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// The microphone's switch in Windows, and whether it was off. Calls change
/// the level all the time, and that is no news.
#[implement(IAudioEndpointVolumeCallback)]
struct Switched(Sender<Msg>, AtomicBool);

impl IAudioEndpointVolumeCallback_Impl for Switched_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let Some(d) = (unsafe { data.as_ref() }) else { return Ok(()) };
        let off = d.bMuted.as_bool();
        if self.1.swap(off, Ordering::Relaxed) != off {
            let _ = self.0.send(Msg::Sessions);
        }
        Ok(())
    }
}

#[implement(IAudioSessionNotification)]
struct Begun(Sender<Msg>);

impl IAudioSessionNotification_Impl for Begun_Impl {
    fn OnSessionCreated(&self, _: Option<&IAudioSessionControl>) -> Result<()> {
        let _ = self.0.send(Msg::Sessions);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct Changed(Sender<Msg>);

impl IAudioSessionEvents_Impl for Changed_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        let _ = self.0.send(Msg::Sessions);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        let _ = self.0.send(Msg::Sessions);
        Ok(())
    }
}

// ---------------------------------------------------------------- cameras

struct Cams {
    monitor: Option<Monitor>,
    /// The processes streaming from each camera, as last reported.
    users: HashMap<String, Vec<u32>>,
    plugged: HCMNOTIFICATION,
    /// What the notification above sends on; Windows holds its address, so
    /// it is freed only after unregistering.
    word: *mut Sender<Msg>,
    tx: Sender<Msg>,
}

impl Cams {
    fn start(tx: &Sender<Msg>) -> Self {
        let word = Box::into_raw(Box::new(tx.clone()));
        let mut plugged = HCMNOTIFICATION::default();
        let mut filter = CM_NOTIFY_FILTER { cbSize: std::mem::size_of::<CM_NOTIFY_FILTER>() as u32, FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE, ..Default::default() };
        filter.u.DeviceInterface.ClassGuid = CAMERAS;
        let r = unsafe { CM_Register_Notification(&filter, Some(word as *const c_void), Some(camera_plugged), &mut plugged) };
        if r != CR_SUCCESS {
            crate::pwarn!("capture: cameras plugged in later won't be noticed ({})", r.0);
        }
        let mut c = Self { monitor: None, users: HashMap::new(), plugged, word, tx: tx.clone() };
        c.find();
        c
    }

    /// A camera came or went: begin again, as who uses the others is
    /// reported anew. None connected: no monitor.
    fn find(&mut self) {
        self.monitor = None;
        self.users.clear();
        if camera_connected() {
            match Monitor::start(&self.tx) {
                Ok(m) => self.monitor = Some(m),
                Err(e) => crate::pwarn!("capture: cameras can't be followed ({e})"),
            }
        }
    }

    fn streaming(&self) -> Vec<u32> {
        let mut pids: Vec<u32> = self.users.values().flatten().copied().collect();
        pids.sort_unstable();
        pids.dedup();
        pids
    }
}

impl Drop for Cams {
    fn drop(&mut self) {
        unsafe {
            if !self.plugged.is_invalid() {
                // (Waits for a callback that is running.)
                let _ = CM_Unregister_Notification(self.plugged);
            }
            drop(Box::from_raw(self.word));
        }
    }
}

unsafe extern "system" fn camera_plugged(_: HCMNOTIFICATION, word: *const c_void, _: CM_NOTIFY_ACTION, _: *const CM_NOTIFY_EVENT_DATA, _: u32) -> u32 {
    let _ = (*(word as *const Sender<Msg>)).send(Msg::Cameras);
    0
}

fn camera_connected() -> bool {
    let mut len = 0u32;
    let r = unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &CAMERAS, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
    // (An empty list is its closing zero alone.)
    r == CR_SUCCESS && len > 1
}

struct Monitor(IMFSensorActivityMonitor);

impl Monitor {
    fn start(tx: &Sender<Msg>) -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let cb: IMFSensorActivitiesReportCallback = Report(tx.clone()).into();
            MFCreateSensorActivityMonitor(&cb).and_then(|m| m.Start().map(|()| Self(m))).inspect_err(|_| {
                let _ = MFShutdown();
            })
        }
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Stop();
            let _ = MFShutdown();
        }
    }
}

#[implement(IMFSensorActivitiesReportCallback)]
struct Report(Sender<Msg>);

impl IMFSensorActivitiesReportCallback_Impl for Report_Impl {
    fn OnActivitiesReport(&self, report: Option<&IMFSensorActivitiesReport>) -> Result<()> {
        let Some(r) = report else { return Ok(()) };
        let mut list = Vec::new();
        unsafe {
            for i in 0..r.GetCount()? {
                let camera = r.GetActivityReport(i)?;
                let (mut link, mut n) = ([0u16; 512], 0u32);
                camera.GetSymbolicLink(&mut link, &mut n)?;
                let end = link.iter().position(|c| *c == 0).unwrap_or(link.len());
                let mut pids = Vec::new();
                for j in 0..camera.GetProcessCount()? {
                    let p = camera.GetProcessActivity(j)?;
                    if p.GetStreamingState()?.as_bool() {
                        pids.push(p.GetProcessId()?);
                    }
                }
                list.push((String::from_utf16_lossy(&link[..end]), pids));
            }
        }
        let _ = self.0.send(Msg::Streaming(list));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// This process opens the default microphone for a moment (nothing is
    /// kept) and must be told of, by its own name, and then no longer.
    #[test]
    #[ignore = "opens the real microphone for a second"]
    fn capture_live() {
        let (tx, rx) = mpsc::channel();
        let (word, wrx) = mpsc::channel();
        let stop = word.clone();
        let sink = EventSink::for_test(tx);
        let t = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            // (Not skipping this process, as the app does.)
            follow(sink, word, wrx, true, true, 0);
        });
        let next = |ms: u64| match rx.recv_timeout(Duration::from_millis(ms)) {
            Ok(AppEvent::Capture(u)) => Some(u),
            _ => None,
        };
        let others = next(700).unwrap_or_default();
        eprintln!("in use before: {others:?}");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let Ok(d) = e.GetDefaultAudioEndpoint(eCapture, eConsole) else {
                eprintln!("skipped: no microphone is connected");
                return;
            };
            let c: IAudioClient = d.Activate(CLSCTX_ALL, None).unwrap();
            let f = c.GetMixFormat().unwrap();
            c.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, f, None).unwrap();
            let t0 = Instant::now();
            c.Start().unwrap();
            let on = next(1500);
            eprintln!("on after {:?}: {on:?}", t0.elapsed());
            let t0 = Instant::now();
            c.Stop().unwrap();
            let off = next(1500);
            eprintln!("off after {:?}: {off:?}", t0.elapsed());
            let _ = stop.send(Msg::Stop);
            t.join().unwrap();
            assert!(on.is_some_and(|u| u.mic.len() == others.mic.len() + 1));
            assert_eq!(off.map(|u| u.mic), Some(others.mic));
        }
    }

    /// Windows' switch for the default microphone, off and on again, must be
    /// told of with nobody listening. Left alone while a program listens.
    #[test]
    #[ignore = "switches the real microphone off for a moment"]
    fn mute_live() {
        let (tx, rx) = mpsc::channel();
        let (word, wrx) = mpsc::channel();
        let stop = word.clone();
        let sink = EventSink::for_test(tx);
        let t = std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            follow(sink, word, wrx, true, false, 0);
        });
        let next = |ms: u64| match rx.recv_timeout(Duration::from_millis(ms)) {
            Ok(AppEvent::Capture(u)) => Some(u),
            _ => None,
        };
        if let Some(u) = next(700) {
            eprintln!("skipped: in use or muted already ({u:?})");
            return;
        }
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let Ok(d) = e.GetDefaultAudioEndpoint(eCapture, eConsole) else {
                eprintln!("skipped: no microphone is connected");
                return;
            };
            let v: IAudioEndpointVolume = d.Activate(CLSCTX_ALL, None).unwrap();
            let t0 = Instant::now();
            v.SetMute(true, std::ptr::null()).unwrap();
            let off = next(1500);
            let after = t0.elapsed();
            v.SetMute(false, std::ptr::null()).unwrap();
            let on = next(1500);
            eprintln!("muted after {after:?}: {off:?}; then {on:?}");
            let _ = stop.send(Msg::Stop);
            t.join().unwrap();
            assert_eq!(off, Some(InUse { muted: true, ..Default::default() }));
            assert_eq!(on, Some(InUse::default()));
        }
    }
}
