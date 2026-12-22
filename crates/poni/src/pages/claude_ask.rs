//! The permission card (`Mode::Ask`, `specs/claude-permissions`): a Claude
//! Code session asks to use a tool, and the person allows or denies it here.
//! The project and what it is, all of what it would do in a fixed-width
//! font, Claude's own words about it, and the buttons. "Always…" turns the
//! card to the lasting rule Claude Code offers; only "Always allow" there
//! takes it.
//!
//! A click counts only for what was read: the buttons sleep for the card's
//! first half second, and Allow until a text that scrolls was scrolled to
//! its end. Each button's id has the request's number in it, so a press
//! begun on one card never answers the next.

use crate::activities::{claude_mark, CLAUDE_ORANGE};
use crate::commands::Command;
use crate::gfx::{TextStyle, Weight};
use crate::island::Geom;
use crate::state::AppState;
use crate::ui::{wid, wid_n, CursorKind, Resp, Ui, PILL_SMALL};
use poni_core::claude_ask::{Answer, Ask};
use poni_core::geom::{palette, Color, Point, Rect};
use std::cell::{Cell, RefCell};

const W: f32 = 480.0;
const PAD: f32 = 18.0;
const TOP: f32 = 13.0;
const TITLE_H: f32 = 20.0;
const HEAD_H: f32 = 18.0;
const BOX_PAD: (f32, f32) = (11.0, 8.0);
/// The text's lines, and how many show before it scrolls.
const TEXT_SIZE: f32 = 12.0;
const LINE: f32 = 1.4;
const LINES: f32 = 8.0;
const NOTE_H: f32 = 16.0;
/// How far a wheel notch scrolls.
const WHEEL: f32 = 3.0 * TEXT_SIZE * LINE;
/// The buttons sleep this long after the card first shows.
pub const READY_AFTER: f64 = 0.5;
/// The whole card (a click on it opens Claude) and a button asleep.
pub const BODY_ID: &str = "ask";
const ASLEEP_ID: &str = "ask.asleep";

/// The card as last drawn, for its fade once the request is gone.
#[derive(Clone)]
struct Shown {
    ask: Ask,
    always: bool,
    scroll: f32,
    waiting: usize,
}

