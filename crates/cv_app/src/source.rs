use crate::app::App;
use pxui::geom::Rect;
use pxui::Paint;
pub fn line_at(_app: &App, _y: f32) -> Option<u32> { None }
pub fn byte_at(_app: &App, _file: u32, _line: u32, _x: f32) -> Option<u32> { None }
pub fn paint(app: &mut App, p: &mut Paint, r: Rect) { crate::draw::fill(p, r, crate::draw::c(app.pal.bg)); }
