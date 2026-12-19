//! codeviewer: a read-only, language-agnostic code browser. One window, four panels over one selection.
mod app;
mod chrome;
mod draw;
mod flow;
mod map;
mod overlay;
mod saved;
mod script;
mod source;
mod tree;
mod world;

use app::{App, BOTTOM, Panel, Region, TOP};
use pxui::geom::Rect;
use pxui::{Flags, FontData, FrameIn, Node, Paint, Size, ThemeHandle, Ui, UiDesc};
use pxui_host::{Events, Graphics, Platform, Window};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::channel;
use std::time::Instant;

/// Heap allocations made on this thread so far, in the app and inside libpxui, so "no allocation per frame" is measured rather than
/// assumed. Counted only in a build with the `counting` feature (pxui's counting allocator on both sides of the library boundary).
pub fn allocations() -> u64 {
    mem_sys::local_alloc_count()
}

/// Whether this build counts allocations. When it does not, nothing in the app prints or shows a count.
pub const COUNTING: bool = mem_sys::COUNTING;

fn wake() {
    pxui_sdl::wake();
}

extern "C" fn wake_c() {
    pxui_sdl::wake();
}

const FONTS: [&[u8]; 7] = [
    include_bytes!("../../../assets/fonts/SchibstedGrotesk-Regular.ttf"),
    include_bytes!("../../../assets/fonts/SchibstedGrotesk-Medium.ttf"),
    include_bytes!("../../../assets/fonts/SchibstedGrotesk-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/SchibstedGrotesk-Bold.ttf"),
    include_bytes!("../../../assets/fonts/SplineSansMono-Regular.ttf"),
    include_bytes!("../../../assets/fonts/SplineSansMono-Medium.ttf"),
    include_bytes!("../../../assets/fonts/SplineSansMono-SemiBold.ttf"),
];

fn theme(dark: bool) -> ThemeHandle {
    let pal = cv_core::color::Palette::of(dark);
    let mut tokens = pxui::theme::Tokens::DEFAULT;
    tokens.panel = draw::c(pal.bg);
    tokens.foreground = draw::c(pal.text);
    tokens.control = draw::c(pal.panel);
    tokens.input = draw::c(pal.panel);
    tokens.track = draw::c(pal.line2);
    tokens.accent = draw::c(pal.accent);
    tokens.dark = dark;
    let mut theme = ThemeHandle::from_tokens(tokens);
    theme.animate_swap(false);
    theme
}

impl App {
    fn paint(&mut self, region: Region, p: &mut Paint, r: Rect) {
        self.paints += 1;
        match region {
            Region::Top => chrome::top(self, p, r),
            Region::Bottom => chrome::bottom(self, p, r),
            Region::Panel(Panel::Tree) => tree::paint(self, p, r),
            Region::Panel(Panel::Map) => map::paint(self, p, r),
            Region::Panel(Panel::Flow) => flow::paint(self, p, r),
            Region::Panel(Panel::Source) => source::paint(self, p, r),
            Region::Overlay => overlay::paint(self, p, r),
        }
    }
}

