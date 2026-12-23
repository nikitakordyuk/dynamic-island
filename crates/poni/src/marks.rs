//! The marks that say a microphone or a camera is in use
//! (`specs/clipboard-notifications-privacy`): discs at the closed island's
//! right end, orange with a white microphone and green with a white camera,
//! and on the open island a line at the bottom that names the programs. A
//! muted microphone is crossed out on grey.
//!
//! The island grows for them ([`grow`]) and its content keeps the size it
//! has without them ([`split`]), so nothing it shows gives way. They stand
//! still: at rest they cost nothing. Who uses what: `services::capture_use`.

use crate::activities::Mode;
use crate::gfx::TextStyle;
use crate::icons::Icon;
use crate::island::Geom;
use crate::state::AppState;
use crate::ui::Ui;
use poni_core::geom::{palette, Color, Point, Rect};
use poni_core::settings::IdleStyle;

const DISC: f32 = 18.0;
/// Between the two discs.
const GAP: f32 = 4.0;
/// What one mark adds to the closed island; the second adds a disc and a gap.
const ONE: f32 = 24.0;
/// The open island's line.
const LINE: f32 = 22.0;
const LINE_DISC: f32 = 14.0;
/// A muted microphone's disc: solid, so it reads on any glass.
const MUTED: Color = Color::hex(0x636366);
/// The pill the marks have to themselves with the Hidden idle look.
const ALONE_H: f32 = 28.0;

/// The marks have `mode`'s island to be on (a pop-up keeps its own look for
/// its few seconds).
fn on(mode: &Mode, st: &AppState) -> bool {
    st.capture.marks() > 0 && matches!(mode, Mode::Idle | Mode::Activity(_) | Mode::Expanded(_))
}

/// The marks are all there is to see: the idle look is Hidden.
pub fn alone(mode: &Mode, st: &AppState) -> bool {
    *mode == Mode::Idle && st.settings.idle_style == IdleStyle::Hidden && on(mode, st)
}

/// What the marks take from the closed island's width.
fn width(st: &AppState) -> f32 {
    ONE + st.capture.marks().saturating_sub(1) as f32 * (DISC + GAP)
}

/// The island's size for `mode`, from `g`, its size without marks.
pub fn grow(mode: &Mode, st: &AppState, g: Geom) -> Geom {
    if !on(mode, st) {
        g
    } else if matches!(mode, Mode::Expanded(_)) {
        Geom::new(g.w, g.h + LINE, g.r)
    } else if alone(mode, st) {
        Geom::new(width(st) + ALONE_H - ONE + 4.0, ALONE_H, ALONE_H / 2.0)
    } else {
        Geom::new(g.w + width(st), g.h, g.r)
    }
}

/// The part of `body` the content has, and the marks' (None: no marks).
pub fn split(mode: &Mode, st: &AppState, body: Rect) -> (Rect, Option<Rect>) {
    if !on(mode, st) {
        return (body, None);
    }
    if matches!(mode, Mode::Expanded(_)) {
        let h = (body.h - LINE).max(0.0);
        return (Rect::new(body.x, body.y, body.w, h), Some(Rect::new(body.x, body.y + h, body.w, body.h - h)));
    }
    if alone(mode, st) {
        return (body, Some(body));
    }
    let w = (body.w - width(st)).max(0.0);
    (Rect::new(body.x, body.y, w, body.h), Some(Rect::new(body.x + w, body.y, body.w - w, body.h)))
}

/// The whole closed island, from `content`, the part [`split`] left (for
/// what runs along its edge, under the marks too).
pub fn whole(st: &AppState, content: Rect) -> Rect {
    let more = if st.capture.marks() > 0 { width(st) } else { 0.0 };
    Rect::new(content.x, content.y, content.w + more, content.h)
}

fn disc(ui: &mut Ui, st: &AppState, c: Point, size: f32, mic: bool) {
    let (icon, color) = match (mic, st.capture.muted) {
        (true, true) => (Icon::MicOff, MUTED),
        (true, false) => (Icon::Mic, palette::ORANGE),
        _ => (Icon::Camera, palette::GREEN),
    };
    ui.c.fill_circle(c, size / 2.0, color);
    let s = size * 0.66;
    // White in every look: the discs keep their colours on light glass too.
    ui.c.unthemed(|c2| c2.icon(icon, Rect::from_center(c, s, s), Color::white(1.0)));
}

/// The kinds with a mark, the microphone first.
fn kinds(st: &AppState) -> impl Iterator<Item = bool> {
    let (mic, cam) = (st.capture.mic_mark(), !st.capture.cam.is_empty());
    [(mic, true), (cam, false)].into_iter().filter(|k| k.0).map(|k| k.1)
}

