//! Other apps' notifications for Notifications, through Windows'
//! notification listener (`Windows.UI.Notifications.Management`).
//!
//! It's on by default. Windows allows it or not in Privacy & security >
//! Notifications; the page's Allow asks (its question needs the UI thread).
//! Once it's allowed, a thread reads Windows' list, and again each time an app
//! posts something, and sends what is new to the UI thread as
//! `AppEvent::Notify`. The listener's own event for that works only in a
//! packaged app, so the word comes from a WNF state (`services::wnf`), or,
//! should Windows drop that, from the banner's window showing up (which misses
//! what comes without a banner). Between notifications the thread sleeps.
//! Nothing is written down (`poni_core::notifications` decides what the
//! notice says).

use crate::events::{AppEvent, EventSink};
use crate::services::wnf;
use crate::state::NotifyAccess;
use poni_core::notifications::{Known, Seen};
use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;
use windows::core::Result;
use windows::Foundation::{AsyncOperationCompletedHandler, AsyncStatus};
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, EVENT_OBJECT_UNCLOAKED, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT};
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

/// What the listener tells the UI thread.
#[derive(Debug)]
pub enum NotifyEvent {
    /// What Windows allows now (the app passes it to [`Listener::follow`]).
    Access(NotifyAccess),
    /// The apps with notifications in Windows' list when listening began
    /// (id, name), so the page lists them before they send a new one.
    Apps(Vec<(String, String)>),
    /// A new notification.
    Seen(Seen),
}

/// An app often posts a few at once: the list is read when this long has
/// passed since the first.
const SETTLE: Duration = Duration::from_millis(50);

/// The listener while Notifications is on.
pub struct Listener {
    listener: UserNotificationListener,
    /// Listening: ends when dropped.
    ears: Option<Ears>,
    sink: EventSink,
}

impl Listener {
    /// Look at what Windows allows and listen if it lets us; `ask`: the
    /// person just switched Notifications on, so Windows' question comes now
    /// (at a start with it on, the page offers Allow instead).
    /// None, with the reason sent, when this Windows has no listener.
    pub fn start(sink: EventSink, ask: bool) -> Option<Self> {
        let listener = match UserNotificationListener::Current() {
            Ok(l) => l,
            Err(e) => {
                crate::pwarn!("notifications: no listener: {e}");
                sink.send(AppEvent::Notify(NotifyEvent::Access(NotifyAccess::Failed)));
                return None;
            }
        };
        let mut me = Self { listener, ears: None, sink };
        match me.access() {
            NotifyAccess::Ask if ask => me.ask(),
            a => me.tell(a),
        }
        Some(me)
    }

    /// What Windows says now (`Ask` for "not asked yet").
    fn access(&self) -> NotifyAccess {
        match self.listener.GetAccessStatus() {
            Ok(s) => access_of(s, false),
            Err(e) => {
                crate::pwarn!("notifications: access unreadable: {e}");
                NotifyAccess::Failed
            }
        }
    }

    /// Ask Windows (its question). On the UI thread: Windows wants it there.
    /// The answer comes back as `NotifyEvent::Access`.
    pub fn ask(&mut self) {
        let op = match self.listener.RequestAccessAsync() {
            Ok(op) => op,
            Err(e) => {
                crate::pwarn!("notifications: couldn't ask Windows: {e}");
                self.tell(NotifyAccess::Failed);
                return;
            }
        };
        self.sink.send(AppEvent::Notify(NotifyEvent::Access(NotifyAccess::Asking)));
        let sink = self.sink.clone();
        let done = op.SetCompleted(&AsyncOperationCompletedHandler::new(move |op, status| {
            let access = match (status, op.map(|o| o.GetResults())) {
                (AsyncStatus::Completed, Some(Ok(s))) => access_of(s, true),
                _ => NotifyAccess::Failed,
            };
            crate::pinfo!("notifications: Windows answered {access:?}");
            sink.send(AppEvent::Notify(NotifyEvent::Access(access)));
            Ok(())
        }));
        if let Err(e) = done {
            crate::pwarn!("notifications: no answer will come: {e}");
            self.tell(NotifyAccess::Failed);
        }
    }

    /// Look again (the page opened): the person may have changed it in
    /// Windows' settings meanwhile.
    pub fn check(&mut self) {
        let a = self.access();
        self.tell(a);
    }

    /// Pass what Windows allows to the UI thread, which hands it to `follow`.
    fn tell(&self, access: NotifyAccess) {
        self.sink.send(AppEvent::Notify(NotifyEvent::Access(access)));
    }

