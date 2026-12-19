//! The map: every directory a district in its own pigment, every file a rectangle whose area is its lines, drawn
//! at whatever level of detail the zoom affords, from pigment tiles down to syntax-coloured source text.
use crate::app::{Act, App, Panel};
use crate::draw::{
    self, MONO, MONO_BOLD, Txt, c, ca, fill, fill_f, frame, mono, rect, text, text_in, text_right,
    ui,
};
use crate::txt;
use crate::world::World;
use cv_core::color::{DEP_STEPS, Lod, Rgb, mix};
use cv_core::graph::Direction;
use cv_core::layout::{CHW, COL, COLCH, HEAD, LH, PADX, VNode};
use cv_core::model::{NONE, Node};
use cv_core::syntax::{Class, Source};
use pxui::Paint;
use pxui::geom::{Rect, Rgba};

/// Screen-space view of the world for one frame.
#[derive(Clone, Copy)]
struct Cam {
    x: f64,
    y: f64,
    z: f64,
    r: Rect,
}

impl Cam {
    fn sx(&self, wx: f64) -> f32 {
        self.r.x + ((wx - self.x) * self.z) as f32
    }
    fn sy(&self, wy: f64) -> f32 {
        self.r.y + ((wy - self.y) * self.z) as f32
    }
    fn rect(&self, x: f64, y: f64, w: f64, h: f64) -> Rect {
        rect(
            self.sx(x),
            self.sy(y),
            (w * self.z) as f32,
            (h * self.z) as f32,
        )
    }
    fn sees(&self, x: f64, y: f64, w: f64, h: f64) -> bool {
        x <= self.x + self.r.w as f64 / self.z
            && y <= self.y + self.r.h as f64 / self.z
            && x + w >= self.x
            && y + h >= self.y
    }
}

fn tile_color(app: &App, file: u32, pigment: Rgb, test: bool) -> (Rgb, bool) {
    let pal = &app.pal;
    match &app.rel {
        Some(rel) if rel.own[file as usize] => (mix(pal.bg, pigment, 0.9), true),
        Some(rel) => {
            let (o, i) = (
                rel.out[file as usize] as usize,
                rel.inn[file as usize] as usize,
            );
            if o > 0 && (i == 0 || o <= i) {
                (mix(pal.muted_tile, pal.out, DEP_STEPS[o.min(6)]), true)
            } else if i > 0 {
                (mix(pal.muted_tile, pal.inn, DEP_STEPS[i.min(6)]), true)
            } else {
                (pal.muted_tile, false)
            }
        }
        None => (mix(pal.bg, pigment, if test { 0.42 } else { 0.8 }), true),
    }
}

fn class_colors(app: &App, ink: Rgb, syntax: f32, alpha: f32) -> [Rgba; 7] {
    let p = &app.pal;
    let of = |v: Rgb| ca(mix(ink, v, syntax), alpha);
    [
        ca(ink, alpha),
        of(p.kw),
        of(p.string),
        of(p.num),
        of(p.ty),
        of(p.func),
        ca(mix(ink, p.comment, 0.35 + 0.65 * syntax), alpha),
    ]
}

/// One source line as glyphs on the grid, coloured by its syntax runs.
pub fn code_line(
    p: &mut Paint,
    src: &Source,
    line: u32,
    x: f32,
    y: f32,
    size: f32,
    advance: f32,
    max_cols: usize,
    colors: &[Rgba; 7],
) {
    let text = src.line(line);
    let base = src.line_start(line);
    let toks = src.toks(line);
    let (mut ti, mut col) = (0usize, 0usize);
    for (bi, ch) in text.char_indices() {
        if col >= max_cols {
            break;
        }
        match ch {
            '\t' => col = (col / 4 + 1) * 4,
            ' ' => col += 1,
            ch => {
                let off = base + bi as u32;
                while ti < toks.len() && toks[ti].end <= off {
                    ti += 1;
                }
                let class = if ti < toks.len() && toks[ti].start <= off {
                    toks[ti].class
                } else {
                    Class::Plain
                };
                p.icon(
                    (x + col as f32 * advance, y),
                    if class == Class::Keyword {
                        MONO_BOLD
                    } else {
                        MONO
                    },
                    size,
                    ch,
                    colors[class as usize],
                );
                col += 1;
            }
        }
    }
}

