//! The flow panel: entry points on the left; for the chosen start a chart whose columns are calls away from
//! it and whose rows are districts in their map colour, with ribbons for the calls between adjacent columns.
use crate::app::{Act, App};
use crate::draw::{self, c, ca, fill, mono, rect, text, text_in, text_right, ui};
use crate::txt;
use crate::world::World;
use cv_core::color::{FLOW_STEPS, mix};
use cv_core::model::{NONE, Node};
use pxui::geom::Rect;
use pxui::{Paint, Stroke};

pub const LIST_W: f32 = 204.0;
const ROW: f32 = 22.0;
const LABEL_W: f32 = 100.0;
const NAME: f32 = 19.0;
const SHOWN: usize = 4;

fn entries(app: &mut App, w: &World, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, rect(r.x + r.w - 1.0, r.y, 1.0, r.h), c(pal.line));
    let mut y = r.y + 10.0 - app.flow.list_scroll;
    let x = r.x + 14.0;
    for (group, list) in &w.entries {
        if list.is_empty() {
            continue;
        }
        if y + ROW > r.y {
            let used = text(p, x, y + 3.0, ui(11.0, 700), c(pal.text), group.title());
            text(
                p,
                x + used + 8.0,
                y + 3.0,
                ui(11.0, 400),
                c(pal.faint),
                txt!("{}", list.len()).as_str(),
            );
        }
        y += ROW + 2.0;
        let all = app.flow.more.contains(group);
        let shown = if all {
            list.len().min(300)
        } else {
            list.len().min(6)
        };
        for e in &list[..shown] {
            if y + ROW > r.y && y < r.y + r.h {
                let line = rect(r.x, y, r.w - 1.0, ROW);
                let current = app.flow.root == e.sym;
                if current {
                    fill(p, line, c(pal.panel));
                    fill(p, rect(r.x, y, 2.0, ROW), c(pal.accent));
                } else if draw::inside(line, app.pointer) {
                    fill(p, line, ca(pal.text, 0.05));
                }
                let sym = &w.index.syms[e.sym as usize];
                let used = text_in(
                    p,
                    x,
                    y + 3.5,
                    r.w - 64.0,
                    mono(12.0, if current { 600 } else { 400 }),
                    c(if current { pal.text } else { pal.dim }),
                    sym.short(),
                );
                // six programs called main are told apart by where they live
                let path = w.index.files[sym.file as usize].path.as_str();
                let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
                let home = dir
                    .rsplit('/')
                    .find(|part| !matches!(*part, "src" | "bin"))
                    .unwrap_or(dir);
                text_in(
                    p,
                    x + used + 8.0,
                    y + 4.5,
                    r.w - 64.0 - used - 8.0,
                    ui(11.0, 400),
                    c(pal.faint),
                    home,
                );
                text_right(
                    p,
                    r.x,
                    y + 4.0,
                    r.w - 12.0,
                    ui(11.0, 400),
                    c(pal.faint),
                    txt!("{}", e.reach).as_str(),
                );
                app.hit(line, Act::Entry(e.sym));
            }
            y += ROW;
        }
        if list.len() > 6 {
            if y + ROW > r.y && y < r.y + r.h {
                let label = if all {
                    txt!("fewer")
                } else {
                    txt!("+{} more", list.len() - 6)
                };
                text(p, x, y + 4.0, ui(11.5, 500), c(pal.dim), label.as_str());
                app.hit(rect(r.x, y, r.w - 1.0, ROW), Act::GroupMore(*group));
            }
            y += ROW;
        }
        y += 10.0;
    }
    if w.entries.iter().all(|(_, l)| l.is_empty()) {
        text_in(
            p,
            x,
            r.y + 14.0,
            r.w - 24.0,
            ui(12.0, 400),
            c(pal.dim),
            "no entry points found",
        );
    }
    let total = y + app.flow.list_scroll - r.y;
    app.flow.list_scroll = app.flow.list_scroll.clamp(0.0, (total - r.h).max(0.0));
    crate::draw::scroller(p, app.pal.faint, r, total, app.flow.list_scroll, true);
}

fn cell_rows(count: usize, expanded: bool) -> usize {
    if expanded || count <= SHOWN + 1 {
        count
    } else {
        SHOWN + 1
    }
}

