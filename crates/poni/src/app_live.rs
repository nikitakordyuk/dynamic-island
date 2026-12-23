//! The app's side of what follows Windows from the background
//! (`specs/clipboard-notifications-privacy`): the clipboard history, other
//! apps' notifications, and who uses the microphone and the camera. Each part's thread lives only while it is switched
//! on. A child of `app`, so it reaches the app's state.

use super::App;
use crate::commands::{ClipCmd, Command, NotifyCmd};
use crate::events::EventSink;
use crate::services::capture_use::CaptureUse;
use crate::services::clip_watch::{ClipEvent, ClipWatch};
use crate::services::notifications::{Listener, NotifyEvent};
use crate::state::NotifyAccess;
use crate::{pages, shell};
use poni_core::capture::InUse;
use poni_core::settings::Settings;
use windows::Win32::Foundation::HWND;

/// The running parts (None: switched off, or it couldn't start).
#[derive(Default)]
pub(super) struct Live {
    clip: Option<ClipWatch>,
    /// Other apps' notifications.
    notify: Option<Listener>,
    capture: Option<CaptureUse>,
}

impl App {
    // ------------------------------------------------------------ clipboard history

    /// Follow the Clipboard add-on's switch: on, listen for copies; off,
    /// stop and forget everything.
    pub(super) fn sync_clipboard(&mut self) {
        let on = self.st.clipboard_on() && self.selftest.is_none();
        if on == self.live.clip.is_some() {
            return;
        }
        if on {
            self.live.clip = clip_watch(&self.sink, self.helper);
        } else {
            self.live.clip = None;
            self.st.clips.clear();
            self.st.clip_thumbs.clear();
            crate::pinfo!("clipboard: history off and forgotten");
        }
    }

    /// `WM_CLIPBOARDUPDATE`: something was copied somewhere.
    pub(super) fn clipboard_changed(&self) {
        if let Some(c) = &self.live.clip {
            c.changed();
        }
    }

    pub(super) fn on_clip(&mut self, ev: ClipEvent) {
        // (One already on its way when the add-on went off.)
        if !self.st.clipboard_on() {
            return;
        }
        match ev {
            ClipEvent::Copied(content, thumb) => {
                if let (Some(id), Some(t)) = (self.st.clips.add(content, self.st.now), thumb) {
                    self.st.clip_thumbs.insert(id, t);
                }
                self.prune_thumbs();
            }
            ClipEvent::Put { id, ok } => {
                if ok {
                    self.st.clips.touch(id, self.st.now);
                }
                self.st.ui.clipboard.put = Some((id, ok, self.st.now));
            }
        }
    }

    pub(super) fn clip_cmd(&mut self, c: ClipCmd) {
        match c {
            ClipCmd::Copy(id) => {
                if let (Some(w), Some(e)) = (&self.live.clip, self.st.clips.get(id)) {
                    w.put(id, e.content.clone());
                }
            }
            ClipCmd::Remove(id) => self.st.clips.remove(id),
            ClipCmd::Clear => self.st.clips.clear(),
        }
        self.prune_thumbs();
    }

    /// A thumbnail goes with its entry.
    fn prune_thumbs(&mut self) {
        let clips = &self.st.clips;
        self.st.clip_thumbs.retain(|id, _| clips.get(*id).is_some());
    }

    // ------------------------------------------------------------ microphone and camera

    /// Follow the two switches in Settings (`before`: as they were; None at
    /// the start). Both off: nothing runs.
    pub(super) fn sync_capture(&mut self, before: Option<&Settings>) {
        let s = &self.st.settings;
        let want = (s.mark_mic, s.mark_camera);
        if self.selftest.is_some() || before.is_some_and(|b| (b.mark_mic, b.mark_camera) == want) {
            return;
        }
        self.live.capture = None;
        self.st.capture = Default::default();
        if want.0 || want.1 {
            match CaptureUse::start(self.sink.clone(), want.0, want.1) {
                Ok(c) => self.live.capture = Some(c),
                Err(e) => crate::pwarn!("capture: no thread to follow it on ({e})"),
            }
            self.tell_capture_rest();
        }
    }

    /// Nobody at the PC, or battery saver: the microphone's level isn't read.
    pub(super) fn tell_capture_rest(&self) {
        if let Some(c) = &self.live.capture {
            let r = self.rest_now();
            c.rest(r.away || r.saver);
        }
    }

    pub(super) fn on_capture(&mut self, mut now: InUse) {
        // (The last word of one just stopped may still arrive.)
        if !self.st.settings.mark_mic {
            now.mic.clear();
            now.muted = false;
        }
        if !self.st.settings.mark_camera {
            now.cam.clear();
        }
        self.st.capture = now;
    }

    // ------------------------------------------------------------ notifications

    /// Notifications came on (`ask`: by its chip in Settings' tabs row, so
    /// Windows' question comes now) or the app started with it on.
    pub(super) fn start_notify(&mut self, ask: bool) {
        self.st.notify_access = NotifyAccess::Unknown;
        if self.live.notify.is_none() {
            self.live.notify = Listener::start(self.sink.clone(), ask);
        }
    }

    /// Off: stop listening (dropping the listener stops it).
    pub(super) fn stop_notify(&mut self) {
        self.live.notify = None;
        self.st.notify_access = NotifyAccess::Unknown;
    }

    pub(super) fn notify_cmd(&mut self, c: NotifyCmd) {
        match c {
            NotifyCmd::Ask => {
                if let Some(l) = self.live.notify.as_mut() {
                    l.ask();
                }
            }
            NotifyCmd::Check => {
                if let Some(l) = self.live.notify.as_mut() {
                    l.check();
                }
            }
            NotifyCmd::OpenWindowsSettings => shell::open_notification_settings(),
        }
    }

    pub(super) fn on_notify(&mut self, ev: NotifyEvent) {
        if !self.st.notifications_on() {
            return;
        }
        match ev {
            NotifyEvent::Access(a) => {
                self.st.notify_access = a;
                if let Some(l) = self.live.notify.as_mut() {
                    l.follow(a);
                }
            }
            NotifyEvent::Apps(apps) => {
                let mut changed = false;
                for (id, name) in apps {
                    changed |= self.st.settings.notifications.remember(&id, &name).1;
                }
                if changed {
                    self.st.cmd(Command::SaveSettings);
                }
            }
            NotifyEvent::Seen(seen) => {
                let (shows, changed) = self.st.settings.notifications.remember(&seen.app_id, &seen.app);
                if changed {
                    self.st.cmd(Command::SaveSettings);
                }
                // Nobody would see it: Windows keeps it in its own list.
                if !shows || self.locked || self.display_off {
                    return;
                }
                if let Some(n) = pages::notifications::message_notice(&seen, &self.st.settings.notifications, self.st.accent, self.st.now) {
                    self.st.show_or_hold(n, self.fullscreen_hidden);
                }
            }
        }
    }
}

fn clip_watch(sink: &EventSink, helper: HWND) -> Option<ClipWatch> {
    match ClipWatch::start(sink.clone(), helper) {
        Ok(c) => {
            crate::pinfo!("clipboard: history on");
            Some(c)
        }
        Err(e) => {
            crate::pwarn!("clipboard: can't follow it ({e})");
            None
        }
    }
}