fn region(ui: &mut Ui, app: &Rc<RefCell<App>>, key: &'static str, r: Rect, which: Option<Region>) {
    if r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    // the clip of a node cuts what is inside it, so each region is a clipping box around the node that is drawn on
    ui.stack(
        Node::stack()
            .at(r.x, r.y)
            .w(Size::Px(r.w))
            .h(Size::Px(r.h))
            .flags(Flags::CLIP),
        |ui| {
            let node = ui.node(key, Node::DEFAULT.w(Size::Grow).h(Size::Grow));
            // what VoiceOver reads: each region is a named panel, the source panel carries the selection
            match which {
                Some(Region::Panel(Panel::Source)) => {
                    ui.set_role(&node, pxui::Role::Panel, pxui::A11yStates::NONE);
                    ui.a11y_name(&node, &app.borrow().ax_source);
                }
                Some(Region::Panel(panel)) => {
                    ui.set_role(&node, pxui::Role::Panel, pxui::A11yStates::NONE);
                    ui.a11y_name(
                        &node,
                        match panel {
                            Panel::Tree => "File tree",
                            Panel::Map => "Repository map",
                            Panel::Flow => "Call flow",
                            Panel::Source => "Source",
                        },
                    );
                }
                Some(Region::Top) => {
                    ui.set_role(&node, pxui::Role::Panel, pxui::A11yStates::NONE);
                    ui.a11y_name(&node, "Toolbar");
                }
                _ => {}
            }
            let app = app.clone();
            ui.canvas(&node, move |p, rect| {
                let mut app = app.borrow_mut();
                match which {
                    Some(region) => app.paint(region, p, rect),
                    None => chrome::ground(&mut app, p, rect),
                }
            });
        },
    );
}

fn build(ui: &mut Ui, app: &Rc<RefCell<App>>, w: f32, h: f32) {
    let (rects, panels, resize, again) = {
        let mut a = app.borrow_mut();
        a.layout(w, h);
        a.name_selection();
        a.hits.clear();
        (a.rects, a.panels, a.cursor_resize, a.animating)
    };
    if resize {
        ui.request_cursor(pxui::ui::Cursor::HorizontalResize);
    }
    if again {
        ui.repaint_after(0.0);
    }
    ui.stack(Node::stack().w(Size::Grow).h(Size::Grow), |ui| {
        region(ui, app, "ground", Rect::new(0.0, 0.0, w, h), None);
        for panel in Panel::ALL {
            if panels[panel as usize] {
                region(
                    ui,
                    app,
                    panel.name(),
                    rects[panel as usize],
                    Some(Region::Panel(panel)),
                );
            }
        }
        region(
            ui,
            app,
            "top",
            Rect::new(0.0, 0.0, w, TOP),
            Some(Region::Top),
        );
        region(
            ui,
            app,
            "bottom",
            Rect::new(0.0, h - BOTTOM, w, BOTTOM),
            Some(Region::Bottom),
        );
        region(
            ui,
            app,
            "overlay",
            Rect::new(0.0, 0.0, w, h),
            Some(Region::Overlay),
        );
    });
}

struct Args {
    /// The directory named on the command line, if one was.
    root: Option<PathBuf>,
    shot: Option<String>,
    script: String,
    size: Option<(i64, i64)>,
    dark: Option<bool>,
    cache: bool,
    bench: bool,
    /// Follow file changes even in a run without a window (the tests use it).
    watch: bool,
    /// Read and write the saved view even in a run without a window (the tests use it).
    keep: bool,
}

fn args() -> Args {
    let mut a = Args {
        root: None,
        shot: None,
        script: String::new(),
        size: None,
        dark: None,
        cache: true,
        bench: false,
        watch: false,
        keep: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--shot" => a.shot = it.next(),
            "--script" => a.script = it.next().unwrap_or_default(),
            "--size" => {
                if let Some((w, h)) = it.next().as_deref().and_then(|s| s.split_once('x')) {
                    a.size = Some((w.parse().unwrap_or(1440), h.parse().unwrap_or(900)));
                }
            }
            "--dark" => a.dark = Some(true),
            "--light" => a.dark = Some(false),
            "--no-cache" => a.cache = false,
            "--bench" => a.bench = true,
            "--watch" => a.watch = true,
            "--keep" => a.keep = true,
            "--help" | "-h" => {
                println!(
                    "usage: codeviewer [directory] [--light|--dark] [--no-cache]\n       codeviewer <directory> --shot out.png [--size 1440x900] [--script 'select:name; zoom:12']\n       codeviewer <directory> --bench"
                );
                std::process::exit(0);
            }
            other => a.root = Some(PathBuf::from(other)),
        }
    }
    a
}

