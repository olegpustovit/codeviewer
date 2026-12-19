//! The state of the window and everything input does to it. Drawing lives in the panel modules; they read this
//! state and leave behind hit rectangles, which the next frame's input is tested against.
use crate::draw::inside;
use crate::saved::{self, Saved};
use crate::world::{DiffResult, Job, Msg, World};
use cv_core::color::Palette;
use cv_core::flow::{self, Chart, Group, Levels, Start};
use cv_core::graph::{Direction, Rel, relations};
use cv_core::layout;
use cv_core::model::{Lang, NONE, Node};
use cv_core::nav::History;
use cv_core::notes::Notes;
use cv_core::review::Change;
use cv_core::search::Hit as Found;
use cv_core::syntax::Source;
use cv_index::agents::Agents;
use cv_index::git;
use cv_index::lsp;
use input::{Event, Key, MouseButton};
use pxui::geom::Rect;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::Sender;

pub const TOP: f32 = 60.0;
pub const BOTTOM: f32 = 34.0;
pub const GUTTER: f32 = 11.0;
pub const ROW: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Panel {
    Tree = 0,
    Map = 1,
    Flow = 2,
    Source = 3,
}

impl Panel {
    pub const ALL: [Panel; 4] = [Panel::Tree, Panel::Map, Panel::Flow, Panel::Source];
    pub fn name(self) -> &'static str {
        ["tree", "map", "flow", "source"][self as usize]
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Region {
    Top,
    Bottom,
    Panel(Panel),
    Overlay,
}

/// What a click on a hit rectangle does.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Toggle(Panel),
    Back,
    Forward,
    Select(Node),
    Gutter(Panel, Panel),
    Jump,
    JumpPick(usize),
    Project,
    Comment,
    NotesList,
    NoteDelete(u64),
    NoteGo(u64),
    NotesCopy,
    Review(git::Change),
    /// Opens the list of change sets a review can start from.
    ReviewPick,
    Stop(usize),
    DepDepth(u8),
    DepDir(Direction),
    FlowDepth(u8),
    Entry(u32),
    GroupMore(Group),
    CellMore(u32, u32),
    TreeToggle(u32),
    StartServers,
    Reindex,
    Fit,
    /// Swallows the click (the body of an overlay).
    Block,
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub r: Rect,
    pub act: Act,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// World point at the top-left of the map panel, and the scale.
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub struct Fly {
    pub from: Camera,
    pub to: Camera,
    pub start: f64,
    pub duration: f64,
}

/// One step of the global history: what was selected, which panels were open, where the flow started.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub sel: Option<Node>,
    pub panels: [bool; 4],
    pub flow_root: u32,
}

#[derive(Clone, Copy)]
pub struct TreeRow {
    pub node: Node,
    pub depth: u16,
    pub open: bool,
}

#[derive(Default)]
pub struct FlowView {
    pub root: u32,
    pub depth: usize,
    pub levels: Levels,
    pub chart: Chart,
    pub start: Option<Start>,
    /// The call path from the root to the selection, when the selection is on the chart.
    pub chain: Vec<u32>,
    /// A cell showing all its functions: (row, column).
    pub expanded: Option<(u32, u32)>,
    pub more: Vec<Group>,
    pub list_scroll: f32,
    pub chart_scroll: (f32, f32),
}

pub struct Draft {
    pub path: String,
    pub line: u32,
    pub symbol: String,
    pub text: String,
}

#[derive(Default, Clone, Copy)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

pub struct Press {
    pub at: (f32, f32),
    pub region: Region,
    pub moved: bool,
    pub gutter: Option<(Panel, Panel)>,
}

pub struct App {
    pub pal: Palette,
    pub world: Option<Rc<World>>,
    pub stage: &'static str,
    pub failed: Option<String>,
    pub jobs: Sender<Job>,
    pub size: (f32, f32),
    pub now: f64,
    pub panels: [bool; 4],
    pub widths: [f32; 4],
    pub rects: [Rect; 4],
    pub hits: Vec<Hit>,
    pub pointer: (f32, f32),
    pub mods: Mods,
    pub press: Option<Press>,
    pub cursor_resize: bool,
    // selection
    pub sel: Option<Node>,
    pub hover: Option<(Node, u32)>,
    pub hover_fn: Option<u32>,
    pub rel: Option<Rel>,
    pub dep_depth: u8,
    pub dep_dir: Direction,
    pub nav: History<Place>,
    // map
    pub cam: Camera,
    pub fly: Option<Fly>,
    pub fitted: bool,
    pub zooming_until: f64,
    /// Where a smart zoom started and what it framed: the next one on the same view goes back.
    pub smart_back: Option<(Camera, Camera)>,
    /// The source panel's accessible name: what is selected, in words. Rewritten when the selection changes.
    pub ax_source: String,
    ax_sel: Option<Option<Node>>,
    /// Set once the window's native gestures deliver pinches, so the plain pinch events are not applied twice.
    pub native_pinch: bool,
    // tree
    pub tree_open: Vec<bool>,
    pub tree_rows: Vec<TreeRow>,
    pub tree_dirty: bool,
    pub tree_scroll: f32,
    pub tree_reveal: bool,
    // flow
    pub flow: FlowView,
    // source
    pub src_file: Option<u32>,
    pub src_scroll: f32,
    pub src_goal: Option<f32>,
    pub src_body: Rect,
    pub src_reveal: Option<u32>,
    pub sources: HashMap<u32, Box<Source>>,
    pub pending: HashSet<u32>,
    // jump
    pub jump_open: bool,
    pub jump_query: String,
    pub jump_hits: Vec<Found>,
    pub jump_cur: usize,
    // notes
    pub notes: Notes,
    pub comment_mode: bool,
    pub draft: Option<Draft>,
    pub notes_open: bool,
    pub copied_at: f64,
    // review
    pub change: Option<Change>,
    pub change_kind: Option<git::Change>,
    pub change_waiting: bool,
    pub commits: Vec<git::Commit>,
    pub commit_count: u32,
    pub route_pos: Option<usize>,
    pub route_scroll: f32,
    // project
    pub project_open: bool,
    pub servers: Vec<lsp::Server>,
    pub history_ready: bool,
    pub opened_ms: f64,
    pub first_frame_ms: f64,
    pub frame_ms: f32,
    pub allocs: u64,
    pub typed: bool,
    pub quit: bool,
    pub last_click: (f64, (f32, f32)),
    pub crumbs: Vec<Node>,
    pub animating: bool,
    pub tree_stack: Vec<(Node, u16)>,
    pub top_right_w: f32,
    /// The width of the map's legend as last drawn.
    pub legend_w: f32,
    /// Region paints so far: the benchmark checks that frames it times really drew.
    pub paints: u64,
    pub draw_ms: f32,
    pub draw_allocs: u64,
    /// Something changed without input (a worker message, a script step): the next frame must be built.
    pub dirty: bool,
    pub src_inserts: Vec<crate::source::Insert>,
    // what is remembered
    /// The state an earlier run saved, waiting for the repository to be read.
    pub pending_state: Option<Saved>,
    /// Review stops marked seen, by name (see saved::stop_key).
    pub seen_keys: Vec<String>,
    /// Whether this window writes its state to disk (a real window does; a screenshot or benchmark run does not).
    pub persist: bool,
    pub saved_text: String,
    pub save_check_at: f64,
    /// The review stop to return to once a change set has been read again.
    pub route_key: Option<String>,
    // review ranges
    pub review_open: bool,
    pub refs: Option<Box<git::Refs>>,
    // agents and what changed on disk
    pub agents: Agents,
    /// Files changed on disk since the window opened: path and when.
    pub touched: Vec<(String, f64)>,
    /// The same, and what agents reported, by file index of the current index: 1 changed on disk, 2 reported by an agent.
    pub marks: HashMap<u32, u8>,
    pub reindexed_at: f64,
    /// How many times the repository was read again after a change on disk.
    pub reindexes: u32,
    // answers
    /// A short line for the status bar and when it was said.
    pub said: (String, f64),
    pub def_fallback: Option<u32>,
    /// Uses of a symbol being stepped through: where, which symbol, who answered.
    pub uses: Vec<(Node, u32)>,
    pub uses_pos: usize,
    pub uses_wait: Option<u32>,
    pub uses_by: &'static str,
}