fn file_tile(app: &mut App, w: &World, p: &mut Paint, cam: &Cam, lod: &Lod, v: &VNode, file: u32) {
    let pal = app.pal;
    let f = &w.index.files[file as usize];
    let z = cam.z as f32;
    let lh = LH as f32 * z;
    let r = cam.rect(v.x, v.y, v.w, v.h);
    let pigment = pal.district(v.hue);
    let (tile, lit) = tile_color(app, file, pigment, f.test);
    let shapes = w.index.shapes_of(file);
    let rows = v.rows.max(1);
    let col_w = COL as f32 * z;
    let chw = CHW as f32 * z;
    let head = HEAD as f32 * z;
    let changed = app.change.as_ref().and_then(|c| c.file(file));

    if lod.far > 0.01 {
        let gap = (r.w * 0.12).min(1.0);
        fill_f(p, rect(r.x, r.y, r.w - gap, r.h - gap), ca(tile, lod.far));
        // density thumbnail: the shape of the text, a bar per two pixels
        if r.h >= 14.0 && col_w >= 5.0 && lit {
            let ink = ca(mix(tile, pal.text, 0.24), lod.far);
            let per_step = (2.0 / lh).max(1.0);
            let top = r.y + head;
            for col in 0..v.k {
                let x0 = r.x + (PADX as f32 + col as f32 * COL as f32) * z;
                if x0 > cam.r.x + cam.r.w || x0 + col_w < cam.r.x {
                    continue;
                }
                let first = (col * rows) as usize;
                let mut row = (((cam.r.y - top) / lh).max(0.0) / per_step).floor() * per_step;
                while (row as u32) < rows {
                    let y = top + row * lh;
                    if y > cam.r.y + cam.r.h {
                        break;
                    }
                    let i = first + row as usize;
                    if i >= shapes.len() {
                        break;
                    }
                    // the longest of the lines this step covers stands for them
                    let end = (i + per_step.ceil() as usize)
                        .min(shapes.len())
                        .min(first + rows as usize);
                    let mut best = shapes[i];
                    for s in &shapes[i..end] {
                        if s.len > best.len {
                            best = *s;
                        }
                    }
                    if best.len > 0 {
                        let len = (best.len as usize).min(COLCH) as f32;
                        fill_f(
                            p,
                            rect(
                                x0 + best.indent() as f32 * chw,
                                y,
                                (len * chw).max(1.0),
                                (per_step * lh * 0.55).max(1.0),
                            ),
                            ink,
                        );
                    }
                    row += per_step;
                }
            }
        }
        if let Some(cf) = changed {
            let color = if cf.status == cv_core::review::Status::Added {
                pal.add
            } else {
                pal.warn
            };
            frame(
                p,
                rect(r.x, r.y, (r.w - gap).max(2.0), (r.h - gap).max(2.0)),
                ca(color, lod.far),
                2.0,
            );
        } else if app
            .change
            .as_ref()
            .is_some_and(|c| c.ripple.binary_search(&file).is_ok())
        {
            p.dashed_rect(
                rect(r.x, r.y, r.w - gap, r.h - gap),
                pxui::Stroke::new(ca(pal.warn, lod.far)),
            );
        }
    }
    if lod.blocks <= 0.01 {
        return;
    }
    let a = lod.blocks;
    let paper = if app.rel.is_none() || lit {
        mix(pal.bg, tile, if app.rel.is_some() { 0.16 } else { 0.07 })
    } else {
        mix(pal.bg, pal.muted_tile, 0.6)
    };
    let ink = if lit {
        pal.text
    } else {
        mix(pal.bg, pal.text, 0.45)
    };
    fill_f(p, rect(r.x, r.y, r.w - 1.0, r.h - 1.0), ca(paper, a));
    fill_f(
        p,
        rect(r.x, r.y, r.w - 1.0, head.min(r.h)),
        ca(mix(paper, if lit { tile } else { pal.muted_tile }, 0.55), a),
    );
    if head >= 9.0 {
        let size = (head * 0.36).clamp(8.0, 13.0);
        let ty = r.y + (head - size * 1.3) / 2.0;
        let name_w = text_in(
            p,
            r.x + (PADX as f32 * z).max(4.0),
            ty,
            r.w - 10.0,
            ui(size, 600),
            ca(ink, a),
            &f.name,
        );
        if r.w - name_w > 150.0 && head >= 12.0 {
            let mut t = Txt::new();
            draw::count(&mut t, f.lines as u64);
            let _ =
                std::fmt::Write::write_str(&mut t, if f.test { " lines · test" } else { " lines" });
            text_right(
                p,
                r.x,
                ty,
                r.w - (PADX as f32 * z).max(6.0),
                ui(size * 0.9, 400),
                ca(pal.dim, a),
                t.as_str(),
            );
        }
    }
    if lh < 1.0 {
        return;
    }
    // the visible part of the text grid
    let top = v.y + HEAD;
    let r0 = (((cam.y - top) / LH).floor().max(0.0) as u32).min(rows);
    let r1 = ((((cam.y + cam.r.h as f64 / cam.z) - top) / LH)
        .ceil()
        .max(0.0) as u32)
        .min(rows);
    let c0 = (((cam.x - v.x - PADX) / COL).floor().max(0.0) as u32).min(v.k);
    let c1 = ((((cam.x + cam.r.w as f64 / cam.z) - v.x - PADX) / COL)
        .ceil()
        .max(0.0) as u32)
        .min(v.k);
    if r0 >= r1 || c0 >= c1 {
        return;
    }
    let (line0, line1) = (c0 * rows + r0 + 1, ((c1 - 1) * rows + r1).min(f.lines));

    // symbol blocks
    let deep = lh > 3.2;
    let sel_sym = match app.sel {
        Some(Node::Sym(s)) => s,
        _ => NONE,
    };
    // where the last block name was set (its left edge and its bottom), so a nested name never lands on its parent's
    let mut named = (f32::MIN, f32::MIN);
    for s in w.index.file_syms(file) {
        let sym = &w.index.syms[s as usize];
        if sym.b < line0 || sym.a > line1 || sym.depth > deep as u8 {
            continue;
        }
        let selected = s == sel_sym;
        let related = app
            .rel
            .as_ref()
            .filter(|rel| rel.sym_level)
            .map(|rel| (rel.sym_out.contains(&s), rel.sym_in.contains(&s)));
        let touched = app
            .change
            .as_ref()
            .is_some_and(|ch| ch.touches(Node::Sym(s)));
        let (tint, strength) = if selected {
            (pal.accent, 0.16)
        } else if let Some((true, _)) = related {
            (pal.out, 0.2)
        } else if let Some((_, true)) = related {
            (pal.inn, 0.2)
        } else {
            (
                if lit { pigment } else { pal.muted_tile },
                if sym.depth == 0 { 0.2 } else { 0.12 },
            )
        };
        let mut first = true;
        w.view.segments(v, sym.a, sym.b, |seg| {
            if !cam.sees(seg.x, seg.y, seg.w, seg.h) {
                first = false;
                return;
            }
            let b = cam.rect(seg.x - 6.0, seg.y, seg.w + 6.0, seg.h);
            // strong enough to read as a block from afar, faint once the text itself is the subject
            fill_f(
                p,
                rect(b.x, b.y, b.w, (b.h - 1.0).max(1.0)),
                ca(mix(paper, tint, strength * (2.0 - 1.45 * lod.text)), a),
            );
            if sym.kind.callable() || selected {
                fill_f(
                    p,
                    rect(b.x, b.y, (2.0 * z).clamp(1.0, 3.0), (b.h - 1.0).max(1.0)),
                    ca(if touched { pal.warn } else { tint }, a),
                );
            }
            if selected {
                frame(p, b, ca(pal.accent, a), 1.0);
            }
            // the name on the block, until the text itself can be read
            let fade = a * (1.0 - lod.text);
            let size = (lh * 2.4).clamp(8.0, 11.5).min(b.h - 1.0);
            let clear = (b.x - named.0).abs() > 1.0 || b.y >= named.1;
            if first && fade > 0.02 && b.h >= 9.0 && b.w > 40.0 && clear {
                named = (b.x, b.y + size * 1.3);
                text_in(
                    p,
                    b.x + 6.0,
                    b.y + 1.0,
                    b.w - 10.0,
                    mono(size, 600),
                    ca(mix(ink, tint, 0.25), fade),
                    sym.short(),
                );
            }
            first = false;
        });
    }

    // changed lines of a review
    if let Some(cf) = changed {
        for run in &cf.added {
            if run.b < line0 || run.a > line1 {
                continue;
            }
            w.view.segments(v, run.a, run.b, |seg| {
                let b = cam.rect(seg.x - 6.0, seg.y, seg.w + 6.0, seg.h);
                fill_f(p, b, ca(pal.add, 0.2 * a));
                fill_f(
                    p,
                    rect(b.x, b.y, (3.0 * z).clamp(1.5, 3.0), b.h),
                    ca(pal.add, a),
                );
            });
        }
        for gone in &cf.removed {
            if gone.line < line0 || gone.line > line1 {
                continue;
            }
            let (x, y) = w.view.line_pos(v, gone.line);
            fill_f(
                p,
                rect(cam.sx(x - 6.0), cam.sy(y) - 1.0, col_w - 16.0 * z, 2.0),
                ca(pal.del, a),
            );
        }
    }

    // lines: bars, then text
    if lod.text > 0.01 && !app.sources.contains_key(&file) {
        app.want_source(file);
    }
    let source = if lod.text > 0.01 {
        app.sources.get(&file)
    } else {
        None
    };
    let bars = if source.is_some() {
        lod.bars
    } else {
        lod.blocks
    };
    let bar_ink = ca(ink, 0.26 * bars * a);
    let bar_comment = ca(pal.comment, 0.5 * bars * a);
    let size = ((12.5 * z) * 2.0).round() / 2.0;
    let colors = class_colors(app, ink, lod.syntax, lod.text * a);
    let glyph_y = (lh - size * 1.28) / 2.0;
    for col in c0..c1 {
        let x = cam.sx(v.x + PADX + col as f64 * COL);
        for row in r0..r1 {
            let i = (col * rows + row) as usize;
            if i >= shapes.len() {
                break;
            }
            let shape = shapes[i];
            if shape.len == 0 {
                continue;
            }
            let y = cam.sy(top + row as f64 * LH);
            if bars > 0.01 {
                let len =
                    (shape.len as usize).min(COLCH.saturating_sub(shape.indent() as usize)) as f32;
                fill_f(
                    p,
                    rect(
                        x + shape.indent() as f32 * chw,
                        y + lh * 0.22,
                        len * chw,
                        (lh * 0.56).max(1.0),
                    ),
                    if shape.is_comment() {
                        bar_comment
                    } else {
                        bar_ink
                    },
                );
            }
            if let Some(src) = source {
                code_line(
                    p,
                    src,
                    i as u32 + 1,
                    x,
                    y + glyph_y,
                    size,
                    chw,
                    COLCH,
                    &colors,
                );
            }
        }
        // the symbol that began above the top edge stays named there
        if lod.sticky > 0.05
            && r0 > 0
            && let Some(s) = w.index.sym_at_line(file, col * rows + r0 + 1)
        {
            let top_sym = w.index.top_of(s);
            let sym = &w.index.syms[top_sym as usize];
            if sym.a < col * rows + r0 + 1 {
                let y = cam.r.y;
                fill(
                    p,
                    rect(x - 6.0 * z, y, col_w - 16.0 * z, lh + 3.0),
                    ca(mix(paper, pigment, 0.3), lod.sticky),
                );
                text_in(
                    p,
                    x,
                    y + (lh + 3.0 - size * 1.28) / 2.0,
                    col_w - 30.0 * z,
                    mono(size, 600),
                    ca(ink, lod.sticky),
                    sym.short(),
                );
            }
        }
    }
    // notes left on this file
    for note in app.notes.of_path(&f.path) {
        let (x, y) = if note.line == 0 {
            (v.x + v.w - 14.0, v.y + 6.0)
        } else {
            w.view.line_pos(v, note.line)
        };
        let m = (lh * 0.7).clamp(4.0, 9.0);
        fill(
            p,
            rect(
                cam.sx(x) - m - 2.0,
                cam.sy(y) + (lh - m).max(0.0) / 2.0,
                m,
                m,
            ),
            ca(pal.accent, a),
        );
    }
    // touched while the window is open: a square in the corner, solid when an agent's tool call named the file,
    // hollow when it only changed on disk
    if let Some(&mark) = app.marks.get(&file)
        && r.w >= 12.0
        && r.h >= 12.0
    {
        let m = (r.w * 0.16).clamp(5.0, 11.0);
        let at = rect(r.x + r.w - m - 3.0, r.y + 3.0, m, m);
        if mark == 2 {
            fill(p, at, c(pal.warn));
        } else {
            draw::frame(p, at, c(pal.warn), 1.5);
        }
    }
}