thread_local! {
    /// The text box's height, measured: `geom` has no canvas to measure
    /// with. Keyed by the request and the step.
    static FIT: Cell<(u64, bool, f32)> = const { Cell::new((0, false, 0.0)) };
    static LAST: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// What the text box, the line under it and the headline say.
fn words(a: &Ask, always: bool) -> (String, String, String, bool) {
    match a.req.always.as_ref().filter(|_| always) {
        Some(r) => (
            "Claude won't ask again for".into(),
            r.rules.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().join("\n"),
            r.reach.clone(),
            r.rules.iter().any(|r| r.1),
        ),
        None => (a.req.headline.clone(), a.req.text.clone(), if a.req.says.is_empty() { String::new() } else { format!("Claude says: {}", a.req.says) }, false),
    }
}

fn mono() -> TextStyle {
    TextStyle::new(TEXT_SIZE).mono().line_spacing(LINE).wrap().top()
}

fn view_h(text_h: f32) -> f32 {
    text_h.min(LINES * TEXT_SIZE * LINE)
}

fn height(box_h: f32, note: bool) -> f32 {
    (TOP + TITLE_H + 2.0 + HEAD_H + 7.0 + box_h + if note { 6.0 + NOTE_H } else { 0.0 } + 12.0 + PILL_SMALL + 15.0).round()
}

pub fn geom(st: &AppState) -> Geom {
    let Some(a) = st.ask_ui.shown.and_then(|id| st.asks.get(id)) else { return Geom::new(W, 150.0, 24.0) };
    let (_, text, note, _) = words(a, st.ask_ui.always);
    let (id, always, h) = FIT.with(Cell::get);
    let box_h = if (id, always) == (a.id, st.ask_ui.always) {
        h
    } else {
        // Until it's measured: about how many lines it takes.
        let lines: usize = text.lines().map(|l| l.chars().count().div_ceil(62).max(1)).take(LINES as usize).sum();
        view_h(lines as f32 * TEXT_SIZE * LINE) + 2.0 * BOX_PAD.1
    };
    Geom::new(W, height(box_h, !note.is_empty()), 24.0)
}

/// The next time the card changes by itself.
pub fn next_wake(st: &AppState) -> Option<f64> {
    st.ask_ui.shown?;
    st.ask_ui.ready_at.filter(|t| *t > st.now).into_iter().chain([st.ask_ui.until]).reduce(f64::min)
}

pub fn draw(ui: &mut Ui, st: &mut AppState, body: Rect) {
    let live = st.ask_ui.shown.and_then(|id| st.asks.get(id)).cloned();
    let is_live = live.is_some();
    let shown = match live {
        Some(ask) => Shown { ask, always: st.ask_ui.always, scroll: st.ask_ui.scroll, waiting: st.asks.list().len() },
        None => match LAST.with(|l| l.borrow().clone()) {
            Some(s) => s,
            None => return,
        },
    };
    let a = &shown.ask;
    let (headline, text, note, broad) = words(a, shown.always);
    if is_live {
        st.ask_ui.ready_at.get_or_insert(ui.now + READY_AFTER);
        ui.button(wid(BODY_ID), body);
    }
    let ready = is_live && st.ask_ui.ready_at.is_some_and(|t| ui.now >= t);
    let (x, w) = (body.x + PAD, body.w - 2.0 * PAD);

    // The project, and how many wait.
    let mut y = body.y + TOP;
    claude_mark(ui, Point::new(x + 8.0, y + TITLE_H / 2.0), 8.0, CLAUDE_ORANGE);
    let mut right = x + w;
    if shown.waiting > 1 {
        let ts = TextStyle::footnote().tabular().right().color(palette::TEXT_DIM);
        let t = format!("1 of {}", shown.waiting);
        let tw = ui.c.measure(&t, &ts, 100.0).0.ceil();
        ui.c.text(&t, Rect::new(right - tw, y, tw, TITLE_H), &ts);
        right -= tw + 10.0;
    }
    let project = if a.req.project.is_empty() { "Claude Code" } else { &a.req.project };
    ui.c.text(project, Rect::new(x + 24.0, y, (right - x - 24.0).max(0.0), TITLE_H), &TextStyle::body().weight(Weight::Semibold));
    y += TITLE_H + 2.0;
    ui.c.text(&headline, Rect::new(x, y, w, HEAD_H), &TextStyle::body().color(palette::TEXT_DIM));
    y += HEAD_H + 7.0;

    // All it would do; more than fits scrolls.
    let ts = mono().color(if broad { CLAUDE_ORANGE } else { palette::TEXT });
    let tw = w - 2.0 * BOX_PAD.0;
    let text_h = ui.c.measure(&text, &ts, tw).1.ceil();
    let vh = view_h(text_h);
    let field = Rect::new(x, y, w, vh + 2.0 * BOX_PAD.1);
    let max = (text_h - vh).max(0.0);
    let mut scroll = shown.scroll.min(max);
    if is_live {
        FIT.with(|f| {
            if f.get() != (a.id, shown.always, field.h) {
                f.set((a.id, shown.always, field.h));
                ui.request_repaint();
            }
        });
        let wheel = std::mem::take(&mut ui.input.wheel);
        if wheel != 0.0 && max > 0.0 {
            scroll = (scroll - wheel * WHEEL).clamp(0.0, max);
            ui.request_repaint();
        }
        st.ask_ui.scroll = scroll;
        st.ask_ui.end_seen |= scroll >= max - 1.0;
    }
    ui.c.fill_rrect(field, 9.0, palette::SURFACE);
    let view = Rect::new(field.x + BOX_PAD.0, field.y + BOX_PAD.1, tw, vh);
    ui.c.clip(view);
    ui.c.text(&text, Rect::new(view.x, view.y - scroll, tw, text_h + 1.0), &ts);
    ui.c.unclip();
    if max > 0.0 {
        let track = Rect::new(field.right() - 6.0, field.y + 5.0, 3.0, field.h - 10.0);
        let len = (track.h * vh / text_h).max(16.0);
        ui.c.fill_rrect(Rect::new(track.x, track.y + (track.h - len) * scroll / max, track.w, len), 1.5, Color::white(0.35));
    }
    y = field.bottom() + 6.0;
    if !note.is_empty() {
        ui.c.text(&note, Rect::new(x, y, w, NOTE_H), &TextStyle::footnote().color(palette::TEXT_DIM));
    }

    // The buttons, from the right. The answer last asked for is on the far right.
    let end_seen = !is_live || st.ask_ui.end_seen;
    let by = body.bottom() - 15.0 - PILL_SMALL;
    let mut bx = x + w;
    let mut button = |ui: &mut Ui, id: &str, label: &str, main: bool, on: bool| -> bool {
        let bw = ui.pill_width(label, false, true).max(68.0);
        bx -= bw;
        let r = Rect::new(bx, by, bw, PILL_SMALL);
        bx -= 8.0;
        let resp = match (is_live, on) {
            (true, true) => ui.button(wid_n(id, a.id), r),
            // Asleep: it takes the press, so it isn't one on the card, and does nothing.
            (true, false) => {
                ui.interact(wid(ASLEEP_ID), r, CursorKind::Arrow);
                Resp::default()
            }
            _ => Resp::default(),
        };
        let lift = if resp.pressed { 0.16 } else if resp.hovered { 0.08 } else { 0.0 };
        let (fill, ink) = match (main, on || !is_live) {
            (true, true) => (Color::lerp(CLAUDE_ORANGE, Color::rgba(1.0, 1.0, 0.998, 1.0), lift), palette::ON_ACCENT_DARK),
            (true, false) => (CLAUDE_ORANGE.with_alpha(0.28), palette::TEXT_DIM),
            (false, true) => (Color::white(0.14 + lift), palette::TEXT),
            (false, false) => (Color::white(0.09), palette::TEXT_DIM),
        };
        ui.c.fill_rrect(r, r.h / 2.0, fill);
        ui.c.text(label, r, &TextStyle::footnote().weight(Weight::Semibold).color(ink).center());
        resp.clicked
    };
    let id = a.id;
    if shown.always {
        if button(ui, "ask.confirm", "Always allow", true, ready && end_seen) {
            st.cmd(Command::AnswerAsk(id, Answer::Always));
        }
        if button(ui, "ask.back", "Back", false, ready) {
            st.ask_ui.turn(false);
            ui.request_repaint();
        }
    } else {
        if button(ui, "ask.allow", "Allow", true, ready && end_seen) {
            st.cmd(Command::AnswerAsk(id, Answer::Allow));
        }
        if a.req.always.is_some() && button(ui, "ask.always", "Always\u{2026}", false, ready) {
            st.ask_ui.turn(true);
            ui.request_repaint();
        }
        if button(ui, "ask.deny", "Deny", false, ready) {
            st.cmd(Command::AnswerAsk(id, Answer::Deny));
        }
    }
    if !end_seen {
        ui.c.text("Scroll to the end to allow", Rect::new(x, by, (bx - x).max(0.0), PILL_SMALL), &TextStyle::footnote().color(palette::TEXT_DIM));
    }
    if is_live {
        LAST.with(|l| *l.borrow_mut() = Some(Shown { scroll, ..shown }));
    }
}