impl App {
    pub fn new(jobs: Sender<Job>, dark: bool) -> App {
        App {
            pal: Palette::of(dark),
            world: None,
            stage: "starting",
            failed: None,
            jobs,
            size: (1440.0, 900.0),
            now: 0.0,
            panels: [true, true, false, true],
            widths: [250.0, 0.0, 700.0, 560.0],
            rects: [Rect::new(0.0, 0.0, 0.0, 0.0); 4],
            hits: Vec::with_capacity(512),
            pointer: (-1.0, -1.0),
            mods: Mods::default(),
            press: None,
            cursor_resize: false,
            sel: None,
            hover: None,
            hover_fn: None,
            rel: None,
            dep_depth: 2,
            dep_dir: Direction::Both,
            nav: History::new(200),
            cam: Camera {
                x: 0.0,
                y: 0.0,
                z: 0.1,
            },
            fly: None,
            fitted: false,
            zooming_until: 0.0,
            smart_back: None,
            ax_source: String::from("Source: nothing selected"),
            ax_sel: None,
            native_pinch: false,
            tree_open: Vec::new(),
            tree_rows: Vec::new(),
            tree_dirty: true,
            tree_scroll: 0.0,
            tree_reveal: false,
            flow: FlowView {
                root: NONE,
                depth: 4,
                ..FlowView::default()
            },
            src_file: None,
            src_scroll: 0.0,
            src_goal: None,
            src_body: Rect::new(0.0, 0.0, 0.0, 0.0),
            src_reveal: None,
            sources: HashMap::new(),
            pending: HashSet::new(),
            jump_open: false,
            jump_query: String::with_capacity(64),
            jump_hits: Vec::with_capacity(16),
            jump_cur: 0,
            notes: Notes::default(),
            comment_mode: false,
            draft: None,
            notes_open: false,
            copied_at: -10.0,
            change: None,
            change_kind: None,
            change_waiting: false,
            commits: Vec::new(),
            commit_count: 0,
            route_pos: None,
            route_scroll: 0.0,
            project_open: false,
            servers: Vec::new(),
            history_ready: false,
            opened_ms: 0.0,
            first_frame_ms: 0.0,
            frame_ms: 0.0,
            allocs: 0,
            typed: false,
            quit: false,
            last_click: (-10.0, (0.0, 0.0)),
            crumbs: Vec::with_capacity(32),
            animating: false,
            tree_stack: Vec::with_capacity(256),
            top_right_w: 640.0,
            legend_w: 480.0,
            paints: 0,
            draw_ms: 0.0,
            draw_allocs: 0,
            dirty: true,
            src_inserts: Vec::with_capacity(64),
            pending_state: None,
            seen_keys: Vec::new(),
            persist: false,
            saved_text: String::new(),
            save_check_at: 0.0,
            route_key: None,
            review_open: false,
            refs: None,
            agents: Agents::default(),
            touched: Vec::new(),
            marks: HashMap::new(),
            reindexed_at: -10.0,
            reindexes: 0,
            said: (String::new(), -10.0),
            def_fallback: None,
            uses: Vec::new(),
            uses_pos: 0,
            uses_wait: None,
            uses_by: "",
        }
    }

    pub fn hit(&mut self, r: Rect, act: Act) {
        self.hits.push(Hit { r, act });
    }

    fn act_at(&self, p: (f32, f32)) -> Option<Act> {
        self.hits
            .iter()
            .rev()
            .find(|h| inside(h.r, p))
            .map(|h| h.act)
    }

    pub fn region_at(&self, p: (f32, f32)) -> Region {
        if self.overlay_open() {
            return Region::Overlay;
        }
        if p.1 < TOP {
            return Region::Top;
        }
        if p.1 >= self.size.1 - BOTTOM {
            return Region::Bottom;
        }
        for panel in Panel::ALL {
            if self.panels[panel as usize] && inside(self.rects[panel as usize], p) {
                return Region::Panel(panel);
            }
        }
        Region::Top
    }

    pub fn overlay_open(&self) -> bool {
        self.jump_open
            || self.project_open
            || self.notes_open
            || self.review_open
            || self.draft.is_some()
    }

    /// Panel rectangles for a window size: the map takes what the others leave; without the map the last one does.
    pub fn layout(&mut self, w: f32, h: f32) {
        self.size = (w, h);
        let on = self.panels;
        let shown = move || Panel::ALL.into_iter().filter(move |p| on[*p as usize]);
        let flex = if self.panels[Panel::Map as usize] {
            Some(Panel::Map)
        } else {
            shown().next_back()
        };
        let gutters = shown().count().saturating_sub(1) as f32 * GUTTER;
        let mut fixed = 0.0;
        for p in shown() {
            if Some(p) != flex {
                self.widths[p as usize] =
                    self.widths[p as usize].clamp(160.0, (w - gutters - 200.0).max(160.0));
                fixed += self.widths[p as usize];
            }
        }
        // when the fixed panels do not fit, shrink them in proportion
        let room = (w - gutters - 200.0).max(200.0);
        let squeeze = if fixed > room { room / fixed } else { 1.0 };
        let mut x: f32 = 0.0;
        self.rects = [Rect::new(0.0, 0.0, 0.0, 0.0); 4];
        for p in shown() {
            let pw = if Some(p) == flex {
                (w - gutters - fixed * squeeze).max(0.0)
            } else {
                self.widths[p as usize] * squeeze
            };
            self.rects[p as usize] =
                Rect::new(x.round(), TOP, pw.round(), (h - TOP - BOTTOM).max(0.0));
            x += pw + GUTTER;
        }
    }

    // ---- world arrival and derived state

    pub fn receive(&mut self, msg: Msg) {
        match msg {
            Msg::Stage(s) => self.stage = s,
            Msg::Failed(e) => self.failed = Some(e),
            Msg::World(w, refresh) => {
                // a re-index keeps the view: everything is named, then found again in the new index
                let saved = if refresh && self.world.is_some() {
                    self.snapshot()
                } else {
                    self.pending_state.take()
                };
                let source_at = self.src_file.and_then(|f| {
                    let old = self.world.as_ref()?;
                    Some((
                        old.index.files.get(f as usize)?.path.clone(),
                        self.src_scroll,
                    ))
                });
                self.route_key = self.current_stop_key();
                let old = self.world.clone();
                self.tree_open = vec![false; w.index.dirs.len()];
                if let Some(first) = self.tree_open.first_mut() {
                    *first = true;
                }
                self.world = Some(Rc::new(*w));
                self.sources.clear();
                self.pending.clear();
                self.fitted = false;
                self.tree_dirty = true;
                self.rel = None;
                self.change = None;
                self.change_kind = None;
                self.sel = None;
                self.hover = None;
                self.hover_fn = None;
                self.src_file = None;
                self.flow.root = NONE;
                self.flow.levels = Levels::default();
                self.flow.chart = Chart::default();
                self.flow.chain.clear();
                self.flow.expanded = None;
                self.jump_hits.clear();
                self.uses.clear();
                self.uses_wait = None;
                self.def_fallback = None;
                // the history's places are renumbered too
                let new = self.world.clone().unwrap();
                match old {
                    Some(old) if refresh => self.nav.remap(|place| {
                        let again =
                            |n: Node| saved::find(&new.index, &saved::key_of(&old.index, n));
                        Some(Place {
                            sel: match place.sel {
                                Some(n) => Some(again(n)?),
                                None => None,
                            },
                            panels: place.panels,
                            flow_root: match again(Node::Sym(place.flow_root)) {
                                Some(Node::Sym(s)) if place.flow_root != NONE => s,
                                _ => NONE,
                            },
                        })
                    }),
                    _ => self.nav = History::new(200),
                }
                if let Some(s) = saved {
                    self.apply(&s);
                }
                if let Some((path, scroll)) = source_at
                    && self
                        .src_file
                        .is_some_and(|f| new.index.files[f as usize].path == path)
                {
                    self.src_scroll = scroll;
                    self.src_goal = None;
                    self.src_reveal = None;
                }
                if self.flow.root == NONE {
                    self.default_flow_root();
                }
                if refresh {
                    self.reindexed_at = self.now;
                    self.reindexes += 1;
                }
                self.index_marks();
            }
            Msg::State(text) => self.pending_state = Some(Saved::decode(&text)),
            Msg::Refs(r) => self.refs = Some(r),
            Msg::Agents(a) => {
                self.agents = *a;
                self.index_marks();
            }
            Msg::Changed(files, git_moved) => {
                for f in files {
                    self.touched.retain(|(p, _)| *p != f);
                    self.touched.push((f, self.now));
                }
                let extra = self.touched.len().saturating_sub(400);
                self.touched.drain(..extra);
                self.index_marks();
                // a review of uncommitted work follows the files and the staging area
                if let Some(kind) = self.change_kind
                    && kind.live()
                {
                    let _ = git_moved;
                    self.route_key = self.current_stop_key().or(self.route_key.take());
                    let _ = self.jobs.send(Job::Diff(kind));
                }
            }
            Msg::References(found, server) => self.receive_uses(found, server),
            Msg::History(map, commits) => {
                if let Some(w) = self.world.as_mut().and_then(Rc::get_mut) {
                    cv_core::resolve::apply_history(&mut w.index, &map);
                }
                self.commit_count = commits;
                self.history_ready = true;
            }
            Msg::Source(file, src) => {
                self.pending.remove(&file);
                if self.sources.len() > 360 {
                    let keep = self.src_file;
                    self.sources.retain(|f, _| Some(*f) == keep);
                }
                self.sources.insert(file, src);
            }
            Msg::Diff(d) => self.receive_diff(*d),
            Msg::Servers(s) => self.servers = s,
            Msg::Definition(found, server) => {
                let fallback = self.def_fallback.take();
                let place = found.and_then(|(path, line)| self.place_of(&path, line));
                match (place, fallback) {
                    (Some((node, line)), _) => {
                        self.select(Some(node), true, true);
                        self.src_reveal = Some(line);
                        self.say(format!("definition from {server}"));
                    }
                    (None, Some(s)) => {
                        self.select(Some(Node::Sym(s)), true, true);
                        self.say(format!(
                            "definition from the index ({server} had no answer inside this repository)"
                        ));
                    }
                    (None, None) => self.say(format!(
                        "no definition found: {server} had no answer inside this repository, and the index has none"
                    )),
                }
            }
            Msg::Notes(text) => self.notes = Notes::decode(&text),
        }
    }

