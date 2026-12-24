//! The self-test's way into the app (`selftest.rs`): set up a state, click,
//! draw a frame and read it back. A child of `app`, so it reaches the app's
//! state. Nothing here runs in the app a person uses.

use super::*;

impl App {
    /// Self-test only: render as if the monitor had `dpi` (120 = 125 %, 144 = 150 %, 192 = 200 %).
    pub fn selftest_set_dpi(&mut self, dpi: u32) {
        let dpi = dpi.clamp(96, 480);
        self.monitor.dpi = dpi;
        self.set_dpi(dpi);
        self.request_frame();
    }

    pub fn selftest_set_expanded(&mut self, on: bool) {
        if on {
            self.expand();
        } else {
            self.collapse();
        }
    }

    /// Self-test: whether the island is open.
    pub fn selftest_expanded(&self) -> bool {
        self.expanded
    }

    /// Self-test: a maximized window across the top of the island's monitor
    /// (what the full-screen watcher reports for one), or no window there.
    pub fn selftest_window_under(&mut self, under: bool) {
        let m = &self.monitor;
        let px = (TOP_BAND * self.gfx.scale()).ceil() as i32;
        self.top_windows = if under { vec![[m.rect.left, m.top(), m.rect.right, m.top() + px]] } else { Vec::new() };
    }

    /// Self-test: what the closed island shows now, and whether it stepped aside.
    pub fn selftest_mode(&self) -> (Mode, bool) {
        (self.mode, self.st.aside)
    }

    /// Self-test only: start the real Phone drop service, fetch its page from
    /// the network address it picked, and stop it. Returns (ok, detail).
    pub fn selftest_phone_drop(&mut self) -> (bool, String) {
        match services::phonedrop::PhoneDrop::start(self.sink.clone(), Vec::new()) {
            Err(e) => (false, e),
            Ok((svc, url)) => {
                let r = selftest::fetch_phone_page(&url);
                svc.stop();
                r
            }
        }
    }


    /// At rest: outline settled, mode current, no page switch or outgoing fade.
    /// The Settings window is open.
    pub fn settings_window_open(&self) -> bool {
        self.settings_win.is_some()
    }

    /// The Settings window on `section`, light or dark, opened if it isn't:
    /// its pixels (premultiplied BGRA) and their size.
    pub fn selftest_settings_shot(&mut self, section: Section, light: bool) -> (i32, i32, Vec<u8>) {
        let mut deferred = Vec::new();
        if self.settings_win.is_none() {
            self.open_settings_window(Some(section), &mut deferred);
        }
        self.st.now = self.st.now.max(clock::mono());
        let now = self.st.now;
        let Some(w) = self.settings_win.as_mut() else { return (0, 0, Vec::new()) };
        w.view.show_section(section);
        w.view.input.mouse = None;
        w.set_light(light);
        let _ = w.paint(&mut self.st, now, None, true);
        w.take_capture()
    }

    /// The Glass colour's panel used through the window's own messages:
    /// a click on lilac, the strip dragged, a code typed over. Returns the
    /// colour after each. The settings go back afterwards.
    pub fn selftest_glass_color(&mut self) -> Vec<String> {
        use crate::ui::{wid, wid_n};
        let before = self.st.settings.clone();
        self.st.settings.theme = Theme::Glass;
        self.st.settings.glass_color.clear();
        let _ = self.selftest_settings_shot(Section::Appearance, false);
        let mut deferred = Vec::new();
        let mut seen = Vec::new();
        let place = |app: &App, id: u64| app.settings_win.as_ref().and_then(|w| Some((w.hwnd, w.scale(), w.view.hit_rect(id)?)));
        let spots = [wid_n("settingswin.glasscolor", 1), wid("settingswin.glasshue"), wid("settingswin.glasscode")].map(|id| place(self, id));
        if let [Some((hwnd, s, lilac)), Some((_, _, strip)), Some((_, _, code))] = spots {
            let mut send = |app: &mut App, msg: u32, wp: usize, p: Point| {
                let lp = ((p.y * s) as i32) << 16 | ((p.x * s) as i32 & 0xffff);
                app.handle_settings_window(hwnd, msg, WPARAM(wp), LPARAM(lp as isize), &mut deferred);
            };
            let c = lilac.center();
            send(self, WM_MOUSEMOVE, 0, c);
            send(self, WM_LBUTTONDOWN, 0, c);
            send(self, WM_LBUTTONUP, 0, c);
            seen.push(self.st.settings.glass_color.clone());
            let at = |k: f32| Point::new(strip.x + strip.w * k, strip.center().y);
            send(self, WM_LBUTTONDOWN, 0, at(0.05));
            send(self, WM_MOUSEMOVE, 0, at(0.40));
            // Off the strip while held: still dragging.
            send(self, WM_MOUSEMOVE, 0, Point::new(at(0.505).x, strip.y - 30.0));
            send(self, WM_LBUTTONUP, 0, at(0.505));
            seen.push(self.st.settings.glass_color.clone());
            send(self, WM_LBUTTONDOWN, 0, code.center());
            send(self, WM_LBUTTONUP, 0, code.center());
            for _ in 0..7 {
                send(self, WM_KEYDOWN, VK_BACK.0 as usize, c);
            }
            for ch in "#ffb3a".chars() {
                send(self, WM_CHAR, ch as usize, c);
            }
            // Not whole yet: the strip's colour stays.
            seen.push(self.st.settings.glass_color.clone());
            send(self, WM_CHAR, '7' as usize, c);
            send(self, WM_KEYDOWN, VK_RETURN.0 as usize, c);
            seen.push(self.st.settings.glass_color.clone());
        }
        let now = self.st.settings.clone();
        self.st.settings = before;
        self.settings_changed(&now);
        seen
    }

