//! The clock's looks on the resting island (`Settings::clock_face`): what the
//! Clock idle look draws when nothing happens. `Plain` is the original (the
//! time alone, drawn by `activities` and `pill::idle`); the others are drawn
//! here, the same in every theme but Diorama, whose picture is its own clock.
//!
//! Each shows only what the minute tick already brings (`st.local`,
//! `st.power`), so a face adds no wake, no frame and no poll at rest.

use crate::activities::{clock_badge, ClockBadge};
use crate::gfx::{TextStyle, Weight};
use crate::icons::Icon;
use crate::island::Geom;
use crate::state::AppState;
use crate::ui::Ui;
use poni_core::datetime::{fmt_clock, fmt_date_short, LocalDateTime, MONTH_SHORT, WEEKDAY_SHORT};
use poni_core::geom::{palette, Color, Point, Rect};
use poni_core::settings::{ClockFace, IdleStyle, Theme};
use std::cell::Cell;

/// Between two parts of a face.
const GAP: f32 = 8.0;
/// The Ring face's ring: the centre line's radius and the line.
const RING_R: f32 = 6.75;
const RING_LINE: f32 = 2.5;
/// The Dial face's dial.
const DIAL_R: f32 = 10.0;
/// The Day face's bars: one per hour.
const HOURS: usize = 24;
const BAR_W: f32 = 1.5;
const BAR_STEP: f32 = 3.5;
const BOLT: f32 = 12.0;
/// The Split face's line, the Leaf face's leaf and the Chip face's pill.
const RULE_H: f32 = 14.0;
const LEAF: f32 = 22.0;
const LEAF_BAND: f32 = 4.0;
const CHIP_H: f32 = 22.0;
const CHIP_PAD: f32 = 9.0;
/// The Week face: one letter per day, from Monday.
const WEEK: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
const WEEK_STEP: f32 = 12.0;
const FILL: Color = Color::white(0.14);
const SOFT: Color = Color::white(0.62);
const FAINT: Color = Color::white(0.24);

thread_local! {
    /// The width a face measured when last drawn, and which face it was: the
    /// size is asked for without a canvas to measure text with (as in
    /// `pill::status`).
    static WIDTH: Cell<Option<(ClockFace, f32)>> = const { Cell::new(None) };
}

/// The face to draw here, or `None` where the resting island isn't a clock
/// or is the plain one.
pub fn active(st: &AppState) -> Option<ClockFace> {
    let s = &st.settings;
    let clock = match s.idle_style {
        IdleStyle::Clock => true,
        // The status bar is the Pill theme's; the others show the clock.
        IdleStyle::Status => s.theme != Theme::Pill,
        _ => false,
    };
    (clock && s.theme != Theme::Diorama && s.clock_face != ClockFace::Plain).then_some(s.clock_face)
}

/// Height, corner radius off the Pill theme, and the air at each end.
fn shape(face: ClockFace) -> (f32, f32, f32) {
    match face {
        ClockFace::Duo | ClockFace::Stack => (36.0, 16.0, 18.0),
        // The chip's round end sits concentric with the island's.
        ClockFace::Chip => (32.0, 14.0, 12.0),
        ClockFace::Slim => (22.0, 10.0, 14.0),
        _ => (32.0, 14.0, 16.0),
    }
}

pub fn geom(st: &AppState) -> Option<Geom> {
    let face = active(st)?;
    let (h, radius, _) = shape(face);
    let w = WIDTH.with(|w| w.get()).filter(|(f, _)| *f == face).map_or_else(|| estimate(face), |(_, w)| w);
    Some(Geom::new(w, h, if st.settings.theme == Theme::Pill { h / 2.0 } else { radius }))
}

/// A first guess, before the face was ever drawn.
fn estimate(face: ClockFace) -> f32 {
    match face {
        ClockFace::Plain | ClockFace::Ring => 96.0,
        ClockFace::Date | ClockFace::Stack => 128.0,
        ClockFace::Split | ClockFace::Chip => 138.0,
        ClockFace::Leaf => 140.0,
        ClockFace::Week => 168.0,
        ClockFace::Duo => 92.0,
        ClockFace::Dial => 132.0,
        ClockFace::Day => 162.0,
        ClockFace::Slim => 62.0,
    }
}