    fn receive_diff(&mut self, d: DiffResult) {
        self.change_waiting = false;
        let Some(w) = self.world.clone() else { return };
        if !d.ok || self.change_kind != Some(d.change) {
            self.change_kind = None;
            return;
        }
        let mut change = Change::build(&w.index, &w.graph, &w.view, &d.files, &d.untracked);
        for stop in &mut change.stops {
            stop.done = self.seen_keys.contains(&saved::stop_key(&w.index, stop));
        }
        // the same stop stays current when the change set was only read again
        let again = self
            .route_key
            .take()
            .and_then(|key| saved::find(&w.index, &key))
            .and_then(|node| {
                change
                    .route
                    .iter()
                    .position(|&s| change.stops[s as usize].node == node)
            });
        self.commits = d.commits;
        if again.is_none() {
            self.route_scroll = 0.0;
        }
        self.route_pos = again;
        self.change = Some(change);
        self.panels[Panel::Tree as usize] = true;
    }

    fn current_stop_key(&self) -> Option<String> {
        let (w, c) = (self.world.as_ref()?, self.change.as_ref()?);
        let stop = &c.stops[*c.route.get(self.route_pos?)? as usize];
        Some(saved::key_of(&w.index, stop.node))
    }

    /// A status line that stays for a few seconds: which source answered, what was not found.
    pub fn say(&mut self, text: String) {
        self.said = (text, self.now);
    }