/// The marks in `r`, their part of the island.
pub fn draw(ui: &mut Ui, st: &AppState, mode: &Mode, r: Rect) {
    if matches!(mode, Mode::Expanded(_)) {
        return line(ui, st, r);
    }
    let n = st.capture.marks() as f32;
    let all = n * DISC + (n - 1.0) * GAP;
    // Alone they are centred; beside content, a round end's inset from the right.
    let x0 = if alone(mode, st) { r.center().x - all / 2.0 } else { r.right() - all - ((r.h - DISC) / 2.0).min(8.0) };
    for (i, mic) in kinds(st).enumerate() {
        let c = Point::new(x0 + DISC / 2.0 + i as f32 * (DISC + GAP), r.center().y);
        disc(ui, st, c, DISC, mic);
    }
}

/// "● Discord, Chrome" for each kind, one after the other.
fn line(ui: &mut Ui, st: &AppState, r: Rect) {
    let pad = crate::pages::PAD;
    // (Up from the edge: the corners are round, and the page above ends in
    // its own bottom margin.)
    let cy = r.y + r.h / 2.0 - pad * 0.5;
    let (mut x, end) = (r.x + pad, r.right() - pad);
    let share = (end - x) / st.capture.marks().max(1) as f32;
    let ts = TextStyle::footnote().color(palette::TEXT_DIM);
    for mic in kinds(st) {
        let text = if mic { st.capture.mic_line() } else { poni_core::capture::line(&st.capture.cam) };
        disc(ui, st, Point::new(x + LINE_DISC / 2.0, cy), LINE_DISC, mic);
        let tx = x + LINE_DISC + 6.0;
        let w = ui.c.measure(&text, &ts, 1000.0).0.ceil().min(share - LINE_DISC - 18.0);
        ui.c.text(&text, Rect::new(tx, cy - 9.0, w, 18.0), &ts);
        x = tx + w + 12.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::{self, Activity, HudTag};
    use crate::pages::PageKind;
    use poni_core::capture::InUse;
    use poni_core::settings::Theme;

    fn using(mic: bool, cam: bool) -> InUse {
        let v = |b: bool| if b { vec!["Discord".to_string()] } else { vec![] };
        InUse { mic: v(mic), cam: v(cam), muted: false }
    }

    #[test]
    fn content_keeps_its_size_in_every_theme() {
        for theme in [Theme::Classic, Theme::Glass, Theme::Pill, Theme::Diorama] {
            let mut st = AppState::new(Default::default(), Default::default());
            st.settings.theme = theme;
            for mode in [Mode::Idle, Mode::Activity(Activity::Media), Mode::Activity(Activity::Timer), Mode::Expanded(PageKind::Focus)] {
                st.capture = InUse::default();
                let bare = activities::geom(&mode, &st);
                assert_eq!(split(&mode, &st, Rect::new(0.0, 0.0, bare.w, bare.h)).1, None);
                for (mic, cam) in [(true, false), (false, true), (true, true)] {
                    st.capture = using(mic, cam);
                    let g = activities::geom(&mode, &st);
                    assert!(g.w > bare.w || g.h > bare.h, "{theme:?} {mode:?} has room for the marks");
                    let (content, marks) = split(&mode, &st, Rect::new(10.0, 0.0, g.w, g.h));
                    assert!((content.w - bare.w).abs() < 0.01 && (content.h - bare.h).abs() < 0.01, "{theme:?} {mode:?}");
                    assert!(marks.is_some());
                    if !matches!(mode, Mode::Expanded(_)) {
                        assert!((whole(&st, content).w - g.w).abs() < 0.01);
                    }
                }
            }
        }
    }

    #[test]
    fn a_pop_up_has_no_marks() {
        let mut st = AppState::new(Default::default(), Default::default());
        let bare = activities::geom(&Mode::Hud(HudTag::Volume), &st);
        st.capture = using(true, true);
        assert_eq!(activities::geom(&Mode::Hud(HudTag::Volume), &st).w, bare.w);
    }

    #[test]
    fn hidden_shows_the_marks_on_a_pill_of_their_own() {
        let mut st = AppState::new(Default::default(), Default::default());
        st.settings.idle_style = IdleStyle::Hidden;
        assert!(!alone(&Mode::Idle, &st));
        st.capture = using(true, false);
        assert!(alone(&Mode::Idle, &st));
        let one = activities::geom(&Mode::Idle, &st);
        st.capture = using(true, true);
        let two = activities::geom(&Mode::Idle, &st);
        assert!(one.h == ALONE_H && two.w == one.w + DISC + GAP);
    }
}