    /// Do what Windows allows (the app calls it for each `NotifyEvent::Access`):
    /// listen once it's allowed, stop if it no longer is. Sends nothing back
    /// unless listening fails.
    pub fn follow(&mut self, access: NotifyAccess) {
        match access {
            NotifyAccess::Allowed => self.listen(),
            NotifyAccess::Asking => {}
            _ => self.stop(),
        }
    }

    /// Start hearing new notifications; the apps already in Windows' list go
    /// to the page.
    fn listen(&mut self) {
        if self.ears.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let sink = self.sink.clone();
        let run = move || unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            // Its own: one made on the UI thread answers only there.
            match UserNotificationListener::Current() {
                Ok(l) => worker(&l, sink, rx),
                Err(e) => crate::pwarn!("notifications: no listener on its thread: {e}"),
            }
            if com {
                CoUninitialize();
            }
        };
        if let Err(e) = std::thread::Builder::new().name("poni-notify".into()).spawn(run) {
            crate::pwarn!("notifications: no thread to listen on: {e}");
            self.tell(NotifyAccess::Failed);
            return;
        }
        let word = tx.clone();
        let mut hook = None;
        if wnf::on_toast(move || {
            let _ = word.send(());
        }) {
            crate::pinfo!("notifications: listening");
        } else {
            hook = Banners::watch(tx.clone());
            crate::pinfo!("notifications: listening by the banners only ({})", if hook.is_some() { "no toast state on this Windows" } else { "and those can't be followed either" });
        }
        self.ears = Some(Ears { _tx: tx, _hook: hook });
    }

    /// Stop hearing them (Notifications off, or Windows no longer allows it).
    pub fn stop(&mut self) {
        if self.ears.take().is_some() {
            crate::pinfo!("notifications: stopped listening");
        }
    }
}

/// What makes the thread look at the list. Dropped, the channel closes and
/// the thread ends.
struct Ears {
    _tx: Sender<()>,
    _hook: Option<Banners>,
}

impl Drop for Ears {
    fn drop(&mut self) {
        // (It holds a sender of the same channel.)
        wnf::stop_toasts();
    }
}

thread_local! {
    /// Where [`Banners`] sends its word (the hook calls back on the UI thread).
    static BANNER: RefCell<Option<Sender<()>>> = const { RefCell::new(None) };
}

/// The way without the toast state: the shell's windows coming into view,
/// notification banners among them.
struct Banners(HWINEVENTHOOK);

impl Banners {
    fn watch(tx: Sender<()>) -> Option<Self> {
        let hook = unsafe { SetWinEventHook(EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED, HMODULE::default(), Some(banner), 0, 0, WINEVENT_OUTOFCONTEXT) };
        if hook.is_invalid() {
            return None;
        }
        BANNER.with(|b| *b.borrow_mut() = Some(tx));
        Some(Self(hook))
    }
}

impl Drop for Banners {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
        BANNER.with(|b| *b.borrow_mut() = None);
    }
}

unsafe extern "system" fn banner(_: HWINEVENTHOOK, _: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    let mut class = [0u16; 64];
    let n = GetClassNameW(hwnd, &mut class) as usize;
    if object == OBJID_WINDOW.0 && String::from_utf16_lossy(&class[..n]) == "Windows.UI.Core.CoreWindow" {
        BANNER.with(|b| {
            if let Some(tx) = b.borrow().as_ref() {
                let _ = tx.send(());
            }
        });
    }
}

/// Reads the list at the start and at each word, and sends what is new.
fn worker(listener: &UserNotificationListener, sink: EventSink, rx: Receiver<()>) {
    let mut known = Known::default();
    let mut first = true;
    loop {
        match look(listener) {
            Ok(list) => {
                let new = known.news(&list.iter().map(|n| (n.0, n.1)).collect::<Vec<_>>());
                if std::mem::take(&mut first) {
                    let mut apps: Vec<(String, String)> = Vec::new();
                    for (id, name) in list.iter().filter_map(|n| app_of(&n.2).ok()) {
                        if !apps.iter().any(|a| a.0 == id) {
                            apps.push((id, name));
                        }
                    }
                    sink.send(AppEvent::Notify(NotifyEvent::Apps(apps)));
                }
                // Do not disturb holds for the island too; Windows keeps them in its list.
                let quiet = !new.is_empty() && wnf::quiet_hours() == Some(true);
                for id in new.into_iter().filter(|_| !quiet) {
                    let Some(n) = list.iter().find(|n| n.0 == id) else { continue };
                    // One that can't be read (gone already, no words) is skipped.
                    match read(&n.2) {
                        Ok(seen) => sink.send(AppEvent::Notify(NotifyEvent::Seen(seen))),
                        Err(e) => crate::pinfo!("notifications: one skipped: {e}"),
                    }
                }
            }
            Err(e) => crate::pinfo!("notifications: Windows' list unreadable: {e}"),
        }
        if rx.recv().is_err() {
            return;
        }
        std::thread::sleep(SETTLE);
        while rx.try_recv().is_ok() {}
    }
}