    /// The node and one-based line a language server's location names, when it lies inside the repository.
    fn place_of(&self, path: &std::path::Path, line: u32) -> Option<(Node, u32)> {
        let w = self.world.as_ref()?;
        let rel = path
            .strip_prefix(&w.root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let file = w.index.file_by_path(&rel)?;
        let node = w
            .index
            .sym_at_line(file, line + 1)
            .map_or(Node::File(file), Node::Sym);
        Some((node, line + 1))
    }

    /// Which files of the current index changed on disk or were reported by an agent.
    fn index_marks(&mut self) {
        self.marks.clear();
        let Some(w) = self.world.clone() else { return };
        for (path, _) in &self.touched {
            if let Some(f) = w.index.file_by_path(path) {
                self.marks.insert(f, 1);
            }
        }
        for session in &self.agents.sessions {
            for path in &session.files {
                if let Some(f) = w.index.file_by_path(path) {
                    self.marks.insert(f, 2);
                }
            }
        }
    }

    // ---- what is remembered

    pub fn snapshot(&self) -> Option<Saved> {
        let w = self.world.as_ref()?;
        let ix = &w.index;
        Some(Saved {
            panels: Some(self.panels),
            widths: Some(self.widths),
            sel: self.sel.map(|n| saved::key_of(ix, n)).unwrap_or_default(),
            flow_root: if self.flow.root != NONE {
                saved::key_of(ix, Node::Sym(self.flow.root))
            } else {
                String::new()
            },
            flow_depth: self.flow.depth,
            dep: Some((self.dep_depth, self.dep_dir)),
            open: self
                .tree_open
                .iter()
                .enumerate()
                .filter(|(i, open)| **open && *i > 0)
                .map(|(i, _)| ix.dirs[i].path.clone())
                .collect(),
            cam: self.fitted.then_some(self.cam),
            review: self.change_kind,
            seen: self.seen_keys.clone(),
        })
    }

    fn apply(&mut self, s: &Saved) {
        let Some(w) = self.world.clone() else { return };
        let ix = &w.index;
        if let Some(p) = s.panels {
            self.panels = p;
        }
        if let Some(widths) = s.widths {
            self.widths = widths;
        }
        self.layout(self.size.0, self.size.1);
        for path in &s.open {
            if let Some(d) = ix.dir_by_path(path) {
                self.tree_open[d as usize] = true;
            }
        }
        if s.flow_depth > 0 {
            self.flow.depth = s.flow_depth.clamp(1, 8);
        }
        if let Some((depth, dir)) = s.dep {
            self.dep_depth = depth.clamp(1, 6);
            self.dep_dir = dir;
        }
        if let Some(Node::Sym(root)) = saved::find(ix, &s.flow_root) {
            self.set_flow_root(root);
        }
        if let Some(node) = saved::find(ix, &s.sel) {
            self.select(Some(node), false, false);
        }
        if let Some(cam) = s.cam {
            self.cam = cam;
            self.fitted = true;
            self.fly = None;
        }
        self.seen_keys = s.seen.clone();
        if let Some(kind) = s.review {
            self.change = None;
            self.change_kind = Some(kind);
            self.change_waiting = true;
            let _ = self.jobs.send(Job::Diff(kind));
        }
    }

    /// Writes the state when it changed. Checked at most every two seconds, and only on frames that had input,
    /// so an idle or animating window does no work for it; 'now' writes at once (the window is closing).
    pub fn autosave(&mut self, now: bool) {
        if !self.persist || (!now && self.now - self.save_check_at < 2.0) {
            return;
        }
        self.save_check_at = self.now;
        let (Some(s), Some(w)) = (self.snapshot(), self.world.clone()) else {
            return;
        };
        let text = s.encode();
        if text == self.saved_text {
            return;
        }
        let path = crate::world::state_path(&w.root);
        if now {
            crate::world::save(&path, &text);
        } else {
            let _ = self.jobs.send(Job::Save(path, text.clone()));
        }
        self.saved_text = text;
    }

    fn default_flow_root(&mut self) {
        let Some(w) = self.world.clone() else { return };
        let first = w
            .entries
            .iter()
            .find(|(_, list)| !list.is_empty())
            .map(|(_, list)| list[0].sym);
        if let Some(root) = first {
            self.set_flow_root(root);
        }
    }

    pub fn set_flow_root(&mut self, root: u32) {
        let Some(w) = self.world.clone() else { return };
        self.flow.root = root;
        self.flow.levels = w.calls.levels(root, self.flow.depth);
        self.flow.chart = flow::chart(&w.index, &w.view, &w.calls, &self.flow.levels, 14);
        self.flow.expanded = None;
        self.flow.chart_scroll = (0.0, 0.0);
        self.flow_chain();
    }

    fn flow_chain(&mut self) {
        self.flow.chain.clear();
        let (Some(w), Some(Node::Sym(s))) = (self.world.clone(), self.sel) else {
            return;
        };
        if self.flow.levels.dist.contains_key(&s) {
            self.flow.chain = self.flow.levels.chain(&w.calls, s);
        }
    }

    /// The one way the selection changes. 'record' adds a history step; 'fly' moves the map to it.
    pub fn select(&mut self, node: Option<Node>, record: bool, fly: bool) {
        let Some(w) = self.world.clone() else { return };
        self.sel = node;
        self.rel =
            node.map(|n| relations(&w.index, &w.graph, &w.view, n, self.dep_depth, self.dep_dir));
        self.tree_dirty = true;
        self.tree_reveal = true;
        if let Some(n) = node {
            if let Some(file) = w.index.file_of(n) {
                if self.src_file != Some(file) {
                    self.src_file = Some(file);
                    self.src_scroll = 0.0;
                    self.src_goal = None;
                }
                self.src_reveal = Some(match n {
                    Node::Sym(s) => w.index.syms[s as usize].a,
                    _ => 1,
                });
                self.want_source(file);
            }
            // a function elsewhere re-roots the chart at the nearest entry point that reaches it
            if let Node::Sym(s) = n
                && w.index.syms[s as usize].kind.callable()
                && !self.flow.levels.dist.contains_key(&s)
            {
                let start = w.calls.find_start(s, &w.entries);
                let root = start.root;
                self.flow.start = Some(start);
                if root != NONE && root != self.flow.root {
                    self.set_flow_root(root);
                }
            }
            // open the tree down to it
            let mut dir = match n {
                Node::Dir(d) => w.index.dirs[d as usize].parent,
                Node::File(f) => w.index.files[f as usize].dir,
                Node::Sym(s) => w.index.files[w.index.syms[s as usize].file as usize].dir,
            };
            while dir != NONE {
                self.tree_open[dir as usize] = true;
                dir = w.index.dirs[dir as usize].parent;
            }
        }
        self.flow_chain();
        if fly && let Some(n) = node {
            self.fly_to(n);
        }
        if record {
            self.record();
        }
    }

    pub fn record(&mut self) {
        self.nav.push(Place {
            sel: self.sel,
            panels: self.panels,
            flow_root: self.flow.root,
        });
    }

    fn restore(&mut self, place: Place) {
        self.panels = place.panels;
        if place.flow_root != NONE && place.flow_root != self.flow.root {
            self.set_flow_root(place.flow_root);
        }
        self.select(place.sel, false, true);
    }

    pub fn back(&mut self) {
        if let Some(p) = self.nav.back().copied() {
            self.restore(p);
        }
    }

    pub fn forward(&mut self) {
        if let Some(p) = self.nav.forward().copied() {
            self.restore(p);
        }
    }

    pub fn want_source(&mut self, file: u32) {
        if self.sources.contains_key(&file) || self.pending.contains(&file) {
            return;
        }
        let Some(w) = self.world.clone() else { return };
        let f = &w.index.files[file as usize];
        self.pending.insert(file);
        let _ = self
            .jobs
            .send(Job::Source(file, w.root.join(&f.path), f.lang));
    }

    // ---- camera

    pub fn map_rect(&self) -> Rect {
        self.rects[Panel::Map as usize]
    }

    pub fn zoom_limits(&self) -> (f64, f64) {
        let (Some(w), r) = (self.world.clone(), self.map_rect()) else {
            return (0.01, 1.8);
        };
        let root = w.view.root_box();
        let fit = (r.w as f64 / root.w.max(1.0)).min(r.h as f64 / root.h.max(1.0));
        ((fit * 0.5).min(1.8), 1.8)
    }

    pub fn frame_box(&self, b: layout::Rect, fill: f64, max_z: f64) -> Camera {
        let r = self.map_rect();
        let (lo, hi) = self.zoom_limits();
        let z = ((r.w as f64 * fill / b.w.max(1.0)).min(r.h as f64 * fill / b.h.max(1.0)))
            .clamp(lo, hi.min(max_z));
        Camera {
            x: b.x + b.w / 2.0 - r.w as f64 / z / 2.0,
            y: b.y + b.h / 2.0 - r.h as f64 / z / 2.0,
            z,
        }
    }

    pub fn fit(&mut self, animate: bool) {
        let Some(w) = self.world.clone() else { return };
        let to = self.frame_box(w.view.root_box(), 0.96, 1.8);
        if animate {
            self.fly = Some(Fly {
                from: self.cam,
                to,
                start: self.now,
                duration: 0.32,
            });
        } else {
            self.cam = to;
            self.fly = None;
        }
    }

    pub fn fly_to(&mut self, node: Node) {
        let Some(w) = self.world.clone() else { return };
        if !self.panels[Panel::Map as usize] || self.map_rect().w < 10.0 {
            return;
        }
        let Some((bounds, first)) = w.view.box_of(&w.index, node) else {
            return;
        };
        let r = self.map_rect();
        let to = match node {
            Node::Sym(_) => {
                // close enough to read, and the start of the symbol in view
                let z = (r.h as f64 * 0.8 / bounds.h.max(1.0))
                    .min(r.w as f64 * 0.8 / bounds.w.max(1.0))
                    .clamp(0.42, 0.78)
                    .max(self.cam.z.min(1.0));
                let cx = if bounds.w * z <= r.w as f64 {
                    bounds.x + bounds.w / 2.0
                } else {
                    first.x + r.w as f64 / z / 2.0 - 40.0
                };
                let top = if bounds.h * z <= r.h as f64 * 0.9 {
                    bounds.y + bounds.h / 2.0 - r.h as f64 / z / 2.0
                } else {
                    first.y - 60.0 / z
                };
                Camera {
                    x: cx - r.w as f64 / z / 2.0,
                    y: top,
                    z,
                }
            }
            Node::File(_) => self.frame_box(bounds, 0.86, 0.9),
            Node::Dir(_) => self.frame_box(bounds, 0.9, 0.9),
        };
        // already comfortably in view at a readable scale: stay
        let seen = bounds.x >= self.cam.x
            && bounds.y >= self.cam.y
            && bounds.x + bounds.w <= self.cam.x + r.w as f64 / self.cam.z
            && bounds.y + bounds.h <= self.cam.y + r.h as f64 / self.cam.z;
        let readable =
            bounds.h * self.cam.z > r.h as f64 * 0.12 || bounds.w * self.cam.z > r.w as f64 * 0.12;
        if seen && readable {
            return;
        }
        // longer flights for longer trips: 140 to 420 ms
        let travel = ((to.x - self.cam.x).abs() * to.z + (to.y - self.cam.y).abs() * to.z) / 1200.0
            + (to.z / self.cam.z).ln().abs();
        self.fly = Some(Fly {
            from: self.cam,
            to,
            start: self.now,
            duration: (0.14 + travel * 0.09).min(0.42),
        });
    }

    /// Advances animations; returns whether another frame is needed.
    pub fn tick(&mut self, now: f64) -> bool {
        self.now = now;
        let mut again = false;
        if let Some(f) = &self.fly {
            let t = ((now - f.start) / f.duration).clamp(0.0, 1.0);
            let e = t * t * (3.0 - 2.0 * t);
            // scale changes geometrically, and the centre moves in step with it, so the target stays put on screen
            let z = f.from.z * (f.to.z / f.from.z).powf(e);
            let r = self.map_rect();
            let (w, h) = (r.w as f64, r.h as f64);
            let k = if (f.to.z - f.from.z).abs() < 1e-9 {
                e
            } else {
                (1.0 / f.from.z - 1.0 / z) / (1.0 / f.from.z - 1.0 / f.to.z)
            };
            let (c0x, c0y) = (f.from.x + w / f.from.z / 2.0, f.from.y + h / f.from.z / 2.0);
            let (c1x, c1y) = (f.to.x + w / f.to.z / 2.0, f.to.y + h / f.to.z / 2.0);
            let (cx, cy) = (c0x + (c1x - c0x) * k, c0y + (c1y - c0y) * k);
            self.cam = Camera {
                x: cx - w / z / 2.0,
                y: cy - h / z / 2.0,
                z,
            };
            if t >= 1.0 {
                self.cam = f.to;
                self.fly = None;
            } else {
                again = true;
            }
        }
        if let Some(goal) = self.src_goal {
            let d = goal - self.src_scroll;
            if d.abs() < 0.6 {
                self.src_scroll = goal;
                self.src_goal = None;
            } else {
                self.src_scroll += d * 0.32;
                again = true;
            }
        }
        if now < self.zooming_until
            || now - self.copied_at < 1.6
            || now - self.said.1 < 5.0
            || now - self.reindexed_at < 1.2
        {
            again = true;
        }
        again
    }

    /// Keeps the accessible name of the source panel in step with the selection.
    pub fn name_selection(&mut self) {
        if self.ax_sel == Some(self.sel) {
            return;
        }
        let Some(w) = self.world.clone() else { return };
        self.ax_sel = Some(self.sel);
        self.ax_source.clear();
        use std::fmt::Write;
        let _ = match self.sel {
            None => write!(self.ax_source, "Source: nothing selected"),
            Some(Node::Dir(d)) => write!(
                self.ax_source,
                "Source: folder {}",
                w.index.dirs[d as usize].path
            ),
            Some(Node::File(f)) => write!(
                self.ax_source,
                "Source: file {}",
                w.index.files[f as usize].path
            ),
            Some(Node::Sym(s)) => {
                let sym = &w.index.syms[s as usize];
                write!(
                    self.ax_source,
                    "Source: {} in {}, line {}",
                    sym.name, w.index.files[sym.file as usize].path, sym.a
                )
            }
        };
    }

    /// The window's native gestures: a pinch zooms about the fingers, the two-finger double tap is a smart zoom.
    pub fn gestures(&mut self, list: &[pxui_sdl::gesture::Gesture]) {
        use pxui_sdl::gesture::Gesture;
        for gesture in list {
            match *gesture {
                Gesture::Magnify { at, scale, .. } => {
                    self.native_pinch = true;
                    let p = (at.0 as f32, at.1 as f32);
                    if self.region_at(p) == Region::Panel(Panel::Map) {
                        self.zoom_about(p, scale);
                        self.dirty = true;
                    }
                }
                Gesture::SmartMagnify { at } => self.smart_zoom((at.0 as f32, at.1 as f32)),
                _ => {}
            }
        }
    }

    /// Frames what is under a point of the map; again on the framed view, flies back to where it started.
    pub fn smart_zoom(&mut self, p: (f32, f32)) {
        if self.region_at(p) != Region::Panel(Panel::Map) {
            return;
        }
        let Some(w) = self.world.clone() else { return };
        self.dirty = true;
        if let Some((back, framed)) = self.smart_back.take() {
            let still = (self.cam.z / framed.z).ln().abs() < 0.05
                && (self.cam.x - framed.x).abs() * framed.z < 40.0
                && (self.cam.y - framed.y).abs() * framed.z < 40.0;
            if still {
                self.fly = Some(Fly {
                    from: self.cam,
                    to: back,
                    start: self.now,
                    duration: 0.3,
                });
                return;
            }
        }
        let (wx, wy) = self.to_world(p);
        // the thing under the point as drawn now, then the file there, then the symbol: the first that
        // framing would bring closer. With nothing closer to go to, the whole map.
        let shown = w.view.hit(&w.index, wx, wy, self.cam.z).map(|h| h.0);
        let deep = w.view.hit(&w.index, wx, wy, 4.0).map(|h| h.0);
        let file = deep.map(|node| match node {
            Node::Sym(s) => Node::File(w.index.syms[s as usize].file),
            other => other,
        });
        let to = [shown, file, deep]
            .into_iter()
            .flatten()
            .filter_map(|node| w.view.box_of(&w.index, node))
            .map(|(bounds, _)| self.frame_box(bounds, 0.86, 1.2))
            .find(|to| to.z > self.cam.z * 1.15);
        let Some(to) = to else {
            self.fit(true);
            return;
        };
        self.smart_back = Some((self.cam, to));
        self.fly = Some(Fly {
            from: self.cam,
            to,
            start: self.now,
            duration: 0.3,
        });
    }

    pub fn zoom_about(&mut self, p: (f32, f32), factor: f64) {
        let r = self.map_rect();
        let (lo, hi) = self.zoom_limits();
        let z = (self.cam.z * factor).clamp(lo, hi);
        let (px, py) = ((p.0 - r.x) as f64, (p.1 - r.y) as f64);
        let (wx, wy) = (self.cam.x + px / self.cam.z, self.cam.y + py / self.cam.z);
        self.cam = Camera {
            x: wx - px / z,
            y: wy - py / z,
            z,
        };
        self.fly = None;
        self.zooming_until = self.now + 0.12;
    }

    pub fn to_world(&self, p: (f32, f32)) -> (f64, f64) {
        let r = self.map_rect();
        (
            self.cam.x + (p.0 - r.x) as f64 / self.cam.z,
            self.cam.y + (p.1 - r.y) as f64 / self.cam.z,
        )
    }

    // ---- actions

    pub fn toggle(&mut self, panel: Panel) {
        let on = !self.panels[panel as usize];
        if !on && self.panels.iter().filter(|p| **p).count() == 1 {
            return;
        }
        // keep the same world point in the middle of the map while panels come and go
        let r = self.map_rect();
        let centre = (
            self.cam.x + r.w as f64 / self.cam.z / 2.0,
            self.cam.y + r.h as f64 / self.cam.z / 2.0,
        );
        self.panels[panel as usize] = on;
        self.layout(self.size.0, self.size.1);
        let r = self.map_rect();
        if r.w > 0.0 {
            self.cam.x = centre.0 - r.w as f64 / self.cam.z / 2.0;
            self.cam.y = centre.1 - r.h as f64 / self.cam.z / 2.0;
        }
        self.record();
    }

    pub fn set_dep(&mut self, depth: u8, dir: Direction) {
        self.dep_depth = depth.clamp(1, 6);
        self.dep_dir = dir;
        if let (Some(w), Some(n)) = (self.world.clone(), self.sel) {
            self.rel = Some(relations(
                &w.index,
                &w.graph,
                &w.view,
                n,
                self.dep_depth,
                self.dep_dir,
            ));
        }
    }

    pub fn review(&mut self, kind: git::Change) {
        self.review_open = false;
        self.seen_keys.clear();
        self.route_key = None;
        if self.change_kind == Some(kind) {
            self.change_kind = None;
            self.change = None;
            self.change_waiting = false;
            return;
        }
        self.change = None;
        self.change_kind = Some(kind);
        self.change_waiting = true;
        let _ = self.jobs.send(Job::Diff(kind));
    }

    pub fn go_stop(&mut self, pos: usize) {
        let Some(c) = self.change.as_ref() else {
            return;
        };
        let Some(&s) = c.route.get(pos) else { return };
        let stop = &c.stops[s as usize];
        let (node, line) = (stop.node, stop.first_line);
        self.route_pos = Some(pos);
        self.select(Some(node), true, true);
        self.src_reveal = Some(line);
    }

    /// Tab: marks the current stop seen and moves to the next unseen one. Shift+Tab steps back.
    pub fn step_route(&mut self, forward: bool) {
        let Some(c) = self.change.as_mut() else {
            return;
        };
        if !forward {
            let pos = self.route_pos.map_or(0, |p| p.saturating_sub(1));
            self.go_stop(pos);
            return;
        }
        if let Some(pos) = self.route_pos {
            let s = c.route[pos] as usize;
            if self.sel == Some(c.stops[s].node) && !c.stops[s].done {
                c.stops[s].done = true;
                if let Some(w) = self.world.as_ref() {
                    self.seen_keys.push(saved::stop_key(&w.index, &c.stops[s]));
                }
            }
        }
        if let Some(next) = c.next_unseen(self.route_pos) {
            self.go_stop(next);
        }
    }

    pub fn save_notes(&self) {
        if let Some(w) = self.world.clone() {
            let _ = self.jobs.send(Job::Save(
                crate::world::notes_path(&w.root),
                self.notes.encode(),
            ));
        }
    }

    /// Starts a note on whatever was clicked: a line, a function, a file or a place on the map.
    pub fn begin_note(&mut self, node: Node, line: u32) {
        let Some(w) = self.world.clone() else { return };
        let (path, line, symbol) = match node {
            Node::Dir(d) => (w.index.dirs[d as usize].path.clone(), 0, String::new()),
            Node::File(f) => (w.index.files[f as usize].path.clone(), line, String::new()),
            Node::Sym(s) => {
                let sym = &w.index.syms[s as usize];
                (
                    w.index.files[sym.file as usize].path.clone(),
                    if line >= sym.a && line <= sym.b {
                        line
                    } else {
                        sym.a
                    },
                    sym.name.clone(),
                )
            }
        };
        self.draft = Some(Draft {
            path,
            line,
            symbol,
            text: String::new(),
        });
        self.comment_mode = false;
    }

    fn commit_note(&mut self) {
        if let Some(d) = self.draft.take()
            && !d.text.trim().is_empty()
        {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.as_secs());
            self.notes.add(&d.path, d.line, &d.symbol, &d.text, time);
            self.save_notes();
        }
    }

