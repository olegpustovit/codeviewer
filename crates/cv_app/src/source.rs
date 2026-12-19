//! The source panel: the whole file, syntax-coloured, the selected symbol tinted in place; a header with the
//! path, signature, doc line and who calls it; notes and a review's removed lines shown between the lines.
use crate::app::{Act, App};
use crate::draw::{self, MONO, Txt, c, ca, fill, mono, rect, text, text_in, ui};
use crate::map::code_line;
use crate::txt;
use crate::world::World;
use cv_core::color::mix;
use cv_core::model::{NONE, Node};
use pxui::Paint;
use pxui::geom::Rect;
use std::fmt::Write;

const SIZE: f32 = 13.0;
const LINE: f32 = 21.0;
const ADVANCE: f32 = SIZE * 0.6;
const NUMBERS: f32 = 52.0;
const HEADER: f32 = 104.0;

/// A row between source lines: a note, or a line the change removed.
#[derive(Clone, Copy)]
pub struct Insert {
    /// The row sits before this line.
    pub before: u32,
    pub note: u64,
    /// For a removed line: its index in the change's removed text.
    pub removed: u32,
}

/// Fills app.src_inserts for the current file: removed lines before their place, notes after their line.
fn inserts(app: &mut App, w: &World, file: u32) {
    let mut out = std::mem::take(&mut app.src_inserts);
    out.clear();
    if let Some(cf) = app.change.as_ref().and_then(|ch| ch.file(file)) {
        for gone in &cf.removed {
            out.extend((gone.text0..gone.text1).map(|t| Insert {
                before: gone.line,
                note: 0,
                removed: t,
            }));
        }
    }
    for note in app.notes.of_path(&w.index.files[file as usize].path) {
        if note.line > 0 {
            out.push(Insert {
                before: note.line + 1,
                note: note.id,
                removed: NONE,
            });
        }
    }
    out.sort_by_key(|i| (i.before, i.note));
    app.src_inserts = out;
}

fn row_of(app: &App, line: u32) -> u32 {
    line - 1 + app.src_inserts.partition_point(|i| i.before <= line) as u32
}

/// The line under a window y, or None on a row that is not a source line.
pub fn line_at(app: &App, y: f32) -> Option<u32> {
    let k = ((y - app.src_body.y + app.src_scroll) / LINE).floor();
    if k < 0.0 {
        return None;
    }
    let k = k as u32;
    let (mut line, mut row) = (1u32, 0u32);
    for ins in &app.src_inserts {
        let gap = ins.before.saturating_sub(line);
        if k < row + gap {
            return Some(line + (k - row));
        }
        row += gap;
        if k == row {
            return None;
        }
        row += 1;
        line = line.max(ins.before);
    }
    Some(line + (k - row))
}

/// The byte offset within a line under a window x: the grid column, walked through tabs.
pub fn byte_at(app: &App, file: u32, line: u32, x: f32) -> Option<u32> {
    let src = app.sources.get(&file)?;
    let col = ((x - app.src_body.x - NUMBERS) / ADVANCE).floor();
    if col < 0.0 {
        return None;
    }
    let (col, mut at) = (col as usize, 0usize);
    for (bi, ch) in src.line(line).char_indices() {
        let next = if ch == '\t' { (at / 4 + 1) * 4 } else { at + 1 };
        if col < next {
            return Some(bi as u32);
        }
        at = next;
    }
    None
}

fn names(
    app: &mut App,
    w: &World,
    p: &mut Paint,
    x: f32,
    y: f32,
    room: f32,
    label: &str,
    list: &[u32],
    color: cv_core::color::Rgb,
) {
    let pal = app.pal;
    let mut at = x + text(p, x, y, ui(12.0, 600), c(color), label) + 8.0;
    if list.is_empty() {
        text(p, at, y, ui(12.0, 400), c(pal.faint), "nothing");
        return;
    }
    for (i, &s) in list.iter().enumerate() {
        let name = w.index.syms[s as usize].short();
        let need = name.chars().count() as f32 * 7.3 + 14.0;
        // room is kept for the count of the ones that do not fit
        let avail = x + room - at - if i + 1 < list.len() { 40.0 } else { 0.0 };
        if i > 0 && need > avail {
            text(
                p,
                at,
                y,
                ui(12.0, 500),
                c(pal.dim),
                txt!("+{}", list.len() - i).as_str(),
            );
            return;
        }
        let used = text_in(
            p,
            at,
            y - 0.5,
            avail.max(0.0),
            mono(12.0, 500),
            c(pal.text),
            name,
        );
        app.hit(
            rect(at - 3.0, y - 3.0, used + 6.0, 22.0),
            Act::Select(Node::Sym(s)),
        );
        at += used + 12.0;
    }
}

