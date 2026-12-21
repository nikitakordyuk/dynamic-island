//! The app's own mark: a dark rounded tile with a lilac island on it, drawn
//! wherever the app shows its icon (Settings, the Settings window).

use crate::gfx::Canvas;
use poni_core::geom::{Color, Point, Rect};

/// The island's lilac on the icon.
const LILAC: Color = Color::hex(0xD6CCFC);
/// The tile behind it.
const TILE: Color = Color::hex(0x14111D);

/// The app's icon, `size` DIPs square, centred on `center`.
pub fn app_icon(c: &mut Canvas, center: Point, size: f32) {
    let tile = Rect::from_center(center, size, size);
    c.fill_rrect(tile, size * 0.225, TILE);
    let pill = Rect::from_center(Point::new(center.x, center.y - size * 0.14), size * 0.62, size * 0.2);
    c.fill_rrect(pill, pill.h / 2.0, LILAC);
}