    fn jump_search(&mut self) {
        if let Some(w) = self.world.clone() {
            w.finder.query(&self.jump_query, 14, &mut self.jump_hits);
        }
        self.jump_cur = 0;
    }

    fn jump_go(&mut self, i: usize) {
        if let Some(hit) = self.jump_hits.get(i).copied() {
            self.jump_open = false;
            self.select(Some(hit.node), true, true);
        }
    }

    /// Callers (-1) or callees (+1) of the selected function: the first one, preferring the flow chart's path.
    pub fn step_call(&mut self, dir: i32) {
        let (Some(w), Some(Node::Sym(s))) = (self.world.clone(), self.sel) else {
            return;
        };
        let list = if dir < 0 {
            w.calls.callers(s)
        } else {
            w.calls.callees(s)
        };
        let at = self.flow.chain.iter().position(|&x| x == s);
        let on_chain = at
            .and_then(|i| {
                if dir < 0 {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                }
            })
            .and_then(|i| self.flow.chain.get(i).copied());
        let pick = on_chain
            .filter(|c| list.contains(c))
            .or_else(|| list.first().copied());
        if let Some(t) = pick {
            self.select(Some(Node::Sym(t)), true, true);
        }
    }

    /// Cmd+click on a name: the definition the index resolved for it, else the best match by name, else a language server.
    pub fn go_definition(&mut self, file: u32, line: u32, byte_in_line: u32) {
        let Some(w) = self.world.clone() else { return };
        let Some(src) = self.sources.get(&file) else {
            return;
        };
        let Some((a, b)) = src.word_at(line, byte_in_line) else {
            return;
        };
        let word = &src.text[a as usize..b as usize];
        let mut found = None;
        let mut at = w.index.sym_at_line(file, line);
        while let Some(s) = at {
            found = w
                .graph
                .sym_out
                .of(s)
                .iter()
                .copied()
                .find(|&t| w.index.syms[t as usize].short() == word);
            let parent = w.index.syms[s as usize].parent;
            at = if found.is_none() && parent != NONE {
                Some(parent)
            } else {
                None
            };
        }
        let found = found
            .or_else(|| {
                w.index
                    .file_refs
                    .iter()
                    .find(|r| r.from == file && w.index.syms[r.to as usize].short() == word)
                    .map(|r| r.to)
            })
            .or_else(|| {
                // a definition in this file, then anywhere with exactly this name
                w.index
                    .file_syms(file)
                    .find(|&s| {
                        w.index.syms[s as usize].short() == word
                            && w.index.syms[s as usize].a != line
                    })
                    .or_else(|| {
                        let mut hits = Vec::new();
                        w.finder.query(word, 4, &mut hits);
                        hits.iter().find_map(|h| match h.node {
                            Node::Sym(s) if w.index.syms[s as usize].short() == word => Some(s),
                            _ => None,
                        })
                    })
            });
        // a running language server is asked first; the index's answer stands by in case it has none.
        // A server that is installed but not started is started only when the index has no answer.
        let f = &w.index.files[file as usize];
        let running = self.servers.iter().any(|s| s.serves(f.lang));
        let startable = self.servers.iter().any(|s| {
            s.langs.contains(&f.lang) && s.path.is_some() && matches!(s.state, lsp::State::Found)
        });
        if f.lang != Lang::Other && (running || (found.is_none() && startable)) {
            let character = src.line(line)[..(a - src.line_start(line)) as usize]
                .chars()
                .count() as u32;
            self.def_fallback = found;
            let _ = self.jobs.send(Job::Definition {
                file: w.root.join(&f.path),
                lang: f.lang,
                line: line - 1,
                character,
            });
            return;
        }
        match found {
            Some(s) => {
                self.select(Some(Node::Sym(s)), true, true);
                self.say(format!(
                    "definition from the index (no language server is running for {})",
                    f.lang.name()
                ));
            }
            None => self.say("no definition found for this name".to_string()),
        }
    }