    /// The permission card used through the island's own mouse messages.
    /// Each line: what was done, whether it did what it should.
    pub fn selftest_ask_clicks(&mut self) -> Vec<(&'static str, bool)> {
        use crate::ui::wid_n;
        use poni_core::claude_ask::{parse, Answer};
        use std::sync::{Arc, Mutex};
        type Slot = Arc<Mutex<Option<Answer>>>;
        let on = self.st.addons.insert(poni_core::addons::CLAUDE_CODE.id, AddonStatus::Ready);
        self.drop_asks();
        let raw = |cmd: &str| {
            format!(
                r#"{{"session_id":"t","cwd":"C:/t","hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{{"command":"{cmd}"}},"permission_suggestions":[{{"type":"addRules","behavior":"allow","destination":"localSettings","rules":[{{"toolName":"Bash","ruleContent":"ls"}}]}}]}}"#
            )
        };
        let mut t = clock::mono().max(self.st.now) + 1.0;
        let mut frames = |app: &mut App, secs: f64| {
            for _ in 0..(secs * 60.0).ceil() as usize {
                t += 1.0 / 60.0;
                clock::hold(Some(t));
                app.frame(&mut Vec::new(), None);
            }
        };
        let add = |app: &mut App, id: u64, cmd: &str| -> Option<Slot> {
            let (handle, slot) = services::claude_ask::AskHandle::loose()?;
            app.st.asks.push(id, parse(raw(cmd).as_bytes())?).then_some(())?;
            app.ask_handles.insert(id, handle);
            Some(slot)
        };
        let send = |app: &mut App, msg: u32, p: Point| {
            let s = app.gfx.scale();
            let lp = LPARAM(((((p.y * s).round() as i32 & 0xffff) << 16) | ((p.x * s).round() as i32 & 0xffff)) as isize);
            app.handle_island(msg, WPARAM(0), lp, &mut Vec::new());
        };
        let at = |app: &App, what: &str, id: u64| app.selftest_hit_center(wid_n(what, id));
        let got = |s: &Option<Slot>| s.as_ref().and_then(|s| s.lock().ok().and_then(|a| *a));
        let long = (0..60).map(|i| format!("echo {i}")).collect::<Vec<_>>().join("\\n");
        let mut out = Vec::new();

        // The first card: a press before the half second is over.
        let (one, two) = (add(self, 9001, "ls"), add(self, 9002, "ls -a"));
        frames(self, 0.3);
        out.push(("a request comes up by itself", self.mode == Mode::Ask && self.st.ask_ui.shown == Some(9001)));
        let early = self.selftest_hit_center(wid("ask.asleep"));
        out.push(("its buttons sleep at first", early.is_some() && at(self, "ask.allow", 9001).is_none()));
        // (The leftmost sleeping button; Allow's place is tried once it is awake.)
        if let Some(p) = early {
            send(self, WM_LBUTTONDOWN, p);
            frames(self, 0.6);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.05);
        }
        out.push(("a press begun early does nothing", got(&one).is_none() && self.st.asks.list().len() == 2 && !self.expanded));
        let allow = at(self, "ask.allow", 9001);
        if let Some(p) = allow {
            // Pressed on this card, let go after the next one took its place.
            send(self, WM_LBUTTONDOWN, p);
            self.settled(&[9001]);
            frames(self, 0.7);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.05);
        }
        out.push(("a press on one card never answers the next", allow.is_some() && got(&one).is_none() && got(&two).is_none() && self.st.ask_ui.shown == Some(9002)));
        if let Some(p) = at(self, "ask.always", 9002) {
            send(self, WM_LBUTTONDOWN, p);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.1);
        }
        out.push(("Always… only shows the rule", got(&two).is_none() && self.st.ask_ui.always && at(self, "ask.confirm", 9002).is_none()));
        frames(self, 0.6);
        if let Some(p) = at(self, "ask.confirm", 9002) {
            send(self, WM_LBUTTONDOWN, p);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.05);
        }
        out.push(("Always allow answers always", got(&two) == Some(Answer::Always) && self.st.asks.is_empty()));
        // A command longer than the card.
        let three = add(self, 9003, &long);
        frames(self, 1.0);
        out.push(("Allow sleeps until the end was seen", at(self, "ask.allow", 9003).is_none() && at(self, "ask.deny", 9003).is_some()));
        self.input.wheel = -100.0;
        frames(self, 0.1);
        if let Some(p) = at(self, "ask.allow", 9003) {
            send(self, WM_LBUTTONDOWN, p);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.05);
        }
        out.push(("then Allow answers once", got(&three) == Some(Answer::Allow)));
        let four = add(self, 9004, "ls");
        frames(self, 1.0);
        if let Some(p) = at(self, "ask.deny", 9004) {
            send(self, WM_LBUTTONDOWN, p);
            send(self, WM_LBUTTONUP, p);
            frames(self, 0.05);
        }
        out.push(("Deny denies", got(&four) == Some(Answer::Deny)));
        // Nobody answers: the card goes, the request stays.
        let five = add(self, 9005, "ls");
        self.selftest_hover(None);
        frames(self, ASK_S + 1.0);
        out.push(("an ignored card goes unanswered", got(&five).is_none() && self.mode != Mode::Ask && self.st.asks.get(9005).is_some()));
        // Answered in Claude's own prompt: the call ran, or the turn moved on.
        use poni_core::claude_code::{HookEvent, Kind};
        let event = |kind: Kind, session: &str, call: u64| HookEvent { session: session.into(), project: "t".into(), kind, detail: String::new(), window: 0, process: 0, chat: 0, call };
        let six = add(self, 9006, "ls -l");
        frames(self, 0.2);
        let call = self.st.asks.get(9006).map_or(0, |a| a.req.call);
        self.on_claude_message(event(Kind::Tool, "t", call ^ 1));
        self.on_claude_message(event(Kind::Tool, "other", call));
        let kept = self.st.asks.get(9006).is_some();
        self.on_claude_message(event(Kind::Tool, "t", call));
        frames(self, 0.2);
        let ran = self.st.asks.get(9006).is_none() && self.st.asks.get(9005).is_some() && !self.ask_handles.contains_key(&9006) && self.mode != Mode::Ask;
        out.push(("the call that ran takes its card away", call != 0 && kept && ran && got(&six).is_none()));
        self.on_claude_message(event(Kind::Stop, "t", 0));
        out.push(("the turn's end takes the rest", self.st.asks.is_empty() && self.ask_handles.is_empty() && got(&five).is_none()));
        self.drop_asks();
        self.st.notice = None;
        self.st.claude.clear();
        self.st.addons.insert(poni_core::addons::CLAUDE_CODE.id, on.unwrap_or(AddonStatus::Off));
        clock::hold(None);
        out
    }

    /// Debug builds only: answer the permission requests that real hook
    /// processes bring, through the island's own mouse messages. The answer
    /// is the word in the request ("answer-deny", "-always", "-none"; else
    /// allow). A release build has nothing that answers by itself.
    #[cfg(debug_assertions)]
    pub fn selftest_serve_asks(&mut self) {
        use crate::ui::wid_n;
        self.st.addons.insert(poni_core::addons::CLAUDE_CODE.id, AddonStatus::Ready);
        self.st.settings.claude_ask = true;
        self.frame(&mut Vec::new(), None);
        let Some(a) = self.st.ask_ui.shown.and_then(|id| self.st.asks.get(id)) else { return };
        let (id, text) = (a.id, a.req.text.clone());
        let button = if text.contains("answer-none") {
            return;
        } else if text.contains("answer-deny") {
            "ask.deny"
        } else if self.st.ask_ui.always {
            "ask.confirm"
        } else if text.contains("answer-always") {
            "ask.always"
        } else {
            "ask.allow"
        };
        match self.selftest_hit_center(wid_n(button, id)) {
            Some(p) => {
                self.selftest_press(p);
                self.frame(&mut Vec::new(), None);
            }
            None => self.input.wheel = -100.0,
        }
    }

    pub fn selftest_close_settings(&mut self) {
        self.close_settings_window();
    }

    /// Draw the Settings window `n` times: whole (`only` None, as after a
    /// click) or only a part (as a frame of a glide): each frame's time to
    /// draw and show (ms), sorted.
    pub fn selftest_settings_frames(&mut self, n: usize, only: Option<Rect>) -> Vec<f64> {
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            self.st.now = self.st.now.max(clock::mono());
            let now = self.st.now;
            let Some(w) = self.settings_win.as_mut() else { break };
            let t = std::time::Instant::now();
            let _ = w.paint(&mut self.st, now, only, false);
            out.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        out.sort_by(|a, b| a.total_cmp(b));
        out
    }

    /// Film the Settings window as a person uses it (`settings_host::film`)
    /// on this monitor, at `hz`. Its clicks change a setting: it goes back
    /// as it was, unsaved, afterwards.
    pub fn selftest_settings_film(&mut self, hz: f64, on_frame: impl FnMut(usize, i32, i32, &[u8], Option<RECT>)) -> Option<settings_host::Film> {
        let (before, queued) = (self.st.settings.clone(), self.st.cmds.len());
        let film = settings_host::film(&mut self.st, self.monitor.work, self.gfx.dpi.round() as u32, hz, on_frame);
        self.st.settings = before;
        self.st.cmds.truncate(queued);
        self.st.now = clock::mono();
        film.inspect_err(|e| pwarn!("selftest: the Settings window's film couldn't open its windows ({e})")).ok()
    }

    /// The scale the Settings window draws at.
    pub fn selftest_settings_scale(&self) -> f32 {
        self.settings_win.as_ref().map_or(1.0, |w| w.scale())
    }

    /// Where its card is in its window (DIPs).
    pub fn selftest_settings_card(&self) -> Rect {
        self.settings_win.as_ref().map_or(settings_host::card_rect(crate::settings_window::CARD_H), |w| w.card())
    }

    pub fn selftest_settled(&self) -> bool {
        self.island.settled() && self.target_mode() == self.mode && self.page_anim.is_none() && self.outgoing.is_none() && !self.glass_moving
    }

    /// Self-test: the frame just drawn left the frame clock running, so
    /// something moves or asked for more frames (false = the app rests,
    /// drawing nothing until an event or a timer wakes it).
    pub fn selftest_frames_wanted(&self) -> bool {
        self.clock.active()
    }

    /// Self-test, Glass theme: `px` (BGRA, the window's size) is what's under
    /// the window, and Windows is in light (`app_light`) or dark mode.
    pub fn selftest_glass_backdrop(&mut self, px: Vec<u8>, w: i32, h: i32, app_light: bool) {
        self.glass.app_light = app_light;
        self.glass.inject(px, w, h, &mut self.gfx);
    }

    /// Self-test: a new scene starts (the glass takes its side at once).
    pub fn selftest_glass_reseed(&mut self) {
        self.glass.reseed();
    }

    /// Self-test: the lens strength, and whether the glass shows the backdrop.
    pub fn selftest_glass_switches(&mut self, lens: f32, use_copy: bool) {
        self.glass.lens = lens;
        self.glass.use_copy = use_copy;
    }

    /// Self-test: the last frame's glass came from the shader, the backdrop
    /// is on the GPU, and the look content was painted in.
    pub fn selftest_glass_state(&self) -> (bool, bool, poni_core::look::Look) {
        (self.gfx.glass_drew(), self.gfx.glass_has_copy(), self.gfx.look())
    }

    /// Self-test: the captured rectangle (surface pixels).
    pub fn selftest_capture_rect(&self) -> RECT {
        self.capture_rect
    }

    /// Self-test: frames are drawn by Microsoft's software rasterizer, not a GPU.
    pub fn selftest_software_gpu(&self) -> bool {
        self.gfx.software_gpu()
    }

    /// Render a frame right now (bypassing the clock) and return the pixels
    /// of the island's canvas (island, shoulders and hit margin) and where
    /// that canvas sits on screen.
    pub fn selftest_capture(&mut self) -> (i32, i32, Vec<u8>, (i32, i32)) {
        let mut d = Vec::new();
        self.capture_next = true;
        self.frame(&mut d, None);
        let r = self.capture_rect;
        (r.right - r.left, r.bottom - r.top, self.gfx.take_capture(), (self.surface.x + r.left, self.surface.y + r.top))
    }

    /// The window's screen rectangle as laid out (left, top, width, height).
    pub fn selftest_surface(&self) -> (i32, i32, i32, i32) {
        (self.surface.x, self.surface.y, self.surface.w, self.surface.h)
    }

    pub fn renderer(&self) -> &'static str {
        self.renderer_name()
    }

    pub fn selftest_hover(&mut self, p: Option<Point>) {
        self.input.mouse = p;
        self.hovering = p.is_some();
    }

    /// The middle of a widget drawn in the last frame, found by its id.
    pub fn selftest_hit_center(&self, id: crate::ui::WidgetId) -> Option<Point> {
        self.hits.iter().find(|h| h.id == id).map(|h| h.rect.center())
    }

    pub fn selftest_click(&mut self, p: Point) {
        self.input.mouse = Some(p);
        if let Some(h) = self.hit_at(p) {
            self.input.clicked = Some((h.id, MouseButton::Left));
        }
    }

    /// A press and release at `p` (DIPs) through the island's own mouse
    /// messages, for what acts at mouse-down (`selftest_click` only sets the
    /// click). Returns whether the island opened.
    pub fn selftest_press(&mut self, p: Point) -> bool {
        let s = self.gfx.scale();
        let (x, y) = ((p.x * s).round() as i32 & 0xffff, (p.y * s).round() as i32 & 0xffff);
        let lp = LPARAM(((y << 16) | x) as isize);
        // Nothing a left press defers (the right button's menu is what does).
        let mut deferred = Vec::new();
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp, &mut deferred);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp, &mut deferred);
        self.expanded
    }

    /// A press on the island at `p` (DIPs), a move `dx` DIPs sideways and
    /// the release there, through the island's own mouse messages. Returns
    /// whether the island opened.
    pub fn selftest_drag(&mut self, p: Point, dx: f32) -> bool {
        let s = self.gfx.scale();
        let lp = |p: Point| LPARAM(((((p.y * s).round() as i32 & 0xffff) << 16) | ((p.x * s).round() as i32 & 0xffff)) as isize);
        let to = Point::new(p.x + dx, p.y);
        let mut deferred = Vec::new();
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp(p), &mut deferred);
        self.handle_island(WM_MOUSEMOVE, WPARAM(0x0001), lp(to), &mut deferred);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp(to), &mut deferred);
        self.expanded
    }

    /// The left button goes down at `p` (window DIPs) and stays down.
    pub fn selftest_button_down(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_LBUTTONDOWN, WPARAM(0), lp, &mut Vec::new());
    }

    /// The pointer moves to `p` with the left button down.
    pub fn selftest_move(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_MOUSEMOVE, WPARAM(0x0001), lp, &mut Vec::new());
    }

    /// The left button comes up at `p`.
    pub fn selftest_button_up(&mut self, p: Point) {
        let lp = self.selftest_lparam(p);
        self.handle_island(WM_LBUTTONUP, WPARAM(0), lp, &mut Vec::new());
    }

    fn selftest_lparam(&self, p: Point) -> LPARAM {
        let s = self.gfx.scale();
        LPARAM(((((p.y * s).round() as i32 & 0xffff) << 16) | ((p.x * s).round() as i32 & 0xffff)) as isize)
    }

    /// The island's centre, DIPs from its monitor's left edge.
    pub fn selftest_island_centre(&self) -> f32 {
        (self.surface.x - self.monitor.rect.left) as f32 / self.gfx.scale() + self.cx
    }

    /// The island's monitor's width in DIPs.
    pub fn selftest_monitor_width(&self) -> f32 {
        (self.monitor.rect.right - self.monitor.rect.left) as f32 / self.gfx.scale()
    }

    /// Room the island keeps beside its body (shoulders and hit margin, or the pill's shadow).
    pub fn selftest_side_room(&self) -> f32 {
        self.island.side_room()
    }

    /// The island body in window DIPs (where clicks land).
    pub fn island_body(&self) -> Rect {
        self.island.body_rect_at(self.cx)
    }

    /// The island body relative to the last captured frame (DIPs).
    pub fn island_body_in_capture(&self) -> Rect {
        let s = self.gfx.scale();
        let r = self.capture_rect;
        self.island.body_rect_at(self.cx).offset(-(r.left as f32) / s, -(r.top as f32) / s)
    }

    pub fn scale(&self) -> f32 {
        self.gfx.scale()
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
}