pub fn paint(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    let Some(world) = app.world.clone() else {
        return;
    };
    let w = &*world;
    app.hover_fn = None;
    let list = rect(r.x, r.y, LIST_W.min(r.w * 0.45), r.h);
    let area = rect(r.x + list.w, r.y, r.w - list.w, r.h);
    if app.flow.root == NONE || app.flow.root as usize >= w.index.syms.len() {
        entries(app, w, p, list);
        draw::text_center(
            p,
            area.x,
            area.y + area.h / 2.0 - 10.0,
            area.w,
            ui(13.0, 500),
            c(pal.dim),
            "choose a start on the left",
        );
        return;
    }
    let flow = std::mem::take(&mut app.flow);
    let chart = &flow.chart;
    let cols = flow.levels.cols.len();
    // columns share the panel when they fit, and scroll sideways when they do not
    let col_w = ((area.w - LABEL_W - 26.0) / cols.max(1) as f32).clamp(104.0, 180.0);
    let sel = match app.sel {
        Some(Node::Sym(s)) => s,
        _ => NONE,
    };
    let head = 86.0;
    let (ox, oy) = (
        area.x + 12.0 - flow.chart_scroll.0,
        area.y + head + 8.0 - flow.chart_scroll.1,
    );

    // row geometry first: ribbons need both ends
    let mut tops = [0.0f32; 20];
    let mut heights = [0.0f32; 20];
    let mut y = oy + 22.0;
    for (ri, row) in chart.rows.iter().enumerate().take(20) {
        let lines = row
            .cells
            .iter()
            .enumerate()
            .map(|(ci, cell)| cell_rows(cell.len(), flow.expanded == Some((ri as u32, ci as u32))))
            .max()
            .unwrap_or(1)
            .max(1);
        tops[ri] = y;
        heights[ri] = lines as f32 * NAME + 10.0;
        y += heights[ri] + 6.0;
    }
    let bottom = y;
    let col_x = |ci: usize| ox + LABEL_W + ci as f32 * col_w;

    // column heads
    for ci in 0..cols {
        let x = col_x(ci);
        if x > area.x + area.w || x + col_w < area.x {
            continue;
        }
        let n = flow.levels.cols[ci].len();
        let label = if ci == 0 {
            txt!("start")
        } else if ci == 1 {
            txt!("1 call away · {n}")
        } else {
            txt!("{ci} calls · {n}")
        };
        text_in(
            p,
            x + 6.0,
            oy,
            col_w - 12.0,
            ui(11.0, 600),
            c(pal.dim),
            label.as_str(),
        );
    }
    // ribbons between adjacent columns, under the cells
    for &((r0, c0), (r1, c1), count) in &chart.links {
        let (r0, r1) = (r0 as usize, r1 as usize);
        if r0 >= 20 || r1 >= 20 || r0 >= chart.rows.len() || r1 >= chart.rows.len() {
            continue;
        }
        let from = (
            col_x(c0 as usize) + col_w - 10.0,
            tops[r0] + heights[r0] / 2.0,
        );
        let to = (col_x(c1 as usize), tops[r1] + heights[r1] / 2.0);
        if from.0 > area.x + area.w || to.0 < area.x {
            continue;
        }
        let hue = pal.district(w.view.nodes[chart.rows[r0].unit as usize].hue);
        let width = (1.0 + (count as f32).ln() * 1.7).clamp(1.0, 9.0);
        let bend = (to.0 - from.0) * 0.5;
        p.cubic(
            [from, (from.0 + bend, from.1), (to.0 - bend, to.1), to],
            Stroke::new(ca(hue, 0.38)).width(width),
        );
    }
    // cells
    for (ri, row) in chart.rows.iter().enumerate().take(20) {
        let unit = &w.view.nodes[row.unit as usize];
        let hue = pal.district(unit.hue);
        let (top, h) = (tops[ri], heights[ri]);
        if top > area.y + area.h || top + h < area.y {
            continue;
        }
        fill(p, rect(ox, top, 3.0, h), c(hue));
        text_in(
            p,
            ox + 9.0,
            top + 5.0,
            LABEL_W - 16.0,
            ui(12.0, 700),
            c(mix(pal.text, hue, 0.25)),
            &unit.name,
        );
        text_in(
            p,
            ox + 9.0,
            top + 22.0,
            LABEL_W - 16.0,
            ui(10.5, 400),
            c(pal.faint),
            txt!("{} fn{}", row.count, draw::s(row.count as usize)).as_str(),
        );
        for (ci, cell) in row.cells.iter().enumerate() {
            if cell.is_empty() {
                continue;
            }
            let x = col_x(ci);
            if x > area.x + area.w || x + col_w < area.x {
                continue;
            }
            let expanded = flow.expanded == Some((ri as u32, ci as u32));
            let lines = cell_rows(cell.len(), expanded);
            let strength = FLOW_STEPS[ci.min(8)];
            let b = rect(x, top, col_w - 10.0, lines as f32 * NAME + 10.0);
            fill(p, b, c(mix(pal.bg, hue, 0.1 + 0.22 * strength)));
            let names = if expanded || cell.len() <= SHOWN + 1 {
                cell.len()
            } else {
                SHOWN
            };
            for (k, &s) in cell[..names].iter().enumerate() {
                let ny = top + 5.0 + k as f32 * NAME;
                let line = rect(x, ny, col_w - 10.0, NAME);
                let on_path = flow.chain.contains(&s);
                let hover = draw::inside(line, app.pointer);
                if s == sel {
                    fill(p, line, ca(pal.accent, 0.22));
                    fill(p, rect(x, ny, 2.0, NAME), c(pal.accent));
                } else if hover {
                    fill(p, line, ca(pal.text, 0.08));
                }
                if hover {
                    app.hover_fn = Some(s);
                }
                let sym = &w.index.syms[s as usize];
                text_in(
                    p,
                    x + 7.0,
                    ny + 2.0,
                    col_w - 24.0,
                    mono(11.5, if on_path || s == sel { 600 } else { 400 }),
                    c(if on_path || s == sel || hover {
                        pal.text
                    } else {
                        mix(pal.text, pal.dim, 0.55)
                    }),
                    sym.short(),
                );
                if on_path && s != sel {
                    fill(p, rect(x + 7.0, ny + NAME - 3.0, 14.0, 1.5), c(pal.accent));
                }
                app.hit(line, Act::Select(Node::Sym(s)));
            }
            if names < cell.len() || (expanded && cell.len() > SHOWN + 1) {
                let ny = top + 5.0 + names.min(lines - 1) as f32 * NAME;
                let label = if expanded {
                    txt!("fewer")
                } else {
                    txt!("+{} more", cell.len() - names)
                };
                if !expanded {
                    text(
                        p,
                        x + 7.0,
                        ny + 3.0,
                        ui(11.0, 600),
                        c(pal.dim),
                        label.as_str(),
                    );
                    app.hit(
                        rect(x, ny, col_w - 10.0, NAME),
                        Act::CellMore(ri as u32, ci as u32),
                    );
                } else {
                    app.hit(
                        rect(x + col_w - 60.0, top - 16.0, 50.0, 16.0),
                        Act::CellMore(ri as u32, ci as u32),
                    );
                    text(
                        p,
                        x + col_w - 58.0,
                        top - 15.0,
                        ui(10.5, 600),
                        c(pal.dim),
                        label.as_str(),
                    );
                }
            }
        }
    }
    let mut y = bottom + 4.0;
    if chart.rest_units > 0 {
        text_in(
            p,
            ox + 9.0,
            y,
            area.w - 30.0,
            ui(11.5, 500),
            c(pal.dim),
            txt!(
                "+{} more districts with {} functions",
                chart.rest_units,
                chart.rest_count
            )
            .as_str(),
        );
        y += 22.0;
    }
    if !flow.levels.hubs.is_empty() {
        let used = text(
            p,
            ox + 9.0,
            y,
            ui(11.5, 600),
            c(pal.dim),
            txt!(
                "{} shared helpers, counted but not followed:",
                flow.levels.hubs.len()
            )
            .as_str(),
        );
        let mut x = ox + 17.0 + used;
        let mut last = "";
        for &h in flow.levels.hubs.iter().take(8) {
            let name = w.index.syms[h as usize].short();
            // two helpers of one name read as a mistake; the first stands for both
            if name == last {
                continue;
            }
            last = name;
            if x + name.len() as f32 * 7.0 > area.x + area.w - 10.0 {
                break;
            }
            let nw = text(p, x, y, mono(11.5, 400), c(pal.dim), name);
            app.hit(
                rect(x - 2.0, y - 2.0, nw + 4.0, 18.0),
                Act::Select(Node::Sym(h)),
            );
            x += nw + 10.0;
        }
        y += 22.0;
    }
    let content_h = y + flow.chart_scroll.1 - (area.y + head);
    let content_w = LABEL_W + cols as f32 * col_w + 24.0;

    // the head: what the chart starts from, how deep, and the path to the selection
    fill(p, rect(area.x, area.y, area.w, head), c(pal.bg));
    fill(
        p,
        rect(area.x, area.y + head - 1.0, area.w, 1.0),
        c(pal.line2),
    );
    let root = &w.index.syms[flow.root as usize];
    let hx = area.x + 14.0;
    let used = text(p, hx, area.y + 10.0, ui(12.0, 500), c(pal.dim), "from");
    let used = used
        + 7.0
        + text_in(
            p,
            hx + used + 7.0,
            area.y + 9.0,
            (area.w - 260.0).max(60.0),
            mono(13.0, 600),
            c(pal.text),
            root.short(),
        );
    text_in(
        p,
        hx + used + 12.0,
        area.y + 10.0,
        (area.w - used - 40.0).max(0.0),
        ui(12.0, 400),
        c(pal.dim),
        txt!(
            "{} function{} in {} district{}",
            flow.levels.total(),
            draw::s(flow.levels.total() as usize),
            chart.units,
            draw::s(chart.units as usize)
        )
        .as_str(),
    );
    let mut x = hx + text(p, hx, area.y + 34.0, ui(12.0, 400), c(pal.dim), "depth") + 6.0;
    for d in 1..=8u8 {
        let on = flow.depth == d as usize;
        let dw = text(
            p,
            x + 6.0,
            area.y + 34.0,
            ui(12.0, if on { 700 } else { 500 }),
            c(if on { pal.text } else { pal.dim }),
            txt!("{d}").as_str(),
        ) + 12.0;
        if on {
            fill(
                p,
                rect(x + 4.0, area.y + 52.0, dw - 8.0, 1.5),
                c(pal.accent),
            );
        }
        app.hit(rect(x, area.y + 30.0, dw, 24.0), Act::FlowDepth(d));
        x += dw;
    }
    // the call path from the start to the selection
    if flow.chain.len() > 1 {
        let mut x = hx + text(p, hx, area.y + 60.0, ui(12.0, 400), c(pal.dim), "path") + 8.0;
        let skip = flow
            .chain
            .len()
            .saturating_sub(((area.w - 60.0) / 110.0).max(2.0) as usize);
        for (i, &s) in flow.chain.iter().enumerate().skip(skip) {
            let last = i + 1 == flow.chain.len();
            let nw = text_in(
                p,
                x,
                area.y + 59.5,
                (area.x + area.w - x - 10.0).max(0.0),
                mono(12.0, if last { 600 } else { 400 }),
                c(if last { pal.text } else { pal.dim }),
                w.index.syms[s as usize].short(),
            );
            app.hit(
                rect(x - 2.0, area.y + 56.0, nw + 4.0, 22.0),
                Act::Select(Node::Sym(s)),
            );
            x += nw;
            if !last {
                x += text(p, x + 5.0, area.y + 60.0, ui(12.0, 400), c(pal.faint), "→") + 10.0;
            }
        }
    } else if sel != NONE
        && w.index.syms[sel as usize].kind.callable()
        && !flow.levels.dist.contains_key(&sel)
    {
        text_in(
            p,
            hx,
            area.y + 60.0,
            area.w - 28.0,
            ui(12.0, 400),
            c(pal.dim),
            "no entry point reaches the selected function within this depth",
        );
    } else if let Some(start) = flow
        .start
        .as_ref()
        .filter(|s| s.root == flow.root && s.distance > 0 && sel != NONE)
    {
        text_in(
            p,
            hx,
            area.y + 60.0,
            area.w - 28.0,
            ui(12.0, 400),
            c(pal.dim),
            txt!("nearest entry point, {} calls away", start.distance).as_str(),
        );
    }
    app.flow = flow;
    app.flow.chart_scroll = (
        app.flow
            .chart_scroll
            .0
            .clamp(0.0, (content_w - area.w).max(0.0)),
        app.flow
            .chart_scroll
            .1
            .clamp(0.0, (content_h - (area.h - head) + 30.0).max(0.0)),
    );
    // a chart larger than its panel says so: thumbs along the bottom and the right
    let chart = rect(area.x, area.y + head, area.w, area.h - head);
    let scrolled = app.flow.chart_scroll;
    crate::draw::scroller(p, app.pal.faint, chart, content_w, scrolled.0, false);
    crate::draw::scroller(p, app.pal.faint, chart, content_h + 30.0, scrolled.1, true);
    entries(app, w, p, list);
}
