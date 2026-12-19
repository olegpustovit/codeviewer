//! The tree panel: folders and files, with the current file's top symbols listed under it. During a review
//! the same panel shows the route through the change instead.
use crate::app::{Act, App, ROW, TreeRow};
use crate::draw::{self, Txt, c, ca, fill, mono, rect, text, text_in, text_right, ui};
use crate::txt;
use crate::world::World;
use cv_core::model::{NONE, Node};
use cv_core::review::Lane;
use pxui::geom::Rect;
use pxui::{Paint, Stroke};
use std::fmt::Write;

fn rows(app: &mut App, w: &World) {
    let mut out = std::mem::take(&mut app.tree_rows);
    out.clear();
    let current = app.sel.and_then(|n| w.index.file_of(n));
    // depth-first without recursion: a stack of (directory, depth), children pushed in reverse
    let mut stack: Vec<(Node, u16)> = std::mem::take(&mut app.tree_stack);
    stack.clear();
    if !w.index.dirs.is_empty() {
        let root = &w.index.dirs[0];
        stack.extend(root.files.iter().rev().map(|f| (Node::File(*f), 0)));
        stack.extend(root.dirs.iter().rev().map(|d| (Node::Dir(*d), 0)));
    }
    while let Some((node, depth)) = stack.pop() {
        match node {
            Node::Dir(d) => {
                let open = app.tree_open.get(d as usize).copied().unwrap_or(false);
                out.push(TreeRow { node, depth, open });
                if open {
                    let dir = &w.index.dirs[d as usize];
                    stack.extend(dir.files.iter().rev().map(|f| (Node::File(*f), depth + 1)));
                    stack.extend(dir.dirs.iter().rev().map(|x| (Node::Dir(*x), depth + 1)));
                }
            }
            Node::File(f) => {
                let open = current == Some(f);
                out.push(TreeRow { node, depth, open });
                if open {
                    for s in w.index.file_syms(f) {
                        if w.index.syms[s as usize].parent == NONE {
                            out.push(TreeRow {
                                node: Node::Sym(s),
                                depth: depth + 1,
                                open: false,
                            });
                        }
                    }
                }
            }
            Node::Sym(_) => {}
        }
    }
    app.tree_stack = stack;
    app.tree_rows = out;
    app.tree_dirty = false;
}

