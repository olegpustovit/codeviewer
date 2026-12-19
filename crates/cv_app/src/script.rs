//! Driving the real app without a person: a list of steps run once the repository is loaded, then a screenshot
//! or a benchmark. This is how the documentation screenshots, the end-to-end check and the numbers are made.
use crate::app::{App, Panel};
use cv_core::layout::LH;
use cv_core::model::Node;
use cv_index::git;
use pxui::Ui;
use pxui_host::{Graphics, Window};

pub struct Script {
    steps: Vec<String>,
    at: usize,
    shot: Option<String>,
    bench: bool,
    settle: u32,
    pub dark: Option<bool>,
    bench_frame: usize,
    samples: Vec<(usize, f64, u64)>,
    draws: Vec<(usize, f64, u64)>,
    /// The count of re-reads a step waits for, after it changed a file.
    reread: u32,
}

fn find(app: &App, name: &str) -> Option<Node> {
    let w = app.world.as_ref()?;
    if let Some(f) = w.index.file_by_path(name) {
        return Some(Node::File(f));
    }
    if let Some(d) = w.index.dir_by_path(name) {
        return Some(Node::Dir(d));
    }
    let mut hits = Vec::new();
    w.finder.query(name, 1, &mut hits);
    hits.first().map(|h| h.node)
}

impl Script {
    pub fn new(text: &str, shot: Option<String>, bench: bool) -> Script {
        Script {
            steps: text
                .split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            at: 0,
            shot,
            bench,
            settle: 0,
            dark: None,
            bench_frame: 0,
            samples: Vec::new(),
            draws: Vec::new(),
            reread: 0,
        }
    }

    pub fn waiting(&self, app: &App) -> bool {
        app.world.is_none()
            || !app.pending.is_empty()
            || app.change_waiting
            || !app.history_ready
            || app.reindexes < self.reread
            || (app.review_open && app.refs.is_none())
    }

