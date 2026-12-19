//! What opens over the panels: the jump list, the note editor, the notes list and the project panel.
use crate::app::{Act, App};
use crate::draw::{self, Txt, c, ca, fill, frame, mono, rect, text, text_in, text_right, ui};
use crate::txt;
use crate::world::World;
use cv_core::model::{Lang, Node};
use cv_index::lsp::State;
use pxui::Paint;
use pxui::geom::Rect;
use std::fmt::Write;

fn sheet(app: &mut App, p: &mut Paint, b: Rect) {
    let pal = app.pal;
    fill(p, b, c(pal.bg));
    frame(p, b, c(pal.text), 1.0);
    app.hit(b, Act::Block);
}

fn caret(app: &App, p: &mut Paint, x: f32, y: f32, h: f32) {
    if (app.now * 1.6).fract() < 0.6 {
        fill(p, rect(x + 1.0, y, 1.5, h), c(app.pal.accent));
    }
}

fn jump(app: &mut App, w: &World, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let bw = 620.0f32.min(r.w - 40.0);
    let rows = app.jump_hits.len();
    let b = rect(
        r.x + (r.w - bw) / 2.0,
        r.y + 96.0,
        bw,
        58.0 + rows as f32 * 30.0 + if rows > 0 { 8.0 } else { 30.0 },
    );
    sheet(app, p, b);
    let used = text_in(
        p,
        b.x + 18.0,
        b.y + 15.0,
        bw - 40.0,
        ui(19.0, 600),
        c(pal.text),
        &app.jump_query,
    );
    caret(app, p, b.x + 18.0 + used, b.y + 15.0, 26.0);
    if app.jump_query.is_empty() {
        text(
            p,
            b.x + 26.0,
            b.y + 18.0,
            ui(15.0, 400),
            c(pal.faint),
            "a symbol, a file or a district",
        );
    }
    fill(p, rect(b.x, b.y + 56.0, bw, 1.0), c(pal.line2));
    if rows == 0 {
        text(
            p,
            b.x + 18.0,
            b.y + 64.0,
            ui(12.5, 400),
            c(pal.dim),
            if app.jump_query.is_empty() {
                "type to search · ↑ ↓ to choose · enter to go"
            } else {
                "nothing matches"
            },
        );
    }
    for i in 0..rows {
        let hit = app.jump_hits[i];
        let y = b.y + 60.0 + i as f32 * 30.0;
        let line = rect(b.x + 1.0, y, bw - 2.0, 30.0);
        if i == app.jump_cur {
            fill(p, line, c(pal.panel));
            fill(p, rect(b.x + 1.0, y, 2.0, 30.0), c(pal.accent));
        }
        let (kind, name, place): (&str, &str, &str) = match hit.node {
            Node::Sym(s) => {
                let sym = &w.index.syms[s as usize];
                (
                    sym.kind.name(),
                    sym.short(),
                    w.index.files[sym.file as usize].path.as_str(),
                )
            }
            Node::File(f) => (
                "file",
                w.index.files[f as usize].name.as_str(),
                w.index.files[f as usize].path.as_str(),
            ),
            Node::Dir(d) => (
                "district",
                w.index.dirs[d as usize].name.as_str(),
                w.index.dirs[d as usize].path.as_str(),
            ),
        };
        text(p, b.x + 18.0, y + 8.0, ui(11.0, 500), c(pal.faint), kind);
        let used = text_in(
            p,
            b.x + 86.0,
            y + 6.0,
            bw * 0.5,
            mono(13.0, 600),
            c(pal.text),
            name,
        );
        text_right(
            p,
            b.x + 96.0 + used,
            y + 7.5,
            bw - 114.0 - used,
            ui(12.0, 400),
            c(pal.dim),
            place,
        );
        app.hit(line, Act::JumpPick(i));
    }
}