fn chip(app: &mut App, p: &mut Paint, x: f32, y: f32, label: &str, on: bool, act: Act) -> f32 {
    let pal = app.pal;
    let w = text(
        p,
        x + 7.0,
        y + 4.0,
        ui(12.0, if on { 600 } else { 500 }),
        c(if on { pal.text } else { pal.dim }),
        label,
    ) + 14.0;
    let r = rect(x, y, w, 23.0);
    if on {
        fill(p, rect(x, y + 22.0, w, 1.5), c(pal.accent));
    }
    app.hit(r, act);
    w
}

pub fn paint(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    let Some(world) = app.world.clone() else {
        let msg = app.failed.as_deref().unwrap_or(app.stage);
        draw::text_center(
            p,
            r.x,
            r.y + r.h / 2.0 - 10.0,
            r.w,
            ui(14.0, 500),
            c(pal.dim),
            msg,
        );
        return;
    };
    if !app.fitted && r.w > 10.0 {
        app.fit(false);
        app.fitted = true;
    }
    paint_world(app, &world, p, r);
}

fn paint_world(app: &mut App, w: &World, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let cam = Cam {
        x: app.cam.x,
        y: app.cam.y,
        z: app.cam.z,
        r,
    };
    let z = cam.z as f32;
    let lod = Lod::at(LH as f32 * z);

    // districts under their files
    for (i, v) in w.view.nodes.iter().enumerate() {
        if i == 0 || !v.is_dir() || !cam.sees(v.x, v.y, v.w, v.h) {
            continue;
        }
        let b = cam.rect(v.x, v.y, v.w, v.h);
        if b.w < 2.0 || b.h < 2.0 {
            continue;
        }
        let pigment = pal.district(v.hue);
        if lod.far > 0.01 && app.rel.is_none() {
            fill_f(p, b, ca(pigment, 0.1 * lod.far));
        }
        if lod.blocks > 0.01 {
            fill_f(p, b, ca(mix(pal.bg, pigment, 0.05), lod.blocks));
            frame(p, b, ca(mix(pal.line2, pigment, 0.3), lod.blocks), 1.0);
        }
    }
    for v in w.view.nodes.iter() {
        if let Node::File(f) = v.node
            && cam.sees(v.x, v.y, v.w, v.h)
            && v.w * cam.z >= 0.6
        {
            file_tile(app, w, p, &cam, &lod, v, f);
        }
    }
    // district names: in the header when there is one, else laid over the district where they fit without colliding
    let mut placed = [rect(0.0, 0.0, 0.0, 0.0); 80];
    let mut n_placed = 0usize;
    for (i, v) in w.view.nodes.iter().enumerate() {
        if i == 0 || !v.is_dir() || !cam.sees(v.x, v.y, v.w, v.h) {
            continue;
        }
        let b = cam.rect(v.x, v.y, v.w, v.h);
        let head = v.head as f32 * z;
        let pigment = pal.district(v.hue);
        let dim = app.rel.is_some()
            && !w.view.files_under(i as u32).iter().any(|f| {
                app.rel
                    .as_ref()
                    .is_some_and(|rel| rel.lit(*f) || rel.own[*f as usize])
            });
        let ink = if dim {
            pal.faint
        } else {
            mix(pal.text, pigment, 0.18)
        };
        if head >= 13.0 {
            let size = (head * 0.44).clamp(10.0, 15.0);
            let x = b.x.max(r.x) + 6.0;
            let used = text_in(
                p,
                x,
                b.y + (head - size * 1.3) / 2.0,
                b.x + b.w - x - 8.0,
                ui(size, 700),
                c(ink),
                &v.name,
            );
            if b.x + b.w - x - used > 170.0 {
                let mut t = Txt::new();
                let _ = std::fmt::Write::write_fmt(&mut t, format_args!("{} files · ", v.files));
                draw::count(&mut t, v.lines);
                let _ = std::fmt::Write::write_str(&mut t, " lines");
                text(
                    p,
                    x + used + 10.0,
                    b.y + (head - size * 1.3) / 2.0 + size * 0.12,
                    ui(size * 0.82, 400),
                    c(pal.dim),
                    t.as_str(),
                );
            }
            continue;
        }
        if b.w < 44.0 || b.h < 15.0 || n_placed >= placed.len() {
            continue;
        }
        let size = if v.depth <= 1 { 13.0 } else { 11.0 };
        let want = (v.name.chars().count() as f32 * size * 0.58 + 6.0).min(b.w - 6.0);
        let spot = rect(b.x.max(r.x) + 4.0, b.y.max(r.y) + 3.0, want, size * 1.35);
        if spot.x + spot.w > b.x + b.w || spot.y + spot.h > b.y + b.h {
            continue;
        }
        let clash = placed[..n_placed].iter().any(|o| {
            spot.x < o.x + o.w + 4.0
                && o.x < spot.x + spot.w + 4.0
                && spot.y < o.y + o.h + 1.0
                && o.y < spot.y + spot.h + 1.0
        });
        if clash {
            continue;
        }
        placed[n_placed] = spot;
        n_placed += 1;
        fill(
            p,
            rect(spot.x - 2.0, spot.y, spot.w + 2.0, spot.h),
            ca(pal.bg, 0.78),
        );
        text_in(
            p,
            spot.x,
            spot.y,
            spot.w,
            ui(size, if v.depth <= 1 { 700 } else { 600 }),
            c(ink),
            &v.name,
        );
    }

    // selection and hover
    if let Some(sel) = app.sel
        && let Some((b, _)) = w.view.box_of(&w.index, sel)
    {
        let mut s = cam.rect(b.x, b.y, b.w, b.h);
        if s.w < 8.0 || s.h < 8.0 {
            s = rect(s.x + s.w / 2.0 - 5.0, s.y + s.h / 2.0 - 5.0, 10.0, 10.0);
        }
        frame(
            p,
            rect(s.x - 2.0, s.y - 2.0, s.w + 4.0, s.h + 4.0),
            c(pal.accent),
            2.0,
        );
    }
    if let Some((node, line)) = app.hover {
        if Some(node) != app.sel
            && let Some((b, _)) = w.view.box_of(&w.index, node)
        {
            frame(p, cam.rect(b.x, b.y, b.w, b.h), ca(pal.text, 0.55), 1.0);
        }
        // what is under the pointer, named, while the text is too small to read
        if lod.text < 0.5 {
            let name = w.index.label(node);
            let t = match node {
                Node::Sym(s) => txt!(
                    "{}  {}:{}",
                    name,
                    w.index.files[w.index.syms[s as usize].file as usize].path,
                    if line > 0 {
                        line
                    } else {
                        w.index.syms[s as usize].a
                    }
                ),
                Node::File(f) => txt!("{}", w.index.files[f as usize].path),
                Node::Dir(d) => txt!("{}/", w.index.dirs[d as usize].path),
            };
            let tw = (t.as_str().chars().count() as f32 * 6.9 + 16.0).min(r.w - 20.0);
            let (x, y) = (
                (app.pointer.0 + 14.0).min(r.x + r.w - tw - 6.0),
                (app.pointer.1 + 18.0).min(r.y + r.h - 28.0),
            );
            fill(p, rect(x, y, tw, 22.0), c(pal.text));
            text_in(
                p,
                x + 8.0,
                y + 4.0,
                tw - 12.0,
                ui(11.5, 500),
                c(pal.bg),
                t.as_str(),
            );
        }
    }

    // what the tints mean, and how far they reach
    if let (Some(rel), Some(_)) = (&app.rel, app.sel) {
        let (out_files, in_files) = (rel.out_files, rel.in_files);
        let (depth, dir) = (app.dep_depth, app.dep_dir);
        let (x0, y) = (r.x + 12.0, r.y + 10.0);
        // measured as it is drawn; the ground behind it uses the last measure. A narrow map breaks it into two rows.
        let two_rows = r.w < 540.0;
        // narrower still, the depth chips take a row of their own
        let three_rows = r.w < 372.0;
        let ground = rect(
            x0 - 6.0,
            y - 4.0,
            app.legend_w.min(r.w - 12.0),
            if three_rows {
                87.0
            } else if two_rows {
                59.0
            } else {
                31.0
            },
        );
        fill(p, ground, ca(pal.bg, 0.92));
        app.hit(ground, Act::Block);
        let mut widest = 0.0f32;
        let mut x = x0;
        fill(p, rect(x, y + 7.0, 9.0, 9.0), c(pal.out));
        x += 14.0;
        x += text(
            p,
            x,
            y + 4.0,
            ui(12.0, 500),
            c(pal.text),
            txt!("uses {out_files}").as_str(),
        ) + 12.0;
        fill(p, rect(x, y + 7.0, 9.0, 9.0), c(pal.inn));
        x += 14.0;
        x += text(
            p,
            x,
            y + 4.0,
            ui(12.0, 500),
            c(pal.text),
            txt!("used by {in_files}").as_str(),
        ) + 16.0;
        let mut y = y;
        if two_rows {
            widest = x - x0;
            x = x0 - 4.0;
            y += 28.0;
        }
        for (label, d) in [
            ("both", Direction::Both),
            ("uses", Direction::Out),
            ("used by", Direction::In),
        ] {
            x += chip(app, p, x, y, label, dir == d, Act::DepDir(d));
        }
        x += 10.0;
        if three_rows {
            widest = widest.max(x - x0);
            x = x0;
            y += 28.0;
        }
        x += text(p, x, y + 4.0, ui(12.0, 400), c(pal.dim), "depth") + 4.0;
        for d in 1..=6u8 {
            x += chip(
                app,
                p,
                x,
                y,
                txt!("{d}").as_str(),
                depth == d,
                Act::DepDepth(d),
            );
        }
        let measured = widest.max(x - x0) + 10.0;
        if (measured - app.legend_w).abs() > 0.5 {
            app.legend_w = measured;
            app.dirty = true;
        }
    }

    // locator: where the view is within the whole
    let root = w.view.root_box();
    let seen = (r.w as f64 / cam.z) * (r.h as f64 / cam.z) / (root.w * root.h).max(1.0);
    if seen < 0.5 && r.w > 320.0 && r.h > 260.0 {
        let lw = 132.0f32;
        let lh = (lw as f64 * root.h / root.w.max(1.0)).clamp(30.0, 150.0) as f32;
        let (lx, ly) = (r.x + r.w - lw - 12.0, r.y + r.h - lh - 12.0);
        let k = (lw as f64 / root.w).min(lh as f64 / root.h);
        fill(
            p,
            rect(lx - 3.0, ly - 3.0, lw + 6.0, lh + 6.0),
            ca(pal.bg, 0.94),
        );
        frame(
            p,
            rect(lx - 3.0, ly - 3.0, lw + 6.0, lh + 6.0),
            c(pal.line2),
            1.0,
        );
        for &child in &w.view.root().children {
            let v = &w.view.nodes[child as usize];
            fill(
                p,
                rect(
                    lx + ((v.x - root.x) * k) as f32,
                    ly + ((v.y - root.y) * k) as f32,
                    (v.w * k) as f32 - 0.5,
                    (v.h * k) as f32 - 0.5,
                ),
                ca(pal.district(v.hue), 0.55),
            );
        }
        let vx = lx + ((cam.x - root.x) * k) as f32;
        let vy = ly + ((cam.y - root.y) * k) as f32;
        let (vw, vh) = (
            (r.w as f64 / cam.z * k) as f32,
            (r.h as f64 / cam.z * k) as f32,
        );
        let (cx0, cy0) = (vx.clamp(lx, lx + lw), vy.clamp(ly, ly + lh));
        let (cx1, cy1) = ((vx + vw).clamp(lx, lx + lw), (vy + vh).clamp(ly, ly + lh));
        frame(
            p,
            rect(
                cx0 - 1.0,
                cy0 - 1.0,
                (cx1 - cx0).max(3.0) + 2.0,
                (cy1 - cy0).max(3.0) + 2.0,
            ),
            c(pal.accent),
            1.5,
        );
        app.hit(rect(lx - 3.0, ly - 3.0, lw + 6.0, lh + 6.0), Act::Fit);
    }
    if app.comment_mode {
        let t = "comment: click a line, a function, a file or a place";
        fill(
            p,
            rect(r.x + r.w / 2.0 - 190.0, r.y + r.h - 40.0, 380.0, 26.0),
            c(pal.accent),
        );
        draw::text_center(
            p,
            r.x + r.w / 2.0 - 190.0,
            r.y + r.h - 35.0,
            380.0,
            ui(12.0, 600),
            c(pal.bg),
            t,
        );
    }
    let _ = Panel::Map;
}