    /// Runs the next steps once the app is ready for them.
    pub fn step(&mut self, app: &mut App, events: &mut Vec<input::Event>) {
        if app.world.is_none() || !app.fitted || !app.history_ready {
            return;
        }
        while self.at < self.steps.len() {
            if app.change_waiting || app.fly.is_some() || app.reindexes < self.reread {
                return;
            }
            let step = self.steps[self.at].clone();
            self.at += 1;
            app.dirty = true;
            self.settle = 0;
            let (cmd, arg) = step.split_once(':').unwrap_or((step.as_str(), ""));
            match cmd {
                "select" => {
                    let node = find(app, arg);
                    app.select(node, true, true);
                }
                "zoom" => {
                    // line height in pixels, about the selection or the middle of the view
                    let px: f64 = arg.parse().unwrap_or(16.0);
                    app.fly = None;
                    let r = app.map_rect();
                    let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                    if let (Some(sel), Some(w)) = (app.sel, app.world.as_ref())
                        && let Some((_, first)) = w.view.box_of(&w.index, sel)
                    {
                        app.cam.x = first.x + first.w / 2.0 - r.w as f64 / app.cam.z / 2.0;
                        app.cam.y = first.y + (first.h / 2.0).min(r.h as f64 / (px / LH) * 0.4)
                            - r.h as f64 / app.cam.z / 2.0;
                    }
                    app.zoom_about(centre, (px / LH) / app.cam.z);
                    app.zooming_until = 0.0;
                }
                "fit" => app.fit(false),
                "panels" => {
                    for p in Panel::ALL {
                        app.panels[p as usize] = arg.split(',').any(|n| n.trim() == p.name());
                    }
                    app.layout(app.size.0, app.size.1);
                    app.fit(false);
                }
                "depth" => app.set_dep(arg.parse().unwrap_or(2), app.dep_dir),
                "flowdepth" => app.perform(crate::app::Act::FlowDepth(arg.parse().unwrap_or(4))),
                "entry" => {
                    if let Some(Node::Sym(s)) = find(app, arg) {
                        app.set_flow_root(s);
                    }
                }
                "jump" => {
                    app.perform(crate::app::Act::Jump);
                    events.push(input::Event::TextInput(arg.to_string()));
                    app.events(&[input::Event::TextInput(arg.to_string())]);
                }
                "review" => app.review(match arg {
                    "working" => git::Change::Working,
                    n => match n.parse() {
                        Ok(n) => git::Change::Commits(n),
                        // the forms the app saves: 'staged', 'unstaged', 'branch main', 'since v1', 'only abc123'
                        Err(_) => git::Change::decode(n).unwrap_or(git::Change::Working),
                    },
                }),
                "append" => {
                    // 'append:path:text' adds a line to a file of the repository and waits for it to be read again
                    if let (Some((path, text)), Some(w)) = (arg.split_once(':'), app.world.as_ref())
                    {
                        let full = w.root.join(path);
                        let mut old = std::fs::read_to_string(&full).unwrap_or_default();
                        old.push_str(text);
                        old.push('\n');
                        if std::fs::write(&full, old).is_ok() {
                            self.reread = app.reindexes + 1;
                        }
                    }
                }
                "stop" => app.go_stop(arg.parse().unwrap_or(0)),
                "project" => app.project_open = true,
                "ranges" => app.perform(crate::app::Act::ReviewPick),
                "notes" => app.notes_open = true,
                "comment" => app.comment_mode = true,
                "note" => {
                    if let Some(sel) = app.sel {
                        app.begin_note(sel, 0);
                        if let Some(d) = app.draft.as_mut() {
                            d.text.push_str(arg);
                        }
                    }
                }
                "savenote" => app.key(input::Key::Enter),
                "dark" => self.dark = Some(true),
                "light" => self.dark = Some(false),
                "key" => {
                    let key = match arg {
                        "left" => input::Key::ArrowLeft,
                        "right" => input::Key::ArrowRight,
                        "tab" => input::Key::Tab,
                        "esc" => input::Key::Escape,
                        "enter" => input::Key::Enter,
                        other => input::Key::KeyChar(other.chars().next().unwrap_or(' ')),
                    };
                    app.key(key);
                }
                "move" | "click" => {
                    if let Some((x, y)) = arg.split_once(',') {
                        let p = (
                            x.trim().parse().unwrap_or(0.0),
                            y.trim().parse().unwrap_or(0.0),
                        );
                        let mut list = vec![input::Event::PointerMoved(p)];
                        if cmd == "click" {
                            list.push(input::Event::PointerPressed(
                                input::MouseButton::LeftButton,
                                p,
                            ));
                            list.push(input::Event::PointerReleased(
                                input::MouseButton::LeftButton,
                                p,
                            ));
                        }
                        app.events(&list);
                    }
                }
                "smartzoom" => {
                    // 'smartzoom:x,y' in window points, or 'smartzoom:@name' at the middle of that file or symbol
                    let at = match arg.strip_prefix('@') {
                        Some(name) => find(app, name).and_then(|node| {
                            let w = app.world.as_ref()?;
                            let (b, _) = w.view.box_of(&w.index, node)?;
                            let r = app.map_rect();
                            Some((
                                r.x + ((b.x + b.w / 2.0 - app.cam.x) * app.cam.z) as f32,
                                r.y + ((b.y + b.h / 2.0 - app.cam.y) * app.cam.z) as f32,
                            ))
                        }),
                        None => arg.split_once(',').map(|(x, y)| {
                            (
                                x.trim().parse().unwrap_or(0.0),
                                y.trim().parse().unwrap_or(0.0),
                            )
                        }),
                    };
                    if let Some(at) = at {
                        app.smart_zoom(at);
                    }
                }
                "wait" => return,
                other => eprintln!("codeviewer: unknown script step '{other}'"),
            }
        }
    }

    /// After a frame: take the screenshot or collect a benchmark sample. Returns true when the run is over.
    pub fn after_frame(
        &mut self,
        app: &mut App,
        graphics: &mut Graphics,
        window: &mut Window,
        ui: &Ui,
        build_ms: f64,
        allocs: u64,
    ) -> Result<bool, String> {
        if let Some(e) = &app.failed {
            return Err(e.clone());
        }
        if self.waiting(app)
            || self.at < self.steps.len()
            || app.fly.is_some()
            || app.src_goal.is_some()
            || !app.fitted
        {
            self.settle = 0;
            return Ok(false);
        }
        self.settle += 1;
        if self.settle < 4 {
            return Ok(false);
        }
        if self.bench {
            return Ok(self.bench(app, build_ms, allocs));
        }
        if let Some(path) = &self.shot {
            let (w, h, px) = graphics
                .screenshot(window, ui)
                .map_err(|e| format!("{e:?}"))?;
            std::fs::write(path, cv_core::png::encode(w, h, &px)).map_err(|e| e.to_string())?;
            let counted = if crate::COUNTING {
                format!("{allocs} allocations")
            } else {
                "allocations not counted".to_string()
            };
            if let (Some(sel), Some(world)) = (app.sel, app.world.as_ref()) {
                println!("selected {}", crate::saved::key_of(&world.index, sel));
            }
            if let Some(world) = app.world.as_ref() {
                println!("symbols {}", world.index.syms.len());
                println!("zoom {:.4}", app.cam.z);
            }
            println!(
                "{path} {w}x{h} frame {build_ms:.2} ms, {counted}, opened {:.0} ms, first map frame {:.0} ms",
                app.opened_ms, app.first_frame_ms
            );
        }
        Ok(true)
    }

