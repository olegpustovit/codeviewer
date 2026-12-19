//! The top bar (name, history, path, panel switches, review and notes), the status bar and the gutters between panels.
use crate::app::{Act, App, BOTTOM, GUTTER, Panel, TOP};
use crate::draw::{self, Txt, c, ca, fill, rect, text, text_in, text_right, ui};
use crate::txt;
use cv_core::model::Node;
use cv_index::git;
use pxui::geom::Rect;
use pxui::{Paint, Stroke};
use std::fmt::Write;

/// A word that switches something: ink and an underline when on, dim when off. Returns its width.
pub fn switch(
    app: &mut App,
    p: &mut Paint,
    x: f32,
    y: f32,
    label: &str,
    on: bool,
    act: Act,
) -> f32 {
    let pal = app.pal;
    let hover = draw::inside(
        rect(x - 6.0, y - 6.0, label.len() as f32 * 7.6 + 12.0, 30.0),
        app.pointer,
    );
    let w = text(
        p,
        x,
        y,
        ui(13.5, if on { 600 } else { 500 }),
        c(if on || hover { pal.text } else { pal.dim }),
        label,
    );
    if on {
        fill(p, rect(x, y + 21.0, w, 2.0), c(pal.accent));
    }
    app.hit(rect(x - 6.0, y - 8.0, w + 12.0, 34.0), act);
    w
}

fn arrow(p: &mut Paint, x: f32, y: f32, left: bool, color: pxui::geom::Rgba) {
    let d = if left { 1.0 } else { -1.0 };
    let stroke = Stroke::new(color).width(1.6);
    p.line((x + 4.0 * d, y - 5.0), (x - 2.0 * d, y), stroke);
    p.line((x - 2.0 * d, y), (x + 4.0 * d, y + 5.0), stroke);
}

pub fn top(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    fill(p, rect(r.x, r.y + r.h - 1.0, r.w, 1.0), c(pal.line2));
    let Some(world) = app.world.clone() else {
        text(p, 18.0, 15.0, ui(25.0, 700), c(pal.text), "codeviewer");
        return;
    };
    let w = &*world;
    let mut x = 18.0;
    x += text(p, x, 14.0, ui(25.0, 700), c(pal.text), &w.index.name) + 18.0;

    // back and forward
    for (left, can, act) in [
        (true, app.nav.can_back(), Act::Back),
        (false, app.nav.can_forward(), Act::Forward),
    ] {
        arrow(
            p,
            x + 9.0,
            30.0,
            left,
            c(if can { pal.text } else { pal.faint }),
        );
        app.hit(rect(x - 2.0, 14.0, 24.0, 32.0), act);
        x += 26.0;
    }
    x += 10.0;

    // the path of the selection: every step can be clicked
    let crumbs_end = r.w - app.top_right_w - 44.0;
    match app.sel {
        Some(sel) => {
            let mut path = std::mem::take(&mut app.crumbs);
            w.view.path_of(&w.index, sel, &mut path);
            let skip = path.len().saturating_sub(5);
            for (i, &node) in path.iter().enumerate().skip(skip.max(1)) {
                if x > crumbs_end - 40.0 {
                    break;
                }
                let last = i + 1 == path.len();
                let name = match node {
                    Node::Sym(s) => w.index.syms[s as usize].short(),
                    other => w.index.label(other),
                };
                let used = text_in(
                    p,
                    x,
                    21.0,
                    (crumbs_end - x).max(0.0),
                    ui(13.0, if last { 600 } else { 500 }),
                    c(if last { pal.text } else { pal.dim }),
                    name,
                );
                app.hit(rect(x - 3.0, 14.0, used + 6.0, 32.0), Act::Select(node));
                x += used;
                if !last {
                    x += text(p, x + 6.0, 21.0, ui(13.0, 400), c(pal.faint), "/") + 12.0;
                }
            }
            app.crumbs = path;
        }
        None => {
            let mut t = Txt::new();
            let _ = write!(t, "{}", w.index.head);
            text_in(
                p,
                x,
                21.0,
                (crumbs_end - x).max(0.0),
                ui(13.0, 500),
                c(pal.dim),
                t.as_str(),
            );
        }
    }

    // right side: laid out left to right from where it began last frame, so the measured widths set the spacing
    let start = r.w - 18.0 - app.top_right_w;
    let mut x = start;
    for panel in Panel::ALL {
        x += switch(
            app,
            p,
            x,
            20.0,
            panel.name(),
            app.panels[panel as usize],
            Act::Toggle(panel),
        ) + 16.0;
    }
    fill(p, rect(x + 2.0, 20.0, 1.0, 20.0), c(pal.line2));
    x += 20.0;
    // review: the change sets that exist
    let sets: [(&str, git::Change, bool); 2] = [
        ("working tree", git::Change::Working, w.stats.git),
        (
            "last commit",
            git::Change::Commits(1),
            app.commit_count >= 1,
        ),
    ];
    for (label, kind, available) in sets {
        if available {
            x += switch(
                app,
                p,
                x,
                20.0,
                label,
                app.change_kind == Some(kind),
                Act::Review(kind),
            ) + 16.0;
        }
    }
    if w.stats.git {
        // any other change set: named here while it is the one under review
        let other = app
            .change_kind
            .filter(|k| !matches!(k, git::Change::Working | git::Change::Commits(1)));
        let label = match other {
            Some(kind) => change_label(kind),
            None => txt!("review…"),
        };
        x += switch(
            app,
            p,
            x,
            20.0,
            label.as_str(),
            other.is_some() || app.review_open,
            Act::ReviewPick,
        ) + 16.0;
    }
    fill(p, rect(x + 2.0, 20.0, 1.0, 20.0), c(pal.line2));
    x += 20.0;
    x += switch(app, p, x, 20.0, "comment", app.comment_mode, Act::Comment) + 16.0;
    let notes = app.notes.list.len();
    x += switch(
        app,
        p,
        x,
        20.0,
        txt!("notes {notes}").as_str(),
        app.notes_open,
        Act::NotesList,
    ) + 16.0;
    x += switch(app, p, x, 20.0, "project", app.project_open, Act::Project);
    let measured = x - start;
    if (measured - app.top_right_w).abs() > 0.5 {
        // one more frame so the row sits where its real width puts it
        app.top_right_w = measured;
        app.zooming_until = app.now + 0.05;
    }
}