    /// r: the next use of the selected symbol (shift: the previous). A running language server is asked for
    /// them; otherwise, or when it has none, they are the index's references.
    pub fn step_use(&mut self, forward: bool) {
        let Some(w) = self.world.clone() else { return };
        // on an item of the list: move along it
        if !self.uses.is_empty() && self.sel == Some(self.uses[self.uses_pos].0) {
            let n = self.uses.len();
            self.uses_pos = if forward {
                (self.uses_pos + 1) % n
            } else {
                (self.uses_pos + n - 1) % n
            };
            self.go_use();
            return;
        }
        let Some(Node::Sym(s)) = self.sel else {
            self.say("select a function or a type to step through its uses".to_string());
            return;
        };
        let sym = &w.index.syms[s as usize];
        let f = &w.index.files[sym.file as usize];
        let server = self
            .servers
            .iter()
            .find(|x| x.serves(f.lang))
            .map(|x| x.name);
        let column = self.sources.get(&sym.file).and_then(|src| {
            let text = src.line(sym.a);
            text.find(sym.short())
                .map(|b| text[..b].chars().count() as u32)
        });
        if let (Some(server), Some(character)) = (server, column) {
            self.uses_wait = Some(s);
            self.say(format!("asking {server} for the uses of {}", sym.short()));
            let _ = self.jobs.send(Job::References {
                file: w.root.join(&f.path),
                lang: f.lang,
                line: sym.a - 1,
                character,
            });
            return;
        }
        self.index_uses(s, "");
    }

    fn index_uses(&mut self, s: u32, why: &str) {
        let Some(w) = self.world.clone() else { return };
        self.uses = w
            .graph
            .sym_in
            .of(s)
            .iter()
            .map(|&from| (Node::Sym(from), w.index.syms[from as usize].a))
            .collect();
        self.uses_by = "the index";
        self.uses_pos = 0;
        if self.uses.is_empty() {
            self.say(format!(
                "the index has no uses of {}{why}",
                w.index.syms[s as usize].short()
            ));
        } else {
            self.go_use();
        }
    }

    fn receive_uses(
        &mut self,
        found: Option<Vec<(std::path::PathBuf, u32)>>,
        server: &'static str,
    ) {
        let Some(s) = self.uses_wait.take() else {
            return;
        };
        let places: Vec<(Node, u32)> = found
            .iter()
            .flatten()
            .filter_map(|(path, line)| self.place_of(path, *line))
            .collect();
        if places.is_empty() {
            let why = if found.is_some() {
                format!(" ({server} lists none inside this repository)")
            } else {
                format!(" ({server} did not answer)")
            };
            self.index_uses(s, &why);
            return;
        }
        self.uses = places;
        self.uses_by = server;
        self.uses_pos = 0;
        self.go_use();
    }