fn draft(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let Some(d) = app.draft.take() else { return };
    let bw = 560.0f32.min(r.w - 40.0);
    let lines = d.text.split('\n').count().max(1);
    let b = rect(
        r.x + (r.w - bw) / 2.0,
        r.y + 130.0,
        bw,
        92.0 + lines as f32 * 22.0,
    );
    sheet(app, p, b);
    let mut t = Txt::new();
    let _ = write!(t, "{}", d.path);
    if d.line > 0 {
        let _ = write!(t, ":{}", d.line);
    }
    let used = text(
        p,
        b.x + 18.0,
        b.y + 14.0,
        ui(11.0, 700),
        c(pal.accent),
        "NOTE ON",
    );
    let used = used
        + 8.0
        + text_in(
            p,
            b.x + 26.0 + used,
            b.y + 12.5,
            bw - 150.0,
            mono(12.0, 500),
            c(pal.text),
            t.as_str(),
        );
    if !d.symbol.is_empty() {
        text_in(
            p,
            b.x + 36.0 + used,
            b.y + 13.0,
            bw - used - 60.0,
            ui(12.0, 400),
            c(pal.dim),
            &d.symbol,
        );
    }
    fill(p, rect(b.x, b.y + 40.0, bw, 1.0), c(pal.line2));
    let mut y = b.y + 52.0;
    let mut end = 0.0;
    for line in d.text.split('\n') {
        end = text_in(
            p,
            b.x + 18.0,
            y,
            bw - 36.0,
            ui(14.0, 500),
            c(pal.text),
            line,
        );
        y += 22.0;
    }
    caret(app, p, b.x + 18.0 + end, y - 22.0, 19.0);
    text(
        p,
        b.x + 18.0,
        b.y + b.h - 26.0,
        ui(11.5, 400),
        c(pal.faint),
        "enter  save     shift enter  new line     esc  cancel",
    );
    app.draft = Some(d);
}

fn notes(app: &mut App, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let bw = 460.0f32.min(r.w - 20.0);
    let b = rect(
        r.x + r.w - bw,
        r.y + crate::app::TOP - 1.0,
        bw,
        r.h - crate::app::TOP - crate::app::BOTTOM + 2.0,
    );
    sheet(app, p, b);
    let x = b.x + 20.0;
    let count = app.notes.list.len();
    text(p, x, b.y + 16.0, ui(16.0, 700), c(pal.text), "Notes");
    text(
        p,
        x + 58.0,
        b.y + 19.0,
        ui(12.5, 400),
        c(pal.dim),
        txt!("{count}").as_str(),
    );
    if count > 0 {
        let label = "copy all as text";
        text_right(
            p,
            b.x,
            b.y + 19.0,
            bw - 20.0,
            ui(12.5, 600),
            c(pal.accent),
            label,
        );
        app.hit(
            rect(b.x + bw - 140.0, b.y + 10.0, 130.0, 30.0),
            Act::NotesCopy,
        );
    }
    let mut y = b.y + 54.0;
    if count == 0 {
        text_in(
            p,
            x,
            y,
            bw - 40.0,
            ui(12.5, 400),
            c(pal.dim),
            "No notes yet. Press c, then click a line, a function, a file or a place on the map.",
        );
        return;
    }
    let notes = std::mem::take(&mut app.notes);
    for note in &notes.list {
        let lines = note.text.lines().count().clamp(1, 6);
        let h = 30.0 + lines as f32 * 19.0;
        if y + h > b.y + b.h {
            text(
                p,
                x,
                y,
                ui(12.0, 400),
                c(pal.faint),
                "more notes below: copy them as text to see all",
            );
            break;
        }
        let card = rect(b.x + 1.0, y - 6.0, bw - 2.0, h);
        if draw::inside(card, app.pointer) {
            fill(p, card, ca(pal.text, 0.04));
        }
        fill(p, rect(b.x + 1.0, y - 6.0, 2.0, h), c(pal.accent));
        let place = if note.line > 0 {
            txt!("{}:{}", note.path, note.line)
        } else {
            txt!("{}", note.path)
        };
        let used = text_in(
            p,
            x,
            y,
            bw - 150.0,
            mono(12.0, 600),
            c(pal.text),
            place.as_str(),
        );
        text_in(
            p,
            x + used + 10.0,
            y + 0.5,
            bw - used - 80.0,
            ui(12.0, 400),
            c(pal.dim),
            &note.symbol,
        );
        app.hit(card, Act::NoteGo(note.id));
        text(p, b.x + bw - 26.0, y - 2.0, ui(15.0, 500), c(pal.dim), "×");
        app.hit(
            rect(b.x + bw - 36.0, y - 6.0, 34.0, 26.0),
            Act::NoteDelete(note.id),
        );
        let mut ty = y + 21.0;
        for line in note.text.lines().take(6) {
            text_in(p, x, ty, bw - 40.0, ui(13.0, 400), c(pal.text), line);
            ty += 19.0;
        }
        y += h + 8.0;
    }
    app.notes = notes;
}

