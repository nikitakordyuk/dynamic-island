//! The Claude tab, while the Claude Code add-on is on
//! (`specs/claude-code-sessions`): one row per known session, the latest
//! event first: a dot (accent: waiting for you; white: working; dim: done or
//! quiet), the project, its state and how long ago that changed. Sessions
//! come from Claude Code's hooks (`services::claude_hooks`); the island
//! itself reads nothing for this page.

use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::Ui;
use poni_core::claude_code::{Session, State};
use poni_core::geom::{palette, Point, Rect};

const ROW_H: f32 = 34.0;
const MIN_H: f32 = 120.0;
const MAX_ROWS: usize = 6;
const DOT: f32 = 4.0;
const TEXT_X: f32 = 22.0;

pub fn height(st: &AppState) -> f32 {
    let n = st.claude.list().len().min(MAX_ROWS);
    (n as f32 * ROW_H + 8.0).max(MIN_H)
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
    for (i, s) in list.iter().take(MAX_ROWS).enumerate() {
        row(ui, st, s, Rect::new(area.x, area.y + i as f32 * ROW_H, area.w, ROW_H));
    }
}

fn row(ui: &mut Ui, st: &AppState, s: &Session, r: Rect) {
    let state = s.shown_state(st.now);
    let dot = match state {
        State::Waiting => st.accent,
        State::Working => palette::TEXT,
        State::Done | State::Idle => palette::TEXT_DIM,
    };
    let cy = r.center().y;
    ui.c.fill_circle(Point::new(r.x + 8.0, cy), DOT, dot);
    let ago_ts = TextStyle::footnote().tabular().right().color(palette::TEXT_DIM);
    let when = ago(st.now - s.changed_at);
    let when_w = ui.c.measure(&when, &ago_ts, 200.0).0.ceil();
    ui.c.text(&when, Rect::new(r.right() - when_w, r.y, when_w, r.h), &ago_ts);
    let x = r.x + TEXT_X;
    let w = (r.right() - when_w - 12.0 - x).max(0.0);
    let name = if s.project.is_empty() { "Claude Code" } else { &s.project };
    ui.c.text(name, Rect::new(x, r.y + 2.0, w, r.h / 2.0), &TextStyle::body().weight(Weight::Semibold));
    let word_color = if state == State::Waiting { st.accent } else { palette::TEXT_DIM };
    ui.c.text(state_word(state), Rect::new(x, cy, w, r.h / 2.0 - 2.0), &TextStyle::footnote().color(word_color));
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
