//! The Clipboard tab, while its add-on is on
//! (`specs/clipboard-notifications-privacy`): what was copied last, newest
//! first, one row each: a text's beginning or a picture's thumbnail, how much
//! there is and how long ago. A click puts the entry back on the clipboard
//! (the island never takes the focus, so Ctrl+V goes where the person was
//! typing), the × forgets it, Clear forgets all. In memory only
//! (`poni_core::clip_history`).

use crate::commands::{ClipCmd, Command};
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::state::AppState;
use crate::ui::{wid, wid_n, PillStyle, Ui, PILL_SMALL};
use poni_core::clip_history::Content;
use poni_core::geom::{palette, Color, Point, Rect};

const HEAD_H: f32 = 34.0;
const ROW_H: f32 = 40.0;
/// Rows that fit: five, and half of the next, which says there's more.
const MAX_LIST_H: f32 = 220.0;
const EMPTY_H: f32 = 120.0;
const BADGE: f32 = 28.0;
const TEXT_X: f32 = 40.0;
const REMOVE: f32 = 24.0;
/// A row's hover wash reaches this far past its contents (as in Add-ons).
const ROW_BLEED: f32 = 8.0;
const FADE: f32 = 14.0;
/// How long a row says "Copied".
const COPIED_S: f64 = 1.5;

/// What the page keeps between frames.
#[derive(Clone, Debug, Default)]
pub struct ClipboardUi {
    pub scroll: f32,
    shown_scroll: f32,
    drawn: f64,
    /// The entry just put back, whether that worked, and when.
    pub put: Option<(u64, bool, f64)>,
}

pub fn height(st: &AppState) -> f32 {
    match st.clips.list().len() {
        0 => EMPTY_H,
        n => HEAD_H + (n as f32 * ROW_H).min(MAX_LIST_H),
    }
}

/// While the page is open: "Copied" ending, and the next "min ago" to change.
pub fn next_wake(st: &AppState) -> Option<f64> {
    let copied = st.ui.clipboard.put.map(|(.., at)| at + COPIED_S).filter(|t| *t > st.now);
    let ago = st.clips.list().iter().map(|e| e.at + ((st.now - e.at).max(0.0) / 60.0).floor() * 60.0 + 60.0).reduce(f64::min);
    copied.into_iter().chain(ago).reduce(f64::min)
}

pub fn draw(ui: &mut Ui, st: &mut AppState, area: Rect) {
    if st.clips.list().is_empty() {
        super::empty_state(ui, area, Icon::Clipboard, "Nothing copied yet.", "Texts and pictures you copy show here until the island closes.");
        return;
    }
    let mut cmd = None;
    let head = Rect::new(area.x, area.y, area.w, PILL_SMALL);
    let w = ui.pill_width("Clear", false, true);
    if ui.pill(wid("clipboard.clear"), Rect::new(head.right() - w, head.y, w, PILL_SMALL), "Clear", None, PillStyle::Utility).clicked {
        cmd = Some(ClipCmd::Clear);
    }
    let note = "Click to copy again. Kept in memory until the island closes.";
    ui.c.text(note, Rect::new(head.x, head.y, head.w - w - 12.0, head.h), &TextStyle::footnote().color(palette::TEXT_DIM));

    let view = Rect::new(area.x, area.y + HEAD_H, area.w, (area.h - HEAD_H).max(0.0));
    // The wheel is taken only when there's more than shows (otherwise it
    // keeps switching pages).
    let max_scroll = (st.clips.list().len() as f32 * ROW_H - view.h).max(0.0);
    let wheel = if max_scroll > 0.0 { ui.wheel_in(view) } else { 0.0 };
    let s = &mut st.ui.clipboard;
    s.scroll = (s.scroll - wheel * ROW_H).clamp(0.0, max_scroll);
    // After an idle gap (the frame clock was parked) step as if one frame passed.
    let now = ui.now;
    let dt = if now > s.drawn { (now - s.drawn).min(1.0 / 30.0) as f32 } else { 0.0 };
    s.drawn = now;
    let (scroll, moving) = super::tasks::glide(s.shown_scroll.clamp(0.0, max_scroll), s.scroll, dt);
    s.shown_scroll = scroll;
    if moving {
        ui.request_anim();
    }

    // (Room beside the rows for their hover wash.)
    ui.c.clip(Rect::new(view.x - ROW_BLEED, view.y, view.w + 2.0 * ROW_BLEED, view.h));
    for i in 0..st.clips.list().len() {
        let r = Rect::new(view.x, view.y + i as f32 * ROW_H - scroll, view.w, ROW_H);
        if r.bottom() > view.y && r.y < view.bottom() {
            if let Some(c) = row(ui, st, i, r, view) {
                cmd = Some(c);
            }
        }
    }
    let wide = Rect::new(view.x - ROW_BLEED, view.y, view.w + 2.0 * ROW_BLEED, FADE);
    if scroll > 0.5 {
        super::tasks::fade(ui, wide, true);
    }
    if scroll < max_scroll - 0.5 {
        super::tasks::fade(ui, Rect::new(wide.x, view.bottom() - FADE, wide.w, FADE), false);
    }
    ui.c.unclip();
    if let Some(c) = cmd {
        st.cmd(Command::Clip(c));
    }
}