/// Section title, then rows of "label   value" with an honest state colour.
fn row(p: &mut Paint, app: &App, x: f32, y: f32, w: f32, label: &str, value: &str, tone: u8) {
    let pal = app.pal;
    let color = match tone {
        1 => pal.add,
        2 => pal.warn,
        3 => pal.del,
        4 => pal.faint,
        _ => pal.text,
    };
    text_in(p, x, y, 150.0, ui(12.5, 500), c(pal.dim), label);
    if tone > 0 {
        fill(p, rect(x + 158.0, y + 5.0, 7.0, 7.0), c(color));
    }
    text_in(
        p,
        x + if tone > 0 { 172.0 } else { 158.0 },
        y,
        w - 176.0,
        ui(12.5, 500),
        c(if tone == 4 { pal.dim } else { pal.text }),
        value,
    );
}

fn project(app: &mut App, w: &World, p: &mut Paint, r: Rect) {
    let pal = app.pal;
    let bw = 520.0f32.min(r.w - 20.0);
    let b = rect(
        r.x + r.w - bw,
        r.y + crate::app::TOP - 1.0,
        bw,
        r.h - crate::app::TOP - crate::app::BOTTOM + 2.0,
    );
    sheet(app, p, b);
    let x = b.x + 20.0;
    let cw = bw - 40.0;
    let mut y = b.y + 16.0;
    text_in(p, x, y, cw, ui(16.0, 700), c(pal.text), &w.index.name);
    y += 24.0;
    text_in(p, x, y, cw, mono(11.5, 400), c(pal.dim), &w.index.root);
    y += 30.0;
    let section = |p: &mut Paint, y: &mut f32, title: &str| {
        text(p, x, *y, ui(11.0, 700), c(pal.text), title);
        fill(p, rect(x, *y + 18.0, cw, 1.0), c(pal.line2));
        *y += 26.0;
    };

    section(p, &mut y, "INDEX");
    let s = &w.stats;
    row(
        p,
        app,
        x,
        y,
        cw,
        "status",
        txt!(
            "ready · {} files, {} symbols, {} lines",
            w.index.files.len(),
            w.index.syms.len(),
            w.index.total_lines
        )
        .as_str(),
        1,
    );
    y += 21.0;
    row(
        p,
        app,
        x,
        y,
        cw,
        "this open",
        txt!(
            "{:.0} ms: list {:.0}, cache {:.0}, read and parse {:.0}, resolve {:.0}, layout {:.0}",
            w.ms.iter().sum::<f64>(),
            s.list_ms,
            s.cache_ms,
            s.extract_ms,
            w.ms[1],
            w.ms[2]
        )
        .as_str(),
        0,
    );
    y += 21.0;
    row(
        p,
        app,
        x,
        y,
        cw,
        "cache",
        if s.cache_loaded {
            txt!("{} files reused, {} read again", s.reused, s.parsed)
        } else {
            txt!("none yet: all {} files read", s.parsed)
        }
        .as_str(),
        if s.cache_loaded { 1 } else { 2 },
    );
    y += 21.0;
    row(
        p,
        app,
        x,
        y,
        cw,
        "references",
        txt!(
            "{} resolved, {} too ambiguous to link, {} on outside types",
            w.index.refs.len() + w.index.file_refs.len(),
            w.index.unresolved,
            w.index.external
        )
        .as_str(),
        0,
    );
    y += 21.0;
    row(
        p,
        app,
        x,
        y,
        cw,
        "calls",
        txt!(
            "{} edges · {} dropped by the import check · {} shared helpers",
            w.calls.edges,
            w.calls.dropped,
            w.calls.hub_count
        )
        .as_str(),
        0,
    );
    y += 21.0;
    let git = if !s.git {
        txt!("not a git repository: no history, no review")
    } else if app.history_ready {
        txt!("{} · {} commits", w.index.head, app.commit_count)
    } else {
        txt!("{} · reading history", w.index.head)
    };
    row(
        p,
        app,
        x,
        y,
        cw,
        "git",
        git.as_str(),
        if !s.git {
            4
        } else if app.history_ready {
            1
        } else {
            2
        },
    );
    y += 21.0;
    if w.view.hidden_lines > 0 {
        row(
            p,
            app,
            x,
            y,
            cw,
            "left off the map",
            txt!(
                "{} lines of generated or vendored files",
                w.view.hidden_lines
            )
            .as_str(),
            4,
        );
        y += 21.0;
    }
    y += 12.0;

    section(p, &mut y, "PARSERS");
    for (lang, st) in &w.index.langs {
        if y > b.y + b.h - 220.0 {
            break;
        }
        let abi = w.grammars.iter().find(|(l, _)| l == lang).map(|(_, v)| *v);
        let (value, tone) = if *lang == Lang::Other {
            (
                txt!(
                    "{} files, {} lines · no grammar: shown as plain files",
                    st.files,
                    st.lines
                ),
                4,
            )
        } else if st.failed > 0 {
            (
                txt!(
                    "{} of {} files parsed, {} not (too large or generated) · {} symbols",
                    st.parsed,
                    st.files,
                    st.failed,
                    st.syms
                ),
                2,
            )
        } else {
            (
                txt!(
                    "{} files parsed · {} symbols · tree-sitter ABI {}",
                    st.parsed,
                    st.syms,
                    abi.unwrap_or(0)
                ),
                1,
            )
        };
        row(p, app, x, y, cw, lang.name(), value.as_str(), tone);
        y += 21.0;
    }
    y += 12.0;

    section(p, &mut y, "LANGUAGE SERVERS");
    if app.servers.is_empty() {
        row(p, app, x, y, cw, "servers", "looking on PATH", 2);
        y += 21.0;
    }
    let mut any_found = false;
    for i in 0..app.servers.len() {
        let server = &app.servers[i];
        let (value, tone) = match &server.state {
            State::NotFound => (txt!("not found on PATH"), 4),
            State::Found => {
                any_found = true;
                (txt!("found, not started"), 2)
            }
            State::Answered(ms) => (
                txt!(
                    "started, answered in {ms} ms · {} of {} definitions found",
                    server.answered,
                    server.asked
                ),
                1,
            ),
            State::Failed(e) => (txt!("failed: {e}"), 3),
        };
        row(p, app, x, y, cw, server.name, value.as_str(), tone);
        y += 21.0;
    }
    if any_found {
        text(
            p,
            x + 158.0,
            y + 2.0,
            ui(12.5, 600),
            c(pal.accent),
            "start the ones this repository uses",
        );
        app.hit(rect(x + 150.0, y - 4.0, 280.0, 28.0), Act::StartServers);
        y += 24.0;
    }
    text_in(
        p,
        x,
        y + 2.0,
        cw,
        ui(11.5, 400),
        c(pal.faint),
        "Servers are optional. cmd+click asks one only when the index has no answer.",
    );
    y += 34.0;

    section(p, &mut y, "NOT CONNECTED");
    row(p, app, x, y, cw, "MCP", "not implemented in this build", 4);
    y += 21.0;
    row(
        p,
        app,
        x,
        y,
        cw,
        "live agents",
        "not implemented in this build",
        4,
    );
    y += 30.0;
    text(
        p,
        x,
        y,
        ui(12.5, 600),
        c(pal.accent),
        "read the repository again",
    );
    app.hit(rect(x - 6.0, y - 6.0, 200.0, 30.0), Act::Reindex);
    // numbers that change every frame are set in grid glyphs: shaping fresh text each frame would allocate
    let t = if crate::COUNTING {
        txt!(
            "last frame {:.2} ms, {} allocations",
            app.frame_ms,
            app.allocs
        )
    } else {
        txt!(
            "last frame {:.2} ms (this build does not count allocations)",
            app.frame_ms
        )
    };
    draw::glyphs(
        p,
        x,
        b.y + b.h - 28.0,
        draw::MONO,
        11.0,
        6.6,
        80,
        c(pal.faint),
        t.as_str(),
    );
}

pub fn paint(app: &mut App, p: &mut Paint, r: Rect) {
    if !app.overlay_open() {
        return;
    }
    let Some(world) = app.world.clone() else {
        return;
    };
    if app.jump_open || app.draft.is_some() {
        fill(p, r, ca(app.pal.bg, 0.55));
    }
    if app.project_open {
        project(app, &world, p, r);
    }
    if app.notes_open {
        notes(app, p, r);
    }
    if app.jump_open {
        jump(app, &world, p, r);
    }
    if app.draft.is_some() {
        draft(app, p, r);
    }
}
