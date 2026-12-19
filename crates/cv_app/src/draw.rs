//! Drawing helpers over the pxui canvas: palette colours, shaped interface text, grid-placed code glyphs,
//! and a small fixed string for formatting numbers without touching the heap.
use cv_core::color::Rgb;
use pxui::geom::{Rect, Rgba};
use pxui::{Fill, Label, Paint, Point, Stroke, TextAlign, TextSpan};
use std::fmt::Write;

/// Font slots, in the order the files are handed to pxui.
pub const UI: u16 = 0;
pub const MONO: u16 = 4;
pub const MONO_MEDIUM: u16 = 5;
pub const MONO_BOLD: u16 = 6;
/// Advance of the monospace face per unit of font size.
pub const MONO_ADVANCE: f32 = 0.6;

pub fn c(v: Rgb) -> Rgba {
    Rgba::rgb(v.0, v.1, v.2)
}

pub fn ca(v: Rgb, alpha: f32) -> Rgba {
    Rgba::rgba(v.0, v.1, v.2, (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

pub fn inside(r: Rect, p: (f32, f32)) -> bool {
    p.0 >= r.x && p.0 < r.x + r.w && p.1 >= r.y && p.1 < r.y + r.h
}

pub fn fill(p: &mut Paint, r: Rect, color: Rgba) {
    if r.w > 0.0 && r.h > 0.0 {
        p.fill(r, Fill::new(color));
    }
}

/// A fill that keeps fractional edges: for map geometry that must move smoothly while zooming.
pub fn fill_f(p: &mut Paint, r: Rect, color: Rgba) {
    if r.w > 0.0 && r.h > 0.0 {
        p.fill(r, Fill::new(color).fractional());
    }
}

pub fn frame(p: &mut Paint, r: Rect, color: Rgba, width: f32) {
    if r.w > 0.0 && r.h > 0.0 {
        p.frame(r, Stroke::new(color).width(width));
    }
}

pub fn hline(p: &mut Paint, x: f32, y: f32, w: f32, color: Rgba) {
    fill(p, rect(x, y, w, 1.0), color);
}

pub fn vline(p: &mut Paint, x: f32, y: f32, h: f32, color: Rgba) {
    fill(p, rect(x, y, 1.0, h), color);
}

/// How interface text is set: size, weight, face.
#[derive(Clone, Copy)]
pub struct Type {
    pub size: f32,
    pub weight: u16,
    pub font: u16,
}

pub const fn ui(size: f32, weight: u16) -> Type {
    Type { size, weight, font: UI }
}

pub const fn mono(size: f32, weight: u16) -> Type {
    Type { size, weight, font: MONO }
}

fn label(t: Type) -> Label {
    Label::BODY.font(t.font).size(t.size).weight(t.weight)
}

/// Shaped text in any colour; returns its width. 'y' is the top of the line box.
pub fn text(p: &mut Paint, x: f32, y: f32, t: Type, color: Rgba, s: &str) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let span = [TextSpan::new(0, s.len() as u32).color(color)];
    match p.text_spans(Point::new(x, y), label(t), 0.0, s, &span) {
        Ok(m) => m.width,
        Err(_) => 0.0,
    }
}

/// Text cut with an ellipsis to a width; returns the width used.
pub fn text_in(p: &mut Paint, x: f32, y: f32, w: f32, t: Type, color: Rgba, s: &str) -> f32 {
    if s.is_empty() || w < 4.0 {
        return 0.0;
    }
    let span = [TextSpan::new(0, s.len() as u32).color(color)];
    match p.text_spans(Point::new(x, y), label(t).ellipsis(), w, s, &span) {
        Ok(m) => m.width.min(w),
        Err(_) => 0.0,
    }
}

/// Text ending at the right edge of a box of width 'w'.
pub fn text_right(p: &mut Paint, x: f32, y: f32, w: f32, t: Type, color: Rgba, s: &str) {
    if s.is_empty() || w < 4.0 {
        return;
    }
    let span = [TextSpan::new(0, s.len() as u32).color(color)];
    let _ = p.text_spans(Point::new(x, y), label(t).align(TextAlign::End).ellipsis(), w, s, &span);
}

pub fn text_center(p: &mut Paint, x: f32, y: f32, w: f32, t: Type, color: Rgba, s: &str) {
    if s.is_empty() || w < 4.0 {
        return;
    }
    let span = [TextSpan::new(0, s.len() as u32).color(color)];
    let _ = p.text_spans(Point::new(x, y), label(t).align(TextAlign::Center).ellipsis(), w, s, &span);
}

/// Width of monospace text at a size: the face has one advance, so no shaping is needed to know it.
pub fn mono_width(size: f32, s: &str) -> f32 {
    s.chars().count() as f32 * size * MONO_ADVANCE
}

/// Code glyphs on a fixed grid, one draw per glyph, no shaping: what the map and the source panel use
/// for thousands of lines a frame. Tabs advance to the next multiple of four columns.
pub fn glyphs(p: &mut Paint, x: f32, y: f32, font: u16, size: f32, advance: f32, max_cols: usize, color: Rgba, s: &str) -> usize {
    let mut col = 0usize;
    for ch in s.chars() {
        if col >= max_cols {
            break;
        }
        match ch {
            '\t' => col = (col / 4 + 1) * 4,
            ' ' => col += 1,
            ch => {
                p.icon((x + col as f32 * advance, y), font, size, ch, color);
                col += 1;
            }
        }
    }
    col
}

/// A string on the stack, for labels built from numbers every frame.
pub struct Txt {
    len: usize,
    buf: [u8; 240],
}

impl Txt {
    pub const fn new() -> Txt {
        Txt { len: 0, buf: [0; 240] }
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl Write for Txt {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let room = self.buf.len() - self.len;
        let mut n = s.len().min(room);
        while n > 0 && !s.is_char_boundary(n) {
            n -= 1;
        }
        self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        Ok(())
    }
}

/// Formats into a stack string: txt!("{} files", n).as_str()
#[macro_export]
macro_rules! txt {
    ($($arg:tt)*) => {{
        let mut t = $crate::draw::Txt::new();
        let _ = std::fmt::Write::write_fmt(&mut t, format_args!($($arg)*));
        t
    }};
}

/// 12345 -> "12.3k": written without allocating.
pub fn count(t: &mut Txt, n: u64) {
    let _ = if n >= 1_000_000 {
        write!(t, "{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        write!(t, "{:.0}k", n as f64 / 1e3)
    } else if n >= 1000 {
        write!(t, "{:.1}k", n as f64 / 1e3)
    } else {
        write!(t, "{n}")
    };
}