    fn go_use(&mut self) {
        let Some(&(node, line)) = self.uses.get(self.uses_pos) else {
            return;
        };
        self.select(Some(node), true, true);
        self.src_reveal = Some(line);
        self.say(format!(
            "use {} of {} · from {}",
            self.uses_pos + 1,
            self.uses.len(),
            self.uses_by
        ));
    }

    pub fn perform(&mut self, act: Act) {
        match act {
            Act::Toggle(p) => self.toggle(p),
            Act::Back => self.back(),
            Act::Forward => self.forward(),
            Act::Select(n) => {
                if self.comment_mode {
                    self.begin_note(n, 0);
                } else {
                    self.select(Some(n), true, true);
                }
            }
            Act::Gutter(..) | Act::Block => {}
            Act::Jump => {
                self.jump_open = true;
                self.jump_query.clear();
                self.jump_hits.clear();
            }
            Act::JumpPick(i) => self.jump_go(i),
            Act::Project => self.project_open = !self.project_open,
            Act::Comment => self.comment_mode = !self.comment_mode,
            Act::NotesList => self.notes_open = !self.notes_open,
            Act::NoteDelete(id) => {
                self.notes.remove(id);
                self.save_notes();
            }
            Act::NoteGo(id) => {
                let target = self.notes.get(id).map(|n| (n.path.clone(), n.line));
                if let (Some((path, line)), Some(w)) = (target, self.world.clone()) {
                    let node = match w.index.file_by_path(&path) {
                        Some(f) => Some(
                            w.index
                                .sym_at_line(f, line.max(1))
                                .filter(|_| line > 0)
                                .map_or(Node::File(f), Node::Sym),
                        ),
                        None => w.index.dir_by_path(&path).map(Node::Dir),
                    };
                    if let Some(n) = node {
                        self.notes_open = false;
                        self.select(Some(n), true, true);
                        if line > 0 {
                            self.src_reveal = Some(line);
                        }
                    }
                }
            }
            Act::NotesCopy => {
                let _ = pxui_sdl::clipboard_set_text(&self.notes.as_text());
                self.copied_at = self.now;
            }
            Act::Review(kind) => self.review(kind),
            Act::ReviewPick => {
                self.review_open = !self.review_open;
                if self.review_open {
                    let _ = self.jobs.send(Job::Refs);
                }
            }
            Act::Stop(i) => self.go_stop(i),
            Act::DepDepth(d) => self.set_dep(d, self.dep_dir),
            Act::DepDir(d) => self.set_dep(self.dep_depth, d),
            Act::FlowDepth(d) => {
                self.flow.depth = (d as usize).clamp(1, 8);
                if self.flow.root != NONE {
                    self.set_flow_root(self.flow.root);
                }
            }
            Act::Entry(s) => {
                self.set_flow_root(s);
                self.select(Some(Node::Sym(s)), true, true);
            }
            Act::GroupMore(g) => {
                if let Some(i) = self.flow.more.iter().position(|x| *x == g) {
                    self.flow.more.remove(i);
                } else {
                    self.flow.more.push(g);
                }
            }
            Act::CellMore(r, col) => {
                self.flow.expanded = if self.flow.expanded == Some((r, col)) {
                    None
                } else {
                    Some((r, col))
                }
            }
            Act::TreeToggle(d) => {
                if self.comment_mode {
                    self.begin_note(Node::Dir(d), 0);
                    return;
                }
                // a folder opens on the first click and closes when clicked again while selected
                let was_selected = self.sel == Some(Node::Dir(d));
                let was_open = self.tree_open.get(d as usize).copied().unwrap_or(false);
                self.select(Some(Node::Dir(d)), true, true);
                if let Some(open) = self.tree_open.get_mut(d as usize) {
                    *open = !(was_open && was_selected);
                }
                self.tree_dirty = true;
                self.tree_reveal = false;
            }
            Act::StartServers => {
                if let Some(w) = self.world.clone() {
                    for (lang, _) in &w.index.langs {
                        if *lang != Lang::Other {
                            let _ = self.jobs.send(Job::Start(*lang));
                        }
                    }
                }
            }
            Act::Reindex => {
                self.stage = "reading files";
                let _ = self.jobs.send(Job::Reindex);
            }
            Act::Fit => self.fit(true),
        }
    }

    fn close_overlays(&mut self) -> bool {
        let any = self.overlay_open();
        self.jump_open = false;
        self.project_open = false;
        self.notes_open = false;
        self.review_open = false;
        self.draft = None;
        any
    }

    // ---- input

    fn editing(&mut self) -> Option<&mut String> {
        if let Some(d) = self.draft.as_mut() {
            return Some(&mut d.text);
        }
        self.jump_open.then_some(&mut self.jump_query)
    }

    pub fn wants_text(&self) -> bool {
        self.draft.is_some() || self.jump_open
    }

    fn insert_text(&mut self, s: &str) {
        let jump = self.draft.is_none() && self.jump_open;
        if let Some(t) = self.editing()
            && t.len() + s.len() < 2000
        {
            t.extend(s.chars().filter(|c| !c.is_control()));
        }
        if jump {
            self.jump_search();
        }
    }

    fn scroll(&mut self, p: (f32, f32), dx: f32, dy: f32, wheel: bool) {
        match self.region_at(p) {
            Region::Panel(Panel::Map) => {
                if wheel || self.mods.meta || self.mods.ctrl {
                    self.zoom_about(p, (dy as f64 * if wheel { 0.16 } else { 0.01 }).exp());
                } else {
                    self.cam.x -= dx as f64 / self.cam.z;
                    self.cam.y -= dy as f64 / self.cam.z;
                    self.fly = None;
                }
            }
            Region::Panel(Panel::Tree) => {
                let step = if wheel { dy * 48.0 } else { dy };
                if self.change.is_some() {
                    self.route_scroll = (self.route_scroll - step).max(0.0);
                } else {
                    self.tree_scroll = (self.tree_scroll - step).max(0.0);
                }
            }
            Region::Panel(Panel::Source) => {
                self.src_goal = None;
                self.src_scroll = (self.src_scroll - if wheel { dy * 63.0 } else { dy }).max(0.0);
            }
            Region::Panel(Panel::Flow) => {
                let r = self.rects[Panel::Flow as usize];
                let step = if wheel { dy * 48.0 } else { dy };
                if p.0 < r.x + crate::flow::LIST_W {
                    self.flow.list_scroll = (self.flow.list_scroll - step).max(0.0);
                } else {
                    self.flow.chart_scroll = (
                        (self.flow.chart_scroll.0 - if wheel { 0.0 } else { dx }).max(0.0),
                        (self.flow.chart_scroll.1 - step).max(0.0),
                    );
                }
            }
            _ => {}
        }
    }

    fn click_map(&mut self, p: (f32, f32), double: bool) {
        let Some(w) = self.world.clone() else { return };
        let (wx, wy) = self.to_world(p);
        let hit = w.view.hit(&w.index, wx, wy, self.cam.z);
        match hit {
            Some((node, line)) => {
                if self.comment_mode {
                    self.begin_note(node, line);
                } else {
                    self.select(Some(node), true, double);
                    if line > 0 {
                        self.src_reveal = Some(line);
                    }
                }
            }
            None => self.select(None, true, false),
        }
    }

    fn click_source(&mut self, p: (f32, f32)) {
        let (Some(w), Some(file)) = (self.world.clone(), self.src_file) else {
            return;
        };
        if !inside(self.src_body, p) {
            return;
        }
        let Some(line) = crate::source::line_at(self, p.1) else {
            return;
        };
        if line == 0 || line > w.index.files[file as usize].lines {
            return;
        }
        if self.mods.meta {
            if let Some(byte) = crate::source::byte_at(self, file, line, p.0) {
                self.go_definition(file, line, byte);
            }
            return;
        }
        let node = w
            .index
            .sym_at_line(file, line)
            .map_or(Node::File(file), Node::Sym);
        if self.comment_mode {
            self.begin_note(node, line);
        } else {
            self.select(Some(node), true, true);
            self.src_reveal = None;
        }
    }