/// The part of `r` inside `view` (a row half scrolled away takes the mouse
/// only where it shows).
fn shown(r: Rect, view: Rect) -> Rect {
    let (y0, y1) = (r.y.max(view.y), r.bottom().min(view.bottom()));
    Rect::new(r.x, y0, r.w, (y1 - y0).max(0.0))
}

fn row(ui: &mut Ui, st: &AppState, i: usize, r: Rect, view: Rect) -> Option<ClipCmd> {
    let e = &st.clips.list()[i];
    let cy = r.center().y;
    let wash = Rect::new(r.x - ROW_BLEED, r.y + 1.0, r.w + 2.0 * ROW_BLEED, r.h - 2.0);
    let resp = ui.button(wid_n("clipboard.row", e.id), shown(wash, view));
    let over = resp.hovered || ui.hovered(shown(wash, view));
    if over {
        ui.c.fill_rrect(wash, 10.0, if resp.pressed { palette::SURFACE_PRESSED } else { palette::SURFACE_HOVER });
    }
    let mut cmd = resp.clicked.then_some(ClipCmd::Copy(e.id));

    let badge = Rect::new(r.x, cy - BADGE / 2.0, BADGE, BADGE);
    match (&e.content, st.clip_thumbs.get(&e.id)) {
        (Content::Picture(_), Some(img)) => ui.c.image(img, badge, 6.0),
        (content, _) => {
            ui.c.fill_rrect(badge, 7.0, Color::white(0.10));
            let icon = if matches!(content, Content::Picture(_)) { Icon::Screen } else { Icon::Script };
            ui.c.icon(icon, Rect::from_center(Point::new(badge.center().x, cy), 15.0, 15.0), palette::TEXT_DIM);
        }
    }

    // Right: the ×, while the pointer is on the row; "Copied", or how long ago.
    let mut right = r.right();
    if over {
        let x = Rect::new(r.right() - REMOVE + 4.0, cy - REMOVE / 2.0, REMOVE, REMOVE);
        if ui.icon_button(wid_n("clipboard.remove", e.id), shown(x, view), Icon::Close, palette::TEXT_DIM, 12.0).clicked {
            cmd = Some(ClipCmd::Remove(e.id));
        }
        right = x.x - 6.0;
    }
    let put = st.ui.clipboard.put.filter(|(id, _, at)| *id == e.id && st.now < at + COPIED_S);
    let (when, color) = match put {
        Some((_, true, _)) => ("Copied".to_string(), palette::GREEN),
        Some((_, false, _)) => ("Couldn't copy".to_string(), palette::ORANGE),
        None => (super::claude::ago(st.now - e.at), palette::TEXT_DIM),
    };
    let when_st = TextStyle::footnote().tabular().right().color(color).weight(if put.is_some() { Weight::Semibold } else { Weight::Regular });
    let when_w = ui.c.measure(&when, &when_st, 200.0).0.ceil();
    ui.c.text(&when, Rect::new(right - when_w, r.y, when_w, r.h), &when_st);
    right -= when_w + 12.0;
    if !e.more().is_empty() {
        let st = TextStyle::footnote().right().color(palette::TEXT_FAINT);
        let w = ui.c.measure(e.more(), &st, 200.0).0.ceil();
        ui.c.text(e.more(), Rect::new(right - w, r.y, w, r.h), &st);
        right -= w + 12.0;
    }
    let x = r.x + TEXT_X;
    ui.c.text(e.title(), Rect::new(x, r.y, (right - x).max(0.0), r.h), &TextStyle::body());
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_grows_to_five_rows_and_a_half() {
        let mut st = AppState::new(Default::default(), Default::default());
        assert_eq!(height(&st), EMPTY_H);
        for i in 0..20 {
            st.clips.add(Content::Text(format!("{i}").into()), 0.0);
        }
        assert_eq!(height(&st), HEAD_H + MAX_LIST_H);
        assert!(height(&st) <= 256.0, "no taller than the System page");
    }

    #[test]
    fn it_wakes_for_copied_to_end_and_never_when_empty() {
        let mut st = AppState::new(Default::default(), Default::default());
        st.now = 100.0;
        assert_eq!(next_wake(&st), None);
        let id = st.clips.add(Content::Text("a".into()), 90.0).unwrap();
        assert_eq!(next_wake(&st), Some(150.0));
        st.ui.clipboard.put = Some((id, true, 100.0));
        assert_eq!(next_wake(&st), Some(100.0 + COPIED_S));
        st.now = 102.0;
        assert_eq!(next_wake(&st), Some(150.0));
    }
}