    /// Scenes of 120 frames each: still, panning, zooming through every level of detail, and changing the selection.
    fn bench(&mut self, app: &mut App, build_ms: f64, allocs: u64) -> bool {
        const SCENES: [&str; 7] = [
            "still, whole repository",
            "pan, whole repository",
            "zoom in through every level (first time)",
            "zoom in through every level (again)",
            "pan over source text",
            "still, source text",
            "selection changes",
        ];
        const PER: usize = 120;
        let scene = self.bench_frame / PER;
        let k = self.bench_frame % PER;
        app.dirty = true;
        if self.bench_frame > 0 {
            // the first frames of a scene warm caches (glyphs at new sizes): they are reported separately
            self.samples
                .push(((self.bench_frame - 1) / PER, build_ms, allocs));
            self.draws.push((
                (self.bench_frame - 1) / PER,
                app.draw_ms as f64,
                app.draw_allocs,
            ));
        }
        if scene >= SCENES.len() {
            println!(
                "opened in {:.0} ms, first map frame at {:.0} ms",
                app.opened_ms, app.first_frame_ms
            );
            if let Some(w) = app.world.as_ref() {
                println!(
                    "index: scan {:.0} ms, resolve {:.0} ms, layout {:.0} ms, flow {:.0} ms, search {:.0} ms; {} files ({} from cache), {} symbols",
                    w.ms[0],
                    w.ms[1],
                    w.ms[2],
                    w.ms[3],
                    w.ms[4],
                    w.stats.files,
                    w.stats.reused,
                    w.index.syms.len()
                );
            }
            for (i, name) in SCENES.iter().enumerate() {
                let mut ms: Vec<f64> = self
                    .samples
                    .iter()
                    .filter(|s| s.0 == i)
                    .map(|s| s.1)
                    .collect();
                let a: Vec<u64> = self
                    .samples
                    .iter()
                    .filter(|s| s.0 == i)
                    .map(|s| s.2)
                    .collect();
                ms.sort_by(|x, y| x.total_cmp(y));
                let warm = &a[a.len().min(20)..];
                let mut d: Vec<f64> = self
                    .draws
                    .iter()
                    .filter(|s| s.0 == i)
                    .map(|s| s.1)
                    .collect();
                d.sort_by(|x, y| x.total_cmp(y));
                let da = self
                    .draws
                    .iter()
                    .filter(|s| s.0 == i)
                    .skip(20)
                    .map(|s| s.2)
                    .max()
                    .unwrap_or(0);
                if !crate::COUNTING {
                    println!(
                        "(this build does not count allocations: the counts below are not measurements; build with --features counting)"
                    );
                }
                println!(
                    "{name}: present median {:.2} ms, p95 {:.2} ms, max {:.2} ms, allocations after warm-up max {da}",
                    d[d.len() / 2],
                    d[d.len() * 95 / 100],
                    d[d.len() - 1]
                );
                println!(
                    "{name:<32} frame build+paint: median {:.2} ms, p95 {:.2} ms, max {:.2} ms; allocations per frame: median {}, max {} (after the first 20 frames: max {})",
                    ms[ms.len() / 2],
                    ms[ms.len() * 95 / 100],
                    ms[ms.len() - 1],
                    {
                        let mut s = a.clone();
                        s.sort_unstable();
                        s[s.len() / 2]
                    },
                    a.iter().max().unwrap_or(&0),
                    warm.iter().max().unwrap_or(&0)
                );
            }
            return true;
        }
        let r = app.map_rect();
        let centre = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        match scene {
            0 => {
                if k == 0 {
                    app.select(None, false, false);
                    app.fit(false);
                }
            }
            1 => app.cam.x += (if k < PER / 2 { 6.0 } else { -6.0 }) / app.cam.z,
            2 | 3 => {
                let (lo, hi) = app.zoom_limits();
                if k == 0 {
                    app.fit(false);
                }
                app.zoom_about(centre, (hi / lo / 2.2).powf(1.0 / PER as f64));
                app.zooming_until = 0.0;
            }
            4 => app.cam.y += (if k < PER / 2 { 9.0 } else { -9.0 }) / app.cam.z,
            5 => {}
            _ => {
                if let Some(w) = app.world.as_ref() {
                    let n = w.index.syms.len().max(1);
                    let s = ((k * 7919) % n) as u32;
                    app.select(Some(Node::Sym(s)), false, false);
                }
            }
        }
        self.bench_frame += 1;
        false
    }
}