fn header(app: &mut App, w: &World, p: &mut Paint, r: Rect, file: u32) {
    let pal = app.pal;
    fill(p, rect(r.x, r.y, r.w, HEADER), c(pal.bg));
    fill(p, rect(r.x, r.y + HEADER - 1.0, r.w, 1.0), c(pal.line2));
    let x0 = r.x + 16.0;
    let room = r.w - 32.0;
    // the path from the top folder to the symbol; every step selects it
    let sel = app
        .sel
        .filter(|n| w.index.file_of(*n) == Some(file))
        .unwrap_or(Node::File(file));
    let mut path = std::mem::take(&mut app.crumbs);
    w.view.path_of(&w.index, sel, &mut path);
    let mut x = x0;
    for (i, &node) in path.iter().enumerate().skip(1) {
        let last = i + 1 == path.len();
        let name = match node {
            Node::Sym(s) => w.index.syms[s as usize].short(),
            other => w.index.label(other),
        };
        if x - x0 > room - 30.0 {
            break;
        }
        let used = text_in(
            p,
            x,
            r.y + 12.0,
            (x0 + room - x).max(0.0),
            ui(12.5, if last { 700 } else { 500 }),
            c(if last { pal.text } else { pal.dim }),
            name,
        );
        app.hit(
            rect(x - 2.0, r.y + 8.0, used + 4.0, 24.0),
            Act::Select(node),
        );
        x += used;
        if !last {
            x += text(p, x + 5.0, r.y + 12.0, ui(12.5, 400), c(pal.faint), "/") + 10.0;
        }
    }
    app.crumbs = path;
    let f = &w.index.files[file as usize];
    match sel {
        Node::Sym(s) => {
            let sym = &w.index.syms[s as usize];
            text_in(
                p,
                x0,
                r.y + 35.0,
                room,
                mono(13.0, 600),
                c(pal.text),
                if sym.sig.is_empty() {
                    sym.name.as_str()
                } else {
                    sym.sig.as_str()
                },
            );
            let mut t = Txt::new();
            let _ = write!(t, "{} · lines {}–{}", sym.kind.name(), sym.a, sym.b);
            if sym.kind.callable() && sym.cx > 1 {
                let _ = write!(t, " · {} branches", sym.cx - 1);
            }
            let meta = text(p, x0, r.y + 57.0, ui(12.0, 500), c(pal.dim), t.as_str());
            text_in(
                p,
                x0 + meta + 12.0,
                r.y + 57.0,
                room - meta - 12.0,
                ui(12.0, 400),
                c(pal.dim),
                &sym.doc,
            );
            if sym.kind.callable() {
                let half = room / 2.0 - 8.0;
                names(
                    app,
                    w,
                    p,
                    x0,
                    r.y + 79.0,
                    half,
                    "← called by",
                    w.calls.callers(s),
                    pal.inn,
                );
                names(
                    app,
                    w,
                    p,
                    x0 + half + 16.0,
                    r.y + 79.0,
                    half,
                    "calls →",
                    w.calls.callees(s),
                    pal.out,
                );
            } else {
                let users = w.graph.sym_in.of(s);
                names(app, w, p, x0, r.y + 79.0, room, "used by", users, pal.inn);
            }
        }
        _ => {
            text_in(
                p,
                x0,
                r.y + 35.0,
                room,
                mono(13.0, 600),
                c(pal.text),
                &f.path,
            );
            let mut t = Txt::new();
            draw::count(&mut t, f.lines as u64);
            let _ = write!(
                t,
                " lines · {} · {} symbols",
                f.lang.name(),
                f.sym1 - f.sym0
            );
            if !f.outlined && f.lang != cv_core::model::Lang::Other {
                let _ = t.write_str(" · not parsed");
            }
            text_in(
                p,
                x0,
                r.y + 57.0,
                room,
                ui(12.0, 500),
                c(pal.dim),
                t.as_str(),
            );
            let mut t = Txt::new();
            if f.churn > 0 {
                let _ = write!(
                    t,
                    "changed in {} commits, {} in the last 90 days",
                    f.churn, f.recent
                );
            } else if app.history_ready {
                let _ = t.write_str("no history");
            }
            let used = text_in(
                p,
                x0,
                r.y + 79.0,
                room * 0.55,
                ui(12.0, 400),
                c(pal.dim),
                t.as_str(),
            );
            let (uses, used_by) = (
                w.graph.file_out.of(file).len(),
                w.graph.file_in.of(file).len(),
            );
            text_in(
                p,
                x0 + used + 14.0,
                r.y + 79.0,
                room - used - 14.0,
                ui(12.0, 400),
                c(pal.dim),
                txt!("uses {uses} files · used by {used_by}").as_str(),
            );
        }
    }
}

