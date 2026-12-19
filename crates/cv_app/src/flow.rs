use crate::app::App;
use pxui::geom::Rect;
use pxui::Paint;
pub const LIST_W: f32 = 230.0;
pub fn paint(app: &mut App, p: &mut Paint, r: Rect) { crate::draw::fill(p, r, crate::draw::c(app.pal.bg)); }