fn main() {
    if let Err(e) = run() {
        eprintln!("codeviewer: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let started = Instant::now();
    let args = args();
    mem_sys::set_peer(pxui::library_counter);
    // the per-thread counters are off until the first reset
    mem_sys::local_reset();
    let err = |e: pxui::Error| format!("{e:?}");
    let headless = args.shot.is_some() || args.bench;
    // with no directory named: the one this was started in when it is a repository, else the last one opened
    let last = if headless {
        None
    } else {
        std::fs::read_to_string(world::last_path()).ok()
    };
    let mut last_lines = last.as_deref().unwrap_or("").lines();
    let last_root = last_lines.next().map(PathBuf::from).filter(|p| p.is_dir());
    let last_size = last_lines.next().and_then(|l| {
        let (w, h) = l.split_once(' ')?;
        let (w, h): (i64, i64) = (w.parse().ok()?, h.parse().ok()?);
        ((400..=10000).contains(&w) && (300..=10000).contains(&h)).then_some((w, h))
    });
    let root = match (&args.root, last_root) {
        (Some(root), _) => root.clone(),
        (None, Some(last)) if !cv_index::git::is_repo(std::path::Path::new(".")) => last,
        _ => PathBuf::from("."),
    };
    let size = args.size.or(last_size).unwrap_or((1440, 900));

    // the repository is read on another thread from the first instant; the window opens meanwhile
    let (job_tx, job_rx) = channel();
    let (msg_tx, msg_rx) = channel();
    let live = world::Live {
        watch: !headless || args.watch,
        agents: !headless,
        state: !headless || args.keep,
    };
    let (worker_root, cache) = (root.clone(), args.cache);
    std::thread::Builder::new()
        .name("index".into())
        .spawn(move || world::worker(worker_root, cache, live, job_rx, msg_tx, wake))
        .map_err(|e| e.to_string())?;

    let title = format!(
        "{} — codeviewer",
        root.canonicalize()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default()
    );
    let mut window = Window::open_with(&title, size.0, size.1, !args.bench, headless, true)
        .map_err(|e| format!("{e:?}"))?;
    let fonts = FONTS.map(FontData);
    let mut ui = Ui::new(&UiDesc::DEFAULT.fonts(&fonts)).map_err(err)?;
    let preferences = if headless {
        None
    } else {
        window.preferences(wake_c).ok()
    };
    let system_dark =
        |p: &Option<pxui_sdl::Preferences>| p.as_ref().map(|p| p.snapshot().appearance == 2);
    let mut dark = args.dark.or(system_dark(&preferences)).unwrap_or(false);
    ui.set_theme(&theme(dark)).map_err(err)?;
    let mut graphics = Graphics::open(&mut window, &mut ui).map_err(err)?;
    let mut platform = Platform::default();
    let mut encoded = Events::default();
    let mut events: Vec<input::Event> = Vec::new();
    let app = Rc::new(RefCell::new(App::new(job_tx, dark)));
    app.borrow_mut().persist = !headless || args.keep;
    let mut script = script::Script::new(&args.script, args.shot.clone(), args.bench);

    let mut gestures: Vec<pxui_sdl::gesture::Gesture> = Vec::with_capacity(64);
    let mut accessibility = if headless {
        None
    } else {
        pxui_host::Accessibility::open(&mut window).ok()
    };
    loop {
        events.clear();
        gestures.clear();
        if !platform.pump(&mut window, &mut events).map_err(err)? {
            break;
        }
        if !headless {
            // pinch with its anchor, smart zoom: what the plain events have no shape for
            window.gestures(&mut gestures);
        }
        // the system appearance, unless one was forced
        if args.dark.is_none()
            && let Some(now_dark) = system_dark(&preferences)
            && now_dark != dark
        {
            dark = now_dark;
            ui.set_theme(&theme(dark)).map_err(err)?;
        }
        let (w, h) = window.size();
        let time = window.time();
        {
            let mut a = app.borrow_mut();
            a.pal = cv_core::color::Palette::of(script.dark.unwrap_or(dark));
            while let Ok(msg) = msg_rx.try_recv() {
                if matches!(msg, world::Msg::World(..)) && a.opened_ms == 0.0 {
                    a.opened_ms = started.elapsed().as_secs_f64() * 1e3;
                }
                a.receive(msg);
                a.dirty = true;
            }
            a.now = time;
            a.gestures(&gestures);
            a.events(&events);
            if !events.is_empty() || !gestures.is_empty() {
                a.autosave(false);
            }
            script.step(&mut a, &mut events);
            a.animating = a.tick(time);
            if a.quit {
                break;
            }
        }
        if let Some(forced) = script.dark.take_if(|d| *d != dark) {
            dark = forced;
            ui.set_theme(&theme(dark)).map_err(err)?;
            app.borrow_mut().pal = cv_core::color::Palette::of(dark);
        }
        if std::mem::take(&mut app.borrow_mut().dirty) {
            ui.request_frame();
        }
        let wire = encoded.encode(&events);
        let input = FrameIn::new(w as f32, h as f32)
            .scale(window.scale() as f32)
            .time(time)
            .events(wire);
        if let Some(ax) = accessibility.as_mut() {
            // follows VoiceOver: the tree is built only while it runs (or with PXUI_ACCESSIBILITY=1)
            ax.frame(&mut ui, input.wire.surface);
        }
        let before = allocations();
        let t0 = Instant::now();
        ui.frame(&input, &mut |ui: &mut Ui| {
            build(ui, &app, w as f32, h as f32)
        })
        .map_err(err)?;
        let build_ms = t0.elapsed().as_secs_f64() * 1e3;
        let frame_allocs = allocations() - before;
        platform
            .apply(&mut window, &ui)
            .map_err(|e| format!("{e:?}"))?;
        {
            let mut a = app.borrow_mut();
            a.frame_ms = build_ms as f32;
            a.allocs = frame_allocs;
            if a.world.is_some() && a.first_frame_ms == 0.0 && a.fitted {
                a.first_frame_ms = started.elapsed().as_secs_f64() * 1e3;
            }
            if a.wants_text() {
                // our own text entry: ask the platform for text events while it is open
                let _ = window.set_text_input(Some(((w / 2 - 200, 120, 400, 30), 0)));
            }
        }
        if headless {
            // a benchmark presents every frame, as the real window does: canvas output nobody presents is dropped early
            let mut draw_ms = 0.0;
            if args.bench {
                let t1 = Instant::now();
                let before = allocations();
                graphics.draw(&mut window, &ui, None).map_err(err)?;
                // the time spent waiting for the display's next drawable is not work: leave it out
                draw_ms = (t1.elapsed().as_secs_f64() - graphics.acquire_wall().as_secs_f64())
                    .max(0.0)
                    * 1e3;
                app.borrow_mut().draw_allocs = allocations() - before;
            }
            app.borrow_mut().draw_ms = draw_ms as f32;
            let done = script.after_frame(
                &mut app.borrow_mut(),
                &mut graphics,
                &mut window,
                &ui,
                build_ms,
                frame_allocs,
            )?;
            if done {
                app.borrow_mut().autosave(true);
                break;
            }
            // headless runs do not wait for the display; they wait only for the worker
            if script.waiting(&app.borrow()) {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            continue;
        }
        graphics.draw(&mut window, &ui, None).map_err(err)?;
        window.wait(ui.repaint_at());
    }
    if !headless {
        // what the next start returns to: this repository, this window size, this view
        let mut a = app.borrow_mut();
        a.autosave(true);
        if let Some(w) = a.world.clone() {
            let (w_px, h_px) = window.size();
            world::save(
                &world::last_path(),
                &format!("{}\n{} {}\n", w.root.display(), w_px, h_px),
            );
        }
    }
    Ok(())
}