pub fn paint(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    let Some(world) = app.world.clone() else {
        return;
    };
    let w = &*world;
    let Some(file) = app.src_file else {
        draw::text_center(
            p,
            r.x,
            r.y + r.h / 2.0 - 20.0,
            r.w,
            ui(13.0, 500),
            c(pal.dim),
            "select a file or a symbol",
        );
        draw::text_center(
            p,
            r.x,
            r.y + r.h / 2.0 + 2.0,
            r.w,
            ui(12.0, 400),
            c(pal.faint),
            "click the map, or type a name",
        );
        return;
    };
    inserts(app, w, file);
    let body = rect(r.x, r.y + HEADER, r.w, (r.h - HEADER).max(0.0));
    app.src_body = body;
    let f = &w.index.files[file as usize];
    let total = (f.lines + app.src_inserts.len() as u32) as f32 * LINE + body.h * 0.5;
    if !app.sources.contains_key(&file) {
        app.want_source(file);
    }
    // bring the selected symbol into view once the text is there
    if let (Some(line), true) = (app.src_reveal, app.sources.contains_key(&file)) {
        app.src_reveal = None;
        let y = row_of(app, line) as f32 * LINE;
        if y < app.src_scroll + LINE || y > app.src_scroll + body.h - 6.0 * LINE {
            let goal = (y - 3.0 * LINE).clamp(0.0, (total - body.h).max(0.0));
            if (goal - app.src_scroll).abs() > body.h * 3.0 {
                app.src_scroll = goal;
            } else {
                app.src_goal = Some(goal);
            }
        }
    }
    app.src_scroll = app.src_scroll.clamp(0.0, (total - body.h).max(0.0));

    let sel_sym = match app.sel {
        Some(Node::Sym(s)) if w.index.syms[s as usize].file == file => {
            Some(&w.index.syms[s as usize])
        }
        _ => None,
    };
    let hover_name = match (app.hover_fn, sel_sym) {
        (Some(h), Some(_)) => Some(w.index.syms[h as usize].short()),
        _ => None,
    };
    let changed = app.change.as_ref().and_then(|ch| ch.file(file));
    let colors = {
        let of = |v| c(v);
        [
            of(pal.text),
            of(pal.kw),
            of(pal.string),
            of(pal.num),
            of(pal.ty),
            of(pal.func),
            of(pal.comment),
        ]
    };
    let max_cols = (((body.w - NUMBERS - 8.0) / ADVANCE).floor().max(0.0)) as usize;
    let first_row = (app.src_scroll / LINE).floor() as u32;
    let last_row = ((app.src_scroll + body.h) / LINE).ceil() as u32;
    // walk rows: source lines interleaved with the inserts
    let mut ins = 0usize;
    let mut line = 1u32;
    let mut row = 0u32;
    // skip to the first visible row
    while ins < app.src_inserts.len() {
        let gap = app.src_inserts[ins].before.saturating_sub(line);
        if first_row < row + gap {
            break;
        }
        row += gap;
        line = line.max(app.src_inserts[ins].before);
        if first_row <= row {
            break;
        }
        row += 1;
        ins += 1;
    }
    if ins >= app.src_inserts.len()
        || first_row < row + app.src_inserts[ins].before.saturating_sub(line)
    {
        let skip = first_row.saturating_sub(row);
        line += skip;
        row += skip;
    }
    let source = app.sources.get(&file);
    let glyph_y = (LINE - SIZE * 1.28) / 2.0;
    while row <= last_row {
        let y = body.y + row as f32 * LINE - app.src_scroll;
        let insert_here = ins < app.src_inserts.len() && app.src_inserts[ins].before <= line;
        if insert_here {
            let it = app.src_inserts[ins];
            ins += 1;
            row += 1;
            if it.removed != NONE {
                fill(p, rect(body.x, y, body.w, LINE), ca(pal.del, 0.1));
                text(
                    p,
                    body.x + NUMBERS - 18.0,
                    y + 3.0,
                    mono(12.0, 600),
                    c(pal.del),
                    "−",
                );
                if let Some(t) = app
                    .change
                    .as_ref()
                    .and_then(|ch| ch.removed_text.get(it.removed as usize))
                {
                    draw::glyphs(
                        p,
                        body.x + NUMBERS,
                        y + glyph_y,
                        MONO,
                        SIZE,
                        ADVANCE,
                        max_cols,
                        c(mix(pal.del, pal.text, 0.35)),
                        t,
                    );
                }
            } else if let Some(note) = app.notes.get(it.note) {
                fill(
                    p,
                    rect(
                        body.x + NUMBERS - 8.0,
                        y + 1.0,
                        body.w - NUMBERS,
                        LINE - 2.0,
                    ),
                    ca(pal.accent, 0.1),
                );
                fill(
                    p,
                    rect(body.x + NUMBERS - 8.0, y + 1.0, 2.0, LINE - 2.0),
                    c(pal.accent),
                );
                let first_line = note.text.lines().next().unwrap_or("");
                text_in(
                    p,
                    body.x + NUMBERS + 2.0,
                    y + 3.0,
                    body.w - NUMBERS - 40.0,
                    ui(12.5, 500),
                    c(pal.text),
                    first_line,
                );
                app_hit(
                    &mut app.hits,
                    rect(body.x + body.w - 26.0, y, 22.0, LINE),
                    Act::NoteDelete(note.id),
                );
                text(
                    p,
                    body.x + body.w - 20.0,
                    y + 2.0,
                    ui(13.0, 500),
                    c(pal.dim),
                    "×",
                );
            }
            continue;
        }
        if line > f.lines {
            break;
        }
        let in_sel = sel_sym.is_some_and(|s| line >= s.a && line <= s.b);
        if in_sel {
            fill(p, rect(body.x, y, body.w, LINE), ca(pal.accent, 0.07));
            fill(p, rect(body.x, y, 2.0, LINE), c(pal.accent));
        }
        if changed.is_some_and(|cf| cf.is_added(line)) {
            fill(
                p,
                rect(body.x + 2.0, y, body.w - 2.0, LINE),
                ca(pal.add, 0.13),
            );
            text(
                p,
                body.x + NUMBERS - 18.0,
                y + 3.0,
                mono(12.0, 600),
                c(pal.add),
                "+",
            );
        }
        if let (Some(src), Some(name), true) = (source, hover_name, in_sel) {
            // the lines where the selected function calls the one under the pointer in the flow chart
            let t = src.line(line);
            if let Some(at) = t.find(name) {
                let b = t.as_bytes();
                let whole = (at == 0 || !(b[at - 1].is_ascii_alphanumeric() || b[at - 1] == b'_'))
                    && b.get(at + name.len())
                        .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || *ch == b'_'));
                if whole {
                    fill(
                        p,
                        rect(body.x + 2.0, y, body.w - 2.0, LINE),
                        ca(pal.out, 0.2),
                    );
                }
            }
        }
        // line number
        let n = txt!("{line}");
        let nw = n.as_str().len() as f32 * 11.5 * 0.6;
        draw::glyphs(
            p,
            body.x + NUMBERS - 24.0 - nw,
            y + glyph_y + 0.8,
            MONO,
            11.5,
            11.5 * 0.6,
            8,
            c(if in_sel { pal.dim } else { pal.faint }),
            n.as_str(),
        );
        match source {
            Some(src) => code_line(
                p,
                src,
                line,
                body.x + NUMBERS,
                y + glyph_y,
                SIZE,
                ADVANCE,
                max_cols,
                &colors,
            ),
            None => {
                let shape = w
                    .index
                    .shapes_of(file)
                    .get(line as usize - 1)
                    .copied()
                    .unwrap_or_default();
                fill(
                    p,
                    rect(
                        body.x + NUMBERS + shape.indent() as f32 * ADVANCE,
                        y + 7.0,
                        (shape.len as f32 * ADVANCE).min(body.w - NUMBERS - 20.0),
                        7.0,
                    ),
                    ca(pal.text, 0.12),
                );
            }
        }
        line += 1;
        row += 1;
    }
    // where the file is: the selected symbol and changed lines on a strip at the right edge
    let lines = f.lines.max(1) as f32;
    let strip = rect(body.x + body.w - 5.0, body.y, 5.0, body.h);
    if let Some(s) = sel_sym {
        fill(
            p,
            rect(
                strip.x,
                strip.y + strip.h * (s.a - 1) as f32 / lines,
                5.0,
                (strip.h * s.lines() as f32 / lines).max(2.0),
            ),
            ca(pal.accent, 0.55),
        );
    }
    if let Some(cf) = changed {
        for run in &cf.added {
            fill(
                p,
                rect(
                    strip.x,
                    strip.y + strip.h * (run.a - 1) as f32 / lines,
                    5.0,
                    (strip.h * (run.b - run.a + 1) as f32 / lines).max(2.0),
                ),
                c(pal.add),
            );
        }
    }
    let seen = (body.h / (lines * LINE)).min(1.0);
    if seen < 1.0 {
        fill(
            p,
            rect(
                strip.x + 3.0,
                strip.y + strip.h * (app.src_scroll / (lines * LINE)).min(1.0),
                2.0,
                (strip.h * seen).max(12.0),
            ),
            ca(pal.text, 0.3),
        );
    }
    header(app, w, p, r, file);
    crate::draw::scroller(p, app.pal.faint, body, total, app.src_scroll, true);
}

fn app_hit(hits: &mut Vec<crate::app::Hit>, r: Rect, act: Act) {
    hits.push(crate::app::Hit { r, act });
}