    pub fn key(&mut self, key: Key) {
        match key {
            Key::Shift => self.mods.shift = true,
            Key::Ctrl => self.mods.ctrl = true,
            Key::Alt => self.mods.alt = true,
            Key::Meta => self.mods.meta = true,
            _ => {}
        }
        let command = self.mods.meta || self.mods.ctrl;
        if self.wants_text() {
            match key {
                Key::Escape => {
                    self.close_overlays();
                }
                Key::Backspace => {
                    let jump = self.draft.is_none();
                    if let Some(t) = self.editing() {
                        t.pop();
                    }
                    if jump {
                        self.jump_search();
                    }
                }
                Key::Enter => {
                    if self.draft.is_some() {
                        if self.mods.shift {
                            if let Some(d) = self.draft.as_mut() {
                                d.text.push('\n');
                            }
                        } else {
                            self.commit_note();
                        }
                    } else {
                        self.jump_go(self.jump_cur);
                    }
                }
                Key::ArrowDown if self.jump_open => {
                    self.jump_cur = (self.jump_cur + 1).min(self.jump_hits.len().saturating_sub(1))
                }
                Key::ArrowUp if self.jump_open => self.jump_cur = self.jump_cur.saturating_sub(1),
                Key::KeyChar('k') if command => self.jump_open = false,
                Key::KeyChar(ch) if !command && !self.typed => {
                    // no text event came with this key: take the key itself (US layout for shifted keys)
                    let ch = if self.mods.shift { shifted(ch) } else { ch };
                    let mut buf = [0u8; 4];
                    self.insert_text(ch.encode_utf8(&mut buf));
                }
                Key::Space if !self.typed => self.insert_text(" "),
                _ => {}
            }
            return;
        }
        match key {
            Key::Escape => {
                if !self.close_overlays() {
                    if self.comment_mode {
                        self.comment_mode = false;
                    } else if self.sel.is_some() {
                        self.select(None, true, false);
                    }
                }
            }
            Key::KeyChar('k') if command => self.perform(Act::Jump),
            Key::KeyChar('[') if command => self.back(),
            Key::KeyChar(']') if command => self.forward(),
            Key::ArrowLeft if self.mods.alt => self.back(),
            Key::ArrowRight if self.mods.alt => self.forward(),
            Key::ArrowLeft => self.step_call(-1),
            Key::ArrowRight => self.step_call(1),
            Key::Tab => self.step_route(!self.mods.shift),
            Key::KeyChar('r') if !command => self.step_use(!self.mods.shift),
            Key::KeyChar(_) if command => {}
            Key::KeyChar('c') => self.comment_mode = !self.comment_mode,
            Key::KeyChar(d @ '1'..='4') => self.toggle(Panel::ALL[d as usize - '1' as usize]),
            Key::KeyChar('0') => self.fit(true),
            Key::KeyChar(ch) if ch.is_alphabetic() || ch == '_' => {
                // just type: any letter opens the jump with it
                self.perform(Act::Jump);
                let mut buf = [0u8; 4];
                if !self.typed {
                    self.insert_text(ch.encode_utf8(&mut buf));
                }
            }
            _ => {}
        }
    }

    pub fn events(&mut self, events: &[Event]) {
        // when the platform sends text events, they are the text; key characters are only shortcuts then
        self.typed = events.iter().any(|e| matches!(e, Event::TextInput(_)));
        for e in events {
            match e {
                Event::KeyPressed(k) => self.key(*k),
                Event::KeyReleased(k) => match k {
                    Key::Shift => self.mods.shift = false,
                    Key::Ctrl => self.mods.ctrl = false,
                    Key::Alt => self.mods.alt = false,
                    Key::Meta => self.mods.meta = false,
                    _ => {}
                },
                Event::FocusLost => {
                    self.mods = Mods::default();
                    self.press = None;
                }
                Event::TextInput(s) | Event::Paste(s) => {
                    if self.wants_text() && !self.mods.meta {
                        self.insert_text(s);
                    }
                }
                Event::PointerMoved(p) => {
                    let p = (p.0 as f32, p.1 as f32);
                    let (dx, dy) = (p.0 - self.pointer.0, p.1 - self.pointer.1);
                    self.pointer = p;
                    if let Some(press) = self.press.as_mut() {
                        if (p.0 - press.at.0).abs() + (p.1 - press.at.1).abs() > 3.0 {
                            press.moved = true;
                        }
                        let (moved, region, gutter) = (press.moved, press.region, press.gutter);
                        if let Some((left, right)) = gutter {
                            let flex = if self.panels[Panel::Map as usize] {
                                Panel::Map
                            } else {
                                Panel::ALL
                                    .into_iter()
                                    .rev()
                                    .find(|p| self.panels[*p as usize])
                                    .unwrap_or(Panel::Source)
                            };
                            if left != flex && (left as usize) < flex as usize {
                                self.widths[left as usize] += dx;
                            } else if right != flex {
                                self.widths[right as usize] -= dx;
                                if left != flex {
                                    self.widths[left as usize] += dx;
                                }
                            }
                            self.layout(self.size.0, self.size.1);
                        } else if moved && region == Region::Panel(Panel::Map) {
                            self.cam.x -= dx as f64 / self.cam.z;
                            self.cam.y -= dy as f64 / self.cam.z;
                            self.fly = None;
                        }
                    }
                }
                Event::PointerPressed(button, p) => {
                    let p = (p.0 as f32, p.1 as f32);
                    self.pointer = p;
                    match button {
                        MouseButton::MouseX1 => self.back(),
                        MouseButton::MouseX2 => self.forward(),
                        MouseButton::LeftButton => {
                            let gutter = match self.act_at(p) {
                                Some(Act::Gutter(a, b)) => Some((a, b)),
                                _ => None,
                            };
                            self.press = Some(Press {
                                at: p,
                                region: self.region_at(p),
                                moved: false,
                                gutter,
                            });
                        }
                        _ => {}
                    }
                }
                Event::PointerReleased(MouseButton::LeftButton, p) => {
                    let p = (p.0 as f32, p.1 as f32);
                    let Some(press) = self.press.take() else {
                        continue;
                    };
                    if press.moved || press.gutter.is_some() {
                        continue;
                    }
                    let double = self.now - self.last_click.0 < 0.35
                        && (p.0 - self.last_click.1.0).abs() + (p.1 - self.last_click.1.1).abs()
                            < 6.0;
                    self.last_click = (self.now, p);
                    if let Some(act) = self.act_at(p) {
                        self.perform(act);
                        continue;
                    }
                    match press.region {
                        Region::Overlay => {
                            self.close_overlays();
                        }
                        Region::Panel(Panel::Map) => self.click_map(p, double),
                        Region::Panel(Panel::Source) => self.click_source(p),
                        _ => {}
                    }
                }
                Event::Scrolled((x, y)) => self.scroll(self.pointer, *x as f32, *y as f32, true),
                Event::TrackpadScrolled { delta, .. } => {
                    self.scroll(self.pointer, delta.0 as f32, delta.1 as f32, false)
                }
                Event::Pinched(scale) => {
                    if !self.native_pinch
                        && self.region_at(self.pointer) == Region::Panel(Panel::Map)
                    {
                        self.zoom_about(self.pointer, *scale);
                    }
                }
                Event::Closed => self.quit = true,
                _ => {}
            }
        }
        // hover on the map follows the pointer
        self.hover = None;
        if self.press.as_ref().is_none_or(|p| !p.moved)
            && self.region_at(self.pointer) == Region::Panel(Panel::Map)
            && self.act_at(self.pointer).is_none()
            && let Some(w) = self.world.clone()
        {
            let (wx, wy) = self.to_world(self.pointer);
            self.hover = w.view.hit(&w.index, wx, wy, self.cam.z);
        }
        self.cursor_resize = matches!(self.act_at(self.pointer), Some(Act::Gutter(..)))
            || self.press.as_ref().is_some_and(|p| p.gutter.is_some());
    }
}

/// The character a key gives with shift held, on a US layout: the fallback when no text event arrives.
fn shifted(ch: char) -> char {
    const FROM: &str = "1234567890-=[]\\;',./\u{60}";
    const TO: &str = "!@#$%^&*()_+{}|:\"<>?~";
    match FROM.find(ch) {
        Some(i) => TO.as_bytes()[i] as char,
        None => ch.to_ascii_uppercase(),
    }
}