/// A change set in a few words: what the top bar and the review list call it.
pub fn change_label(kind: git::Change) -> Txt {
    match kind {
        git::Change::Working => txt!("working tree"),
        git::Change::Staged => txt!("staged"),
        git::Change::Unstaged => txt!("not staged"),
        git::Change::Commits(1) => txt!("last commit"),
        git::Change::Commits(n) => txt!("last {n} commits"),
        git::Change::Since(rev) => txt!("from {}", rev.as_str().trim_end_matches("~1")),
        git::Change::Only(rev) => txt!("only {}", rev.as_str()),
        git::Change::Branch(rev) => txt!("against {}", rev.as_str()),
    }
}

pub fn bottom(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    fill(p, rect(r.x, r.y, r.w, 1.0), c(pal.line2));
    let y = r.y + 9.0;
    let Some(w) = app.world.clone() else {
        text(
            p,
            18.0,
            y,
            ui(12.0, 500),
            c(pal.dim),
            app.failed.as_deref().unwrap_or(app.stage),
        );
        return;
    };
    let mut t = Txt::new();
    let saying = app.now - app.said.1 < 5.0;
    if saying {
        let _ = t.write_str(&app.said.0);
    } else if app.now - app.reindexed_at < 1.2 {
        let _ = t.write_str("files changed on disk: read again");
    } else if let Some(change) = app.change.as_ref() {
        let _ = write!(
            t,
            "{} of {} stops seen · {} changed lines left · +{} −{}",
            change.seen(),
            change.route.len(),
            change.lines_left(),
            change.add,
            change.del
        );
    } else if app.change_waiting {
        let _ = t.write_str("reading the change…");
    } else {
        draw::count(&mut t, w.view.root().files as u64);
        let _ = t.write_str(" files · ");
        draw::count(&mut t, w.view.root().lines);
        let _ = t.write_str(" lines · ");
        draw::count(&mut t, w.index.syms.len() as u64);
        let _ = write!(
            t,
            " symbols · indexed in {:.0} ms",
            w.ms.iter().sum::<f64>()
        );
        if w.stats.reused > 0 {
            let _ = write!(
                t,
                " ({} of {} files from cache)",
                w.stats.reused, w.stats.files
            );
        }
        // agents the local gateway reports in this repository, in its own words
        let live = app.agents.sessions.len();
        if live > 0 {
            let working = app
                .agents
                .sessions
                .iter()
                .filter(|s| s.state == "working")
                .count();
            let _ = write!(
                t,
                " · {live} agent{} here, {working} working",
                draw::s(live)
            );
        }
    }
    let used = text(
        p,
        18.0,
        y,
        ui(12.0, 500),
        c(if saying { pal.text } else { pal.dim }),
        t.as_str(),
    );
    let hint = if app.change.is_some() {
        "tab  seen, next     shift tab  previous     esc  clear"
    } else if app.comment_mode {
        "click anything to comment on it     esc  cancel"
    } else {
        "type  jump     ← →  callers, callees     r  uses     alt ← →  back, forward     c  comment     1–4  panels     0  whole map"
    };
    text_right(
        p,
        18.0 + used + 20.0,
        y,
        r.w - 36.0 - used - 20.0,
        ui(12.0, 400),
        c(pal.faint),
        hint,
    );
    if app.now - app.copied_at < 1.6 {
        fill(
            p,
            rect(r.w / 2.0 - 110.0, r.y + 4.0, 220.0, 26.0),
            c(pal.text),
        );
        draw::text_center(
            p,
            r.w / 2.0 - 110.0,
            r.y + 9.0,
            220.0,
            ui(12.0, 600),
            c(pal.bg),
            "notes copied to the clipboard",
        );
    }
}

/// The window's ground and the gutters between panels; each gutter drags the divider.
pub fn ground(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    fill(p, r, c(pal.bg));
    let mut prev: Option<Panel> = None;
    for panel in Panel::ALL {
        if !app.panels[panel as usize] {
            continue;
        }
        if let Some(left) = prev {
            let x = app.rects[panel as usize].x - GUTTER;
            let hot = draw::inside(rect(x, TOP, GUTTER, r.h - TOP - BOTTOM), app.pointer)
                || app
                    .press
                    .as_ref()
                    .is_some_and(|pr| pr.gutter == Some((left, panel)));
            fill(
                p,
                rect(x + (GUTTER - 1.0) / 2.0, TOP, 1.0, r.h - TOP - BOTTOM),
                if hot {
                    c(pal.accent)
                } else {
                    ca(pal.text, 0.14)
                },
            );
            app.hit(
                rect(x, TOP, GUTTER, r.h - TOP - BOTTOM),
                Act::Gutter(left, panel),
            );
        }
        prev = Some(panel);
    }
}