pub fn paint(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    let Some(world) = app.world.clone() else {
        return;
    };
    let w = &*world;
    if app.change.is_some() {
        route(app, w, p, r);
        return;
    }
    if app.tree_dirty {
        rows(app, w);
    }
    let sel_top = match app.sel {
        Some(Node::Sym(s)) => Some(Node::Sym(w.index.top_of(s))),
        other => other,
    };
    let total = app.tree_rows.len() as f32 * ROW + 12.0;
    if app.tree_reveal {
        app.tree_reveal = false;
        if let Some(i) = app
            .tree_rows
            .iter()
            .position(|row| Some(row.node) == sel_top)
        {
            let y = i as f32 * ROW;
            if y < app.tree_scroll + ROW || y > app.tree_scroll + r.h - 3.0 * ROW {
                app.tree_scroll = y - r.h * 0.35;
            }
        }
    }
    app.tree_scroll = app.tree_scroll.clamp(0.0, (total - r.h).max(0.0));
    let first = (app.tree_scroll / ROW).floor() as usize;
    let last = (((app.tree_scroll + r.h) / ROW).ceil() as usize).min(app.tree_rows.len());
    for i in first..last {
        let row = app.tree_rows[i];
        let y = r.y + 6.0 + i as f32 * ROW - app.tree_scroll;
        let x = r.x + 12.0 + row.depth as f32 * 14.0;
        let line = rect(r.x, y, r.w, ROW);
        let current = Some(row.node) == sel_top;
        let hover = draw::inside(line, app.pointer);
        if current {
            fill(p, line, c(pal.panel));
            fill(p, rect(r.x, y, 2.0, ROW), c(pal.accent));
        } else if hover {
            fill(p, line, ca(pal.text, 0.05));
        }
        let room = r.x + r.w - x - 26.0;
        match row.node {
            Node::Dir(d) => {
                let dir = &w.index.dirs[d as usize];
                let stroke = Stroke::new(c(pal.dim)).width(1.4);
                if row.open {
                    p.line((x + 1.0, y + 10.0), (x + 5.0, y + 14.0), stroke);
                    p.line((x + 5.0, y + 14.0), (x + 9.0, y + 10.0), stroke);
                } else {
                    p.line((x + 3.0, y + 8.0), (x + 7.0, y + 12.0), stroke);
                    p.line((x + 7.0, y + 12.0), (x + 3.0, y + 16.0), stroke);
                }
                text_in(
                    p,
                    x + 16.0,
                    y + 4.0,
                    room,
                    ui(13.0, 600),
                    c(pal.text),
                    &dir.name,
                );
                app.hit(line, Act::TreeToggle(d));
            }
            Node::File(f) => {
                let file = &w.index.files[f as usize];
                let shown = w.view.file(f);
                let dot = shown.map_or(pal.faint, |v| pal.district(v.hue));
                fill(p, rect(x + 2.0, y + 9.0, 6.0, 6.0), c(dot));
                let ink = if shown.is_none() {
                    pal.faint
                } else if current || row.open {
                    pal.text
                } else {
                    pal.dim
                };
                let used = text_in(
                    p,
                    x + 16.0,
                    y + 4.0,
                    room - 30.0,
                    ui(13.0, if row.open { 600 } else { 500 }),
                    c(ink),
                    &file.name,
                );
                let notes = app.notes.of_path(&file.path).len();
                if notes > 0 {
                    text(
                        p,
                        x + 22.0 + used,
                        y + 5.0,
                        ui(11.0, 600),
                        c(pal.accent),
                        txt!("{notes}").as_str(),
                    );
                }
                if app.rel.as_ref().is_some_and(|rel| rel.out[f as usize] > 0) {
                    fill(p, rect(r.x + r.w - 14.0, y + 9.0, 6.0, 6.0), c(pal.out));
                } else if app.rel.as_ref().is_some_and(|rel| rel.inn[f as usize] > 0) {
                    fill(p, rect(r.x + r.w - 14.0, y + 9.0, 6.0, 6.0), c(pal.inn));
                }
                app.hit(line, Act::Select(row.node));
            }
            Node::Sym(s) => {
                let sym = &w.index.syms[s as usize];
                text(
                    p,
                    x + 2.0,
                    y + 5.0,
                    ui(11.0, 500),
                    c(pal.faint),
                    sym.kind.name(),
                );
                // one column for the kind, so the names line up; "impl impl Paint" says it once
                let kind_w = 46.0;
                let name = sym.short();
                let name = name.strip_prefix("impl ").unwrap_or(name);
                text_in(
                    p,
                    x + kind_w,
                    y + 4.5,
                    room - kind_w + 14.0,
                    mono(12.0, if current { 600 } else { 400 }),
                    c(if current { pal.text } else { pal.dim }),
                    name,
                );
                app.hit(line, Act::Select(row.node));
            }
        }
    }
    if total > r.h {
        let h = (r.h * r.h / total).max(24.0);
        fill(
            p,
            rect(
                r.x + r.w - 3.0,
                r.y + (r.h - h) * app.tree_scroll / (total - r.h),
                3.0,
                h,
            ),
            ca(pal.text, 0.18),
        );
    }
    crate::draw::scroller(p, app.pal.faint, r, total, app.tree_scroll, true);
}