/// "14", "08" and, on a 12-hour clock, "PM".
fn parts(t: &LocalDateTime, h24: bool) -> (String, String, &'static str) {
    if h24 {
        return (format!("{:02}", t.hour), format!("{:02}", t.minute), "");
    }
    let h = if t.hour.is_multiple_of(12) { 12 } else { t.hour % 12 };
    (h.to_string(), format!("{:02}", t.minute), if t.hour < 12 { "AM" } else { "PM" })
}

/// The hands as shares of a turn from 12 o'clock: the hour's, the minute's.
fn hands(t: &LocalDateTime) -> (f32, f32) {
    let m = f32::from(t.minute) / 60.0;
    ((f32::from(t.hour % 12) + m) / 12.0, m)
}

/// One run of a face, laid out left to right.
enum Part {
    Text(String, TextStyle),
    Gap(f32),
    Ring(f32, Color),
    Dial(f32, f32, Color),
    Bars(usize, Color),
    Bolt,
    Rule,
    /// Two small lines, one over the other.
    Lines(String, String),
    Leaf(u8),
    Chip(String, TextStyle),
    /// Today, counted from Monday.
    Week(usize),
}

fn small() -> TextStyle {
    TextStyle::new(10.0).weight(Weight::Semibold).tabular()
}

fn layout(face: ClockFace, st: &AppState) -> Vec<Part> {
    let t = &st.local;
    let time = fmt_clock(t, st.settings.use_24h);
    let bold = TextStyle::headline().tabular().color(Color::white(1.0));
    let week = WEEKDAY_SHORT[t.weekday() as usize];
    let day = format!("{week} {}", t.day);
    let date = TextStyle::body().weight(Weight::Medium).tabular().color(SOFT);
    let mut v = match face {
        ClockFace::Plain => vec![Part::Text(time, bold)],
        ClockFace::Date => vec![
            Part::Text(day, date),
            Part::Gap(10.0),
            Part::Text(time, bold),
        ],
        ClockFace::Split => vec![Part::Text(day, date.color(Color::white(0.88))), Part::Gap(10.0), Part::Rule, Part::Gap(10.0), Part::Text(time, bold)],
        ClockFace::Stack => {
            let month = MONTH_SHORT[(t.month.clamp(1, 12) - 1) as usize];
            let lines = Part::Lines(week.to_uppercase(), format!("{} {}", t.day, month.to_uppercase()));
            vec![lines, Part::Gap(10.0), Part::Text(time, TextStyle::new(21.0).weight(Weight::Semibold).tabular().color(Color::white(1.0)))]
        }
        ClockFace::Leaf => vec![Part::Leaf(t.day), Part::Gap(7.0), Part::Text(week.into(), date), Part::Gap(10.0), Part::Text(time, bold)],
        ClockFace::Chip => vec![Part::Gap(4.0), Part::Text(day, date), Part::Gap(9.0), Part::Chip(time, bold)],
        ClockFace::Week => vec![Part::Week((t.weekday() as usize + 6) % 7), Part::Gap(10.0), Part::Text(time, bold)],
        ClockFace::Duo => {
            let (h, m, half) = parts(t, st.settings.use_24h);
            let big = TextStyle::new(21.0).tabular();
            let mut v = vec![
                Part::Text(h, big.weight(Weight::Bold).color(Color::white(1.0))),
                Part::Gap(5.0),
                Part::Text(m, big.weight(Weight::Regular).color(SOFT)),
            ];
            if !half.is_empty() {
                v.extend([Part::Gap(5.0), Part::Text(half.into(), TextStyle::caption().weight(Weight::Semibold).color(SOFT))]);
            }
            v
        }
        ClockFace::Ring => vec![Part::Ring(f32::from(t.minute) / 60.0, st.accent), Part::Gap(GAP), Part::Text(time, bold)],
        ClockFace::Dial => {
            let (h, m) = hands(t);
            let date = TextStyle::body().weight(Weight::Medium).tabular().color(Color::white(0.88));
            vec![Part::Dial(h, m, st.accent), Part::Gap(GAP + 1.0), Part::Text(fmt_date_short(t), date)]
        }
        ClockFace::Day => vec![Part::Text(time, bold), Part::Gap(GAP + 4.0), Part::Bars(t.hour as usize, st.accent)],
        ClockFace::Slim => vec![Part::Text(time, TextStyle::footnote().weight(Weight::Medium).tabular().color(Color::white(0.90)))],
    };
    match clock_badge(st) {
        Some(ClockBadge::Charging) => v.extend([Part::Gap(5.0), Part::Bolt]),
        Some(ClockBadge::Low(p)) => {
            let red = TextStyle::footnote().weight(Weight::Semibold).tabular().color(palette::RED);
            v.extend([Part::Gap(GAP), Part::Text(format!("{p}%"), red)]);
        }
        None => {}
    }
    v
}