/// Windows' list: each notification's id, when it came, and itself.
fn look(listener: &UserNotificationListener) -> Result<Vec<(u32, i64, UserNotification)>> {
    let list = listener.GetNotificationsAsync(NotificationKinds::Toast)?.get()?;
    let mut out = Vec::new();
    for i in 0..list.Size()? {
        if let Ok(n) = list.GetAt(i) {
            if let Ok(id) = n.Id() {
                out.push((id, n.CreationTime().map_or(0, |t| t.UniversalTime), n));
            }
        }
    }
    Ok(out)
}

/// Windows' status as the page shows it; `asked`: the answer to our
/// question, where "unspecified" means it went unanswered.
fn access_of(s: UserNotificationListenerAccessStatus, asked: bool) -> NotifyAccess {
    match s {
        UserNotificationListenerAccessStatus::Allowed => NotifyAccess::Allowed,
        UserNotificationListenerAccessStatus::Denied => NotifyAccess::Denied,
        _ if asked => NotifyAccess::Unanswered,
        _ => NotifyAccess::Ask,
    }
}

/// The app a notification came from: its AppUserModelID and name.
fn app_of(n: &UserNotification) -> Result<(String, String)> {
    let info = n.AppInfo()?;
    let id = info.AppUserModelId()?.to_string();
    let name = info.DisplayInfo().and_then(|d| d.DisplayName()).map(|h| h.to_string()).unwrap_or_default();
    Ok((id, name))
}

/// A notification's app and its lines of text (a toast's text elements).
fn read(n: &UserNotification) -> Result<Seen> {
    let (app_id, app) = app_of(n)?;
    let binding = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let texts = binding.GetTextElements()?;
    let mut lines = Vec::new();
    for i in 0..texts.Size()? {
        if let Ok(t) = texts.GetAt(i).and_then(|t| t.Text()) {
            lines.push(t.to_string());
        }
    }
    Ok(Seen { app_id, app, lines })
}

/// For the self-test: what this copy can do, without asking Windows anything.
pub fn describe() -> std::result::Result<String, String> {
    let status = UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()).map_err(|e| format!("listener unavailable: {e}"))?;
    let quiet = wnf::quiet_hours().map_or("unknown", |q| if q { "on" } else { "off" });
    Ok(format!("Windows says {:?}; Do not disturb: {quiet}", access_of(status, false)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use windows::core::h;
    use windows::Win32::System::Com::COINIT_APARTMENTTHREADED;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

    /// A silent test notification (sent by PowerShell's own app id, taken
    /// back at the end) must come once, with its words.
    #[test]
    #[ignore = "shows a real notification"]
    fn notify_live() {
        // As on the app's UI thread, whose listener no other thread can use.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap() };
        let (tx, rx) = mpsc::channel();
        let mut l = Listener { listener: UserNotificationListener::Current().unwrap(), ears: None, sink: EventSink::for_test(tx) };
        eprintln!("{}", describe().unwrap());
        l.listen();
        let Ok(AppEvent::Notify(NotifyEvent::Apps(apps))) = rx.recv_timeout(Duration::from_secs(3)) else { panic!("the list never came") };
        eprintln!("{} apps in Windows' list", apps.len());
        std::thread::sleep(Duration::from_millis(300));
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(h!("<toast duration='short'><visual><binding template='ToastGeneric'><text>Dynamic Island test</text><text>It goes away by itself</text></binding></visual><audio silent='true'/></toast>")).unwrap();
        let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
        let app = ToastNotificationManager::CreateToastNotifierWithId(h!("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe")).unwrap();
        let t0 = Instant::now();
        app.Show(&toast).unwrap();
        let first = rx.recv_timeout(Duration::from_secs(2));
        let took = t0.elapsed();
        std::thread::sleep(Duration::from_secs(1));
        app.Hide(&toast).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let seen: Vec<Seen> = first.into_iter().chain(rx.try_iter()).filter_map(|e| if let AppEvent::Notify(NotifyEvent::Seen(s)) = e { Some(s) } else { None }).collect();
        let ours = seen.iter().filter(|s| s.lines.first().is_some_and(|l| l == "Dynamic Island test")).count();
        eprintln!("{} new, ours {ours}, the first after {took:?}", seen.len());
        if wnf::quiet_hours() == Some(true) {
            assert_eq!(ours, 0, "Do not disturb is on");
        } else {
            assert_eq!(ours, 1);
        }
        drop(l);
    }
}