/// The route through a change: a summary, then the stops lane by lane.
fn route(app: &mut App, w: &World, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let Some(change) = app.change.take() else {
        return;
    };
    let x = r.x + 14.0;
    let mut y = r.y + 12.0 - app.route_scroll;
    let title = match app.change_kind {
        Some(kind) => crate::chrome::change_label(kind),
        None => txt!("change"),
    };
    // the label is lower case in the top bar; a title starts with a capital
    let mut shown = txt!("");
    let mut chars = title.as_str().chars();
    if let Some(first) = chars.next() {
        let _ = std::fmt::Write::write_fmt(
            &mut shown,
            format_args!("{}{}", first.to_uppercase(), chars.as_str()),
        );
    }
    text(p, x, y, ui(15.0, 700), c(pal.text), shown.as_str());
    y += 24.0;
    if matches!(app.change_kind, Some(cv_index::git::Change::Only(_))) {
        text_in(
            p,
            x,
            y,
            r.w - 28.0,
            ui(11.5, 400),
            c(pal.warn),
            "one past commit on today's files: lines may sit a little off",
        );
        y += 18.0;
    }
    let used = text(
        p,
        x,
        y,
        ui(12.5, 600),
        c(pal.add),
        txt!("+{}", change.add).as_str(),
    );
    let used = used
        + 8.0
        + text(
            p,
            x + used + 8.0,
            y,
            ui(12.5, 600),
            c(pal.del),
            txt!("−{}", change.del).as_str(),
        );
    text_in(
        p,
        x + used + 8.0,
        y,
        r.w - used - 30.0,
        ui(12.5, 400),
        c(pal.dim),
        txt!(
            "in {} file{}, {} district{}",
            change.files.len(),
            draw::s(change.files.len()),
            change.districts,
            draw::s(change.districts as usize)
        )
        .as_str(),
    );
    y += 20.0;
    if let Some(commit) = app.commits.first() {
        text_in(
            p,
            x,
            y,
            r.w - 24.0,
            ui(12.0, 400),
            c(pal.dim),
            txt!("{}  {}", commit.hash, commit.subject).as_str(),
        );
        y += 18.0;
    }
    if change.unchanged_callers > 0 {
        text_in(
            p,
            x,
            y,
            r.w - 24.0,
            ui(12.0, 500),
            c(pal.warn),
            txt!(
                "{} callers of changed code were not changed",
                change.unchanged_callers
            )
            .as_str(),
        );
        y += 18.0;
    }
    if change.route.is_empty() {
        text_in(
            p,
            x,
            y + 6.0,
            r.w - 24.0,
            ui(12.5, 400),
            c(pal.dim),
            "nothing changed",
        );
    }
    let mut lane: Option<Lane> = None;
    for (i, &s) in change.route.iter().enumerate() {
        let stop = &change.stops[s as usize];
        if lane != Some(stop.shown) {
            lane = Some(stop.shown);
            y += 14.0;
            let n = change
                .route
                .iter()
                .filter(|&&k| change.stops[k as usize].shown == stop.shown)
                .count();
            let used = text(p, x, y, ui(11.0, 700), c(pal.text), stop.shown.title());
            text_in(
                p,
                x + used + 8.0,
                y,
                r.w - used - 34.0,
                ui(11.0, 400),
                c(pal.faint),
                txt!("{n}  {}", stop.shown.hint()).as_str(),
            );
            y += 20.0;
        }
        let line = rect(r.x, y, r.w, 40.0);
        if y + 40.0 > r.y && y < r.y + r.h {
            let current = app.route_pos == Some(i) && app.sel == Some(stop.node);
            if current {
                fill(p, line, c(pal.panel));
            } else if draw::inside(line, app.pointer) {
                fill(p, line, ca(pal.text, 0.05));
            }
            let hue = w
                .view
                .file(stop.file)
                .map_or(pal.faint, |v| pal.district(v.hue));
            fill(
                p,
                rect(r.x, y, 3.0, 40.0),
                c(if current { pal.accent } else { hue }),
            );
            // seen or not
            let mark = rect(x, y + 7.0, 9.0, 9.0);
            if stop.done {
                fill(p, mark, c(pal.add));
            } else {
                draw::frame(p, mark, c(pal.faint), 1.0);
            }
            let name = match stop.node {
                Node::Sym(k) => w.index.syms[k as usize].short(),
                other => w.index.label(other),
            };
            let mut t = Txt::new();
            let _ = write!(t, "+{} −{}", stop.add, stop.del);
            let counts_w = t.as_str().chars().count() as f32 * 6.6 + 6.0;
            let used = text_in(
                p,
                x + 17.0,
                y + 3.0,
                r.w - 50.0 - counts_w,
                mono(12.5, 600),
                c(if stop.done { pal.dim } else { pal.text }),
                name,
            );
            if stop.is_new && r.w - used - counts_w > 90.0 {
                text(
                    p,
                    x + 23.0 + used,
                    y + 4.5,
                    ui(10.5, 700),
                    c(pal.add),
                    "new",
                );
            }
            text_right(
                p,
                r.x,
                y + 4.0,
                r.w - 10.0,
                ui(11.5, 500),
                c(pal.dim),
                t.as_str(),
            );
            let detail = if !stop.note.is_empty() {
                stop.note.as_str()
            } else {
                w.index.files[stop.file as usize].path.as_str()
            };
            let detail_w = text_in(
                p,
                x + 17.0,
                y + 21.0,
                r.w - 44.0,
                ui(11.5, 400),
                c(pal.faint),
                detail,
            );
            if stop.unchanged_callers > 0 && r.w - detail_w > 170.0 {
                text_right(
                    p,
                    r.x,
                    y + 21.0,
                    r.w - 10.0,
                    ui(11.0, 500),
                    c(pal.warn),
                    txt!("{} unchanged callers", stop.unchanged_callers).as_str(),
                );
            }
            app.hit(line, Act::Stop(i));
        }
        y += 40.0;
    }
    if !change.lost.is_empty() {
        y += 14.0;
        text_in(
            p,
            x,
            y,
            r.w - 24.0,
            ui(11.0, 700),
            c(pal.text),
            txt!("Not on the map  {}", change.lost.len()).as_str(),
        );
        y += 20.0;
        for lost in change.lost.iter().take(40) {
            if y + 20.0 > r.y && y < r.y + r.h {
                let used = text_in(p, x, y, r.w - 100.0, ui(12.0, 400), c(pal.dim), &lost.path);
                text(p, x + used + 8.0, y, ui(11.0, 400), c(pal.faint), lost.what);
            }
            y += 20.0;
        }
    }
    let total = y + app.route_scroll - r.y + 20.0;
    app.route_scroll = app.route_scroll.clamp(0.0, (total - r.h).max(0.0));
    crate::draw::scroller(p, app.pal.faint, r, total, app.route_scroll, true);
    app.change = Some(change);
}