fn width(ui: &mut Ui, p: &Part) -> f32 {
    match p {
        Part::Text(s, ts) => ui.c.measure(s, ts, 400.0).0,
        Part::Gap(w) => *w,
        Part::Ring(..) => 2.0 * RING_R + RING_LINE,
        Part::Dial(..) => 2.0 * DIAL_R,
        Part::Bars(..) => BAR_STEP * (HOURS as f32 - 1.0) + BAR_W,
        Part::Bolt => BOLT,
        Part::Rule => 1.0,
        Part::Lines(a, b) => ui.c.measure(a, &small(), 200.0).0.max(ui.c.measure(b, &small(), 200.0).0),
        Part::Leaf(_) => LEAF,
        Part::Chip(s, ts) => ui.c.measure(s, ts, 400.0).0 + 2.0 * CHIP_PAD,
        Part::Week(_) => WEEK_STEP * WEEK.len() as f32,
    }
}

/// Draw the chosen face; `false` = the plain clock, or no clock at all.
pub fn draw(ui: &mut Ui, st: &AppState, body: Rect) -> bool {
    let Some(face) = active(st) else { return false };
    let parts = layout(face, st);
    let widths: Vec<f32> = parts.iter().map(|p| width(ui, p)).collect();
    let total: f32 = widths.iter().sum();
    let cy = body.center().y;
    let px = ui.c.scale().max(0.1);
    let snap = |v: f32| (v * px).round() / px;
    let mut x = body.center().x - total / 2.0;
    for (p, w) in parts.iter().zip(widths) {
        match p {
            Part::Text(s, ts) => ui.c.text(s, Rect::new(x, body.y, w + 2.0, body.h), ts),
            Part::Gap(_) => {}
            Part::Ring(share, ink) => ui.c.ring(Point::new(x + w / 2.0, cy), RING_R, RING_LINE, *share, FAINT, *ink),
            Part::Dial(h, m, ink) => {
                let c = Point::new(x + w / 2.0, cy);
                let tip = |turn: f32, len: f32| {
                    let a = turn * std::f32::consts::TAU;
                    Point::new(c.x + len * a.sin(), c.y - len * a.cos())
                };
                ui.c.fill_circle(c, DIAL_R, Color::white(0.14));
                for q in 0..4 {
                    let turn = q as f32 / 4.0;
                    ui.c.line(tip(turn, DIAL_R - 2.2), tip(turn, DIAL_R - 1.4), SOFT, 1.0);
                }
                ui.c.line(c, tip(*m, DIAL_R - 3.0), *ink, 1.5);
                ui.c.line(c, tip(*h, DIAL_R - 5.2), Color::white(1.0), 2.0);
            }
            Part::Bars(now, ink) => {
                let bw = snap(BAR_W).max(1.0 / px);
                for i in 0..HOURS {
                    let (h, c) = match i.cmp(now) {
                        std::cmp::Ordering::Less => (7.0, SOFT),
                        std::cmp::Ordering::Equal => (14.0, *ink),
                        std::cmp::Ordering::Greater => (7.0, FAINT),
                    };
                    let r = Rect::new(snap(x + i as f32 * BAR_STEP), snap(cy - h / 2.0), bw, snap(h));
                    ui.c.fill_rrect(r, bw / 2.0, c);
                }
            }
            Part::Rule => ui.c.fill_rect(Rect::new(snap(x), snap(cy - RULE_H / 2.0), (1.0f32).max(1.0 / px), snap(RULE_H)), Color::white(0.28)),
            Part::Lines(a, b) => {
                ui.c.text(a, Rect::new(x, cy - 12.5, w + 2.0, 13.0), &small().color(Color::white(0.92)));
                ui.c.text(b, Rect::new(x, cy - 0.5, w + 2.0, 13.0), &small().color(SOFT));
            }
            Part::Leaf(day) => {
                // A calendar leaf: the number under a red band.
                let r = Rect::new(snap(x), snap(cy - LEAF / 2.0), LEAF, LEAF);
                ui.c.fill_rrect(r, 5.0, Color::white(0.18));
                ui.c.clip(Rect::new(r.x, r.y, r.w, LEAF_BAND));
                ui.c.fill_rrect(r, 5.0, palette::RED);
                ui.c.unclip();
                let n = TextStyle::footnote().weight(Weight::Bold).tabular().color(Color::white(1.0)).center();
                ui.c.text(&day.to_string(), Rect::new(r.x, r.y + LEAF_BAND, r.w, LEAF - LEAF_BAND), &n);
            }
            Part::Chip(s, ts) => {
                let r = Rect::new(x, cy - CHIP_H / 2.0, w, CHIP_H);
                ui.c.fill_rrect(r, CHIP_H / 2.0, FILL);
                ui.c.text(s, r, &ts.center());
            }
            Part::Week(today) => {
                for (i, d) in WEEK.iter().enumerate() {
                    let ink = match i.cmp(today) {
                        std::cmp::Ordering::Equal => Color::white(1.0),
                        _ => Color::white(0.40),
                    };
                    let r = Rect::new(x + i as f32 * WEEK_STEP, cy - 8.0, WEEK_STEP, 13.0);
                    ui.c.text(d, r, &small().color(ink).center());
                    if i == *today {
                        ui.c.fill_circle(Point::new(r.center().x, cy + 8.0), 1.5, palette::RED);
                    }
                }
            }
            Part::Bolt => ui.c.icon(Icon::Bolt, Rect::new(x, cy - BOLT / 2.0, BOLT, BOLT), palette::GREEN),
        }
        x += w;
    }
    // Hug what was just measured from the next frame on, on whole DIP pairs
    // so the centred body keeps crisp edges.
    let want = ((total + 2.0 * shape(face).2) / 2.0).ceil() * 2.0;
    if WIDTH.with(|w| w.replace(Some((face, want)))) != Some((face, want)) {
        ui.request_repaint();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use poni_core::settings::Settings;
    use poni_core::store::Store;

    fn at(hour: u8, minute: u8) -> LocalDateTime {
        let mut t = AppState::new(Settings::default(), Store::default()).local;
        (t.hour, t.minute) = (hour, minute);
        t
    }

    #[test]
    fn a_face_shows_only_where_the_clock_rests() {
        let mut st = AppState::new(Settings::default(), Store::default());
        st.settings.clock_face = ClockFace::Ring;
        for theme in [Theme::Classic, Theme::Glass, Theme::Pill] {
            st.settings.theme = theme;
            assert_eq!(active(&st), Some(ClockFace::Ring), "{theme:?}");
        }
        st.settings.theme = Theme::Diorama;
        assert_eq!(active(&st), None, "the picture is its own clock");
        st.settings.theme = Theme::Pill;
        st.settings.idle_style = IdleStyle::Status;
        assert_eq!(active(&st), None, "Pill's status bar");
        st.settings.theme = Theme::Glass;
        assert_eq!(active(&st), Some(ClockFace::Ring), "elsewhere Status is the clock");
        for look in [IdleStyle::Eyes, IdleStyle::Minimal, IdleStyle::Hidden] {
            st.settings.idle_style = look;
            assert_eq!(active(&st), None, "{look:?}");
        }
        st.settings.idle_style = IdleStyle::Clock;
        st.settings.clock_face = ClockFace::Plain;
        assert_eq!(geom(&st), None, "the plain clock keeps its own size");
    }

    #[test]
    fn the_time_in_parts_and_hands() {
        assert_eq!(parts(&at(4, 8), true), ("04".into(), "08".into(), ""));
        assert_eq!(parts(&at(0, 5), false), ("12".into(), "05".into(), "AM"));
        assert_eq!(parts(&at(12, 0), false), ("12".into(), "00".into(), "PM"));
        assert_eq!(parts(&at(15, 30), false), ("3".into(), "30".into(), "PM"));
        assert_eq!(hands(&at(3, 0)), (0.25, 0.0));
        assert_eq!(hands(&at(18, 30)), (6.5 / 12.0, 0.5));
    }
}
