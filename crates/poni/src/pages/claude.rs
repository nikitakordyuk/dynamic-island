//! The Claude tab, while the Claude Code add-on is on
//! (`specs/claude-code-sessions`): one row per known session, the latest
//! event first: a dot (orange: waiting for you; white: working; dim: done or
//! quiet), the project, its state and how long ago that changed; under it
//! the task (the person's last prompt) and what it does now. A click on a
//! row brings the session's window forward (the terminal or the Claude
//! app), or opens the Claude app when its window isn't known. Sessions
//! come from Claude Code's hooks (`services::claude_hooks`); the island
//! itself reads nothing for this page.

use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::activities::CLAUDE_ORANGE;
use crate::commands::Command;
use crate::ui::{wid_n, PillStyle, Ui, PILL_SMALL};
use poni_core::claude_code::{Session, State};
use poni_core::geom::{palette, Point, Rect};

const ROW_H: f32 = 62.0;
const MIN_H: f32 = 120.0;
const MAX_ROWS: usize = 4;
const MORE_H: f32 = 18.0;
const DOT: f32 = 4.0;
const TEXT_X: f32 = 22.0;
/// A row's hover wash reaches this far past its contents (as in Add-ons).
const ROW_BLEED: f32 = 8.0;

pub fn height(st: &AppState) -> f32 {
    let all = st.claude.list().len();
    let more = if all > MAX_ROWS { MORE_H } else { 0.0 };
    (all.min(MAX_ROWS) as f32 * ROW_H + more + 4.0).max(MIN_H)
}

/// "just now", "4 min ago", "2 h ago".
pub fn ago(secs: f64) -> String {
    let secs = secs.max(0.0);
    if secs < 60.0 {
        "just now".to_string()
    } else if secs < 3600.0 {
        format!("{} min ago", (secs / 60.0) as u64)
    } else {
        format!("{} h ago", (secs / 3600.0) as u64)
    }
}

pub fn state_word(state: State) -> &'static str {
    match state {
        State::Working => "Working",
        State::Waiting => "Waiting for you",
        State::Done => "Done",
        State::Idle => "Quiet",
    }
}

/// While the page is open, the next "min ago" to change: a frame a minute,
/// none with no sessions.
pub fn next_wake(st: &AppState) -> Option<f64> {
    st.claude.list().iter().map(|s| s.changed_at + ((st.now - s.changed_at).max(0.0) / 60.0).floor() * 60.0 + 60.0).reduce(f64::min)
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    let list = st.claude.list();
    if list.is_empty() {
        super::empty_state(ui, area, Icon::Ai, "No Claude Code sessions yet.", "Start one in a terminal or the Claude app; it shows here.");
        return;
    }
    let mut open = None;
    let mut review = None;
    for (i, s) in list.iter().take(MAX_ROWS).enumerate() {
        let r = Rect::new(area.x, area.y + i as f32 * ROW_H, area.w, ROW_H);
        // The whole row is a button: the session's window comes forward, at its chat.
        // The wash spans the whole row but a hair at each edge, so the
        // third line's descenders stay inside it.
        let wash_r = Rect::new(r.x - ROW_BLEED, r.y + 1.0, r.w + 2.0 * ROW_BLEED, r.h - 2.0);
        let resp = ui.button(wid_n("claude.row", i as u64), wash_r);
        if resp.hovered {
            let wash = if resp.pressed { palette::SURFACE_PRESSED } else { palette::SURFACE_HOVER };
            ui.c.fill_rrect(wash_r, 10.0, wash);
        }
        if resp.clicked {
            open = Some((s.window, s.chat));
        }
        row(ui, st, s, r);
        // Its permission request: the card again.
        if let Some(a) = st.asks.of_session(&s.id) {
            let w = ui.pill_width("Review", false, true);
            let b = Rect::new(r.right() - w, r.bottom() - PILL_SMALL - 7.0, w, PILL_SMALL);
            if ui.pill(wid_n("claude.review", a.id), b, "Review", None, PillStyle::Primary(CLAUDE_ORANGE)).clicked {
                review = Some(a.id);
            }
        }
    }
    if list.len() > MAX_ROWS {
        let y = area.y + MAX_ROWS as f32 * ROW_H;
        let text = format!("+{} more", list.len() - MAX_ROWS);
        ui.c.text(&text, Rect::new(area.x + TEXT_X, y, area.w - TEXT_X, MORE_H), &TextStyle::footnote().color(palette::TEXT_DIM));
    }
    if let Some(id) = review {
        st.cmd(Command::ReviewAsk(id));
    } else if let Some((w, chat)) = open {
        st.cmd(Command::FocusClaude(w, chat));
    }
}

fn row(ui: &mut Ui, st: &AppState, s: &Session, r: Rect) {
    let state = s.shown_state(st.now);
    let waiting = state == State::Waiting;
    let dot = match state {
        State::Waiting => CLAUDE_ORANGE,
        State::Working => palette::TEXT,
        State::Done | State::Idle => palette::TEXT_DIM,
    };
    let line_h = 17.0;
    let top = r.y + 5.0;
    ui.c.fill_circle(Point::new(r.x + 8.0, top + line_h / 2.0), DOT, dot);
    // First line: the project and its state; how long ago on the right.
    let ago_ts = TextStyle::footnote().tabular().right().color(palette::TEXT_DIM);
    let when = ago(st.now - s.changed_at);
    let when_w = ui.c.measure(&when, &ago_ts, 200.0).0.ceil();
    ui.c.text(&when, Rect::new(r.right() - when_w, top, when_w, line_h), &ago_ts);
    let x = r.x + TEXT_X;
    let w = (r.right() - when_w - 12.0 - x).max(0.0);
    let name = if s.project.is_empty() { "Claude Code" } else { &s.project };
    let name_ts = TextStyle::body().weight(Weight::Semibold);
    let name_w = ui.c.measure(name, &name_ts, w).0.ceil().min(w);
    ui.c.text(name, Rect::new(x, top, name_w, line_h), &name_ts);
    let word_ts = TextStyle::footnote().weight(Weight::Semibold).color(if waiting { CLAUDE_ORANGE } else { palette::TEXT_DIM });
    ui.c.text(state_word(state), Rect::new(x + name_w + 8.0, top, (w - name_w - 8.0).max(0.0), line_h), &word_ts);
    // Then the task and what it does now (nothing once done).
    let mut y = top + line_h;
    if !s.task.is_empty() {
        ui.c.text(&s.task, Rect::new(x, y, r.right() - x, 17.0), &TextStyle::footnote().color(palette::TEXT));
        y += 17.0;
    }
    if !s.action.is_empty() && matches!(state, State::Working | State::Waiting) {
        let col = if waiting { CLAUDE_ORANGE } else { palette::TEXT_DIM };
        ui.c.text(&s.action, Rect::new(x, y, r.right() - x, 17.0), &TextStyle::footnote().color(col));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ago_reads_well() {
        assert_eq!(ago(-3.0), "just now");
        assert_eq!(ago(59.0), "just now");
        assert_eq!(ago(61.0), "1 min ago");
        assert_eq!(ago(3599.0), "59 min ago");
        assert_eq!(ago(7300.0), "2 h ago");
    }
}
