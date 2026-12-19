//! The loaded repository and the background thread that reads it. The window thread never touches the disk:
//! it sends jobs and receives finished pieces, each followed by a wake of the event loop.
use cv_core::flow::{Calls, Entry, Group};
use cv_core::graph::Graph;
use cv_core::layout::View;
use cv_core::model::{Index, Lang};
use cv_core::resolve;
use cv_core::review::RawFile;
use cv_core::search::Finder;
use cv_core::syntax::{Source, highlight};
use cv_index::agents::{Agents, Client, Link};
use cv_index::git::{self, Commit};
use cv_index::lsp;
use cv_index::repo;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub struct World {
    pub root: PathBuf,
    pub index: Index,
    pub graph: Graph,
    pub view: View,
    pub calls: Calls,
    pub entries: Vec<(Group, Vec<Entry>)>,
    pub finder: Finder,
    pub stats: repo::Stats,
    pub grammars: Vec<(Lang, usize)>,
    /// Milliseconds: scan (list, cache, parse), resolve, graph and layout, flow, search index.
    pub ms: [f64; 5],
}

pub enum Job {
    Source(u32, PathBuf, Lang),
    Diff(git::Change),
    /// What a review can start from: recent commits, other branches.
    Refs,
    Definition {
        file: PathBuf,
        lang: Lang,
        line: u32,
        character: u32,
    },
    References {
        file: PathBuf,
        lang: Lang,
        line: u32,
        character: u32,
    },
    /// Starts the language server of a language, if one is installed.
    Start(Lang),
    /// Writes a small file of the app's own (notes, window state).
    Save(PathBuf, String),
    Reindex,
}

pub struct DiffResult {
    pub change: git::Change,
    pub files: Vec<RawFile>,
    pub untracked: Vec<String>,
    pub commits: Vec<Commit>,
    pub ok: bool,
}

pub enum Msg {
    Stage(&'static str),
    /// The repository as read; true when it replaces one already shown (a re-index), which keeps the view.
    World(Box<World>, bool),
    History(HashMap<String, (u32, u32, u64)>, u32),
    Source(u32, Box<Source>),
    Diff(Box<DiffResult>),
    Refs(Box<git::Refs>),
    Servers(Vec<lsp::Server>),
    /// A language server's answer, or None when it had none; and the server's name.
    Definition(Option<(PathBuf, u32)>, &'static str),
    References(Option<Vec<(PathBuf, u32)>>, &'static str),
    Notes(String),
    /// The window state saved for this repository by an earlier run.
    State(String),
    Agents(Box<Agents>),
    /// Files whose content changed on disk since they were indexed, and whether git's own state (the index, HEAD) moved.
    Changed(Vec<String>, bool),
    Failed(String),
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn load(root: &std::path::Path, cache: bool) -> std::io::Result<World> {
    let cache_file = cache.then(|| cv_index::cache::cache_path(root));
    let t = Instant::now();
    let scan = repo::scan(root, cache_file.as_deref())?;
    let scan_ms = ms(t);
    let t = Instant::now();
    let index = resolve::resolve(&resolve::Input {
        root: &scan.root.to_string_lossy(),
        name: &scan.name,
        head: &scan.head,
        facts: &scan.facts,
        manifests: &scan.manifests,
    });
    let resolve_ms = ms(t);
    let t = Instant::now();
    let graph = Graph::build(&index);
    let view = View::build(&index, &graph);
    let layout_ms = ms(t);
    let t = Instant::now();
    let calls = Calls::build(&index, &graph);
    let entries = calls.entries(&index, &view);
    let flow_ms = ms(t);
    let t = Instant::now();
    let finder = Finder::build(&index, &graph, &view);
    let find_ms = ms(t);
    Ok(World {
        root: scan.root,
        index,
        graph,
        view,
        calls,
        entries,
        finder,
        stats: scan.stats,
        grammars: cv_index::extract::grammars(),
        ms: [scan_ms, resolve_ms, layout_ms, flow_ms, find_ms],
    })
}

pub fn notes_path(root: &std::path::Path) -> PathBuf {
    cv_index::cache::data_dir("notes").join(format!("{}.notes", cv_index::cache::repo_key(root)))
}

/// Where the window state of one repository is kept between runs.
pub fn state_path(root: &std::path::Path) -> PathBuf {
    cv_index::cache::data_dir("state").join(format!("{}.state", cv_index::cache::repo_key(root)))
}

/// Where the last opened repository and the window's size are kept.
pub fn last_path() -> PathBuf {
    cv_index::cache::data_dir("state").join("last")
}

fn stamp(path: &std::path::Path) -> (u64, u64) {
    match std::fs::metadata(path) {
        Ok(m) => (
            m.modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos() as u64),
            m.len(),
        ),
        Err(_) => (0, 0),
    }
}

/// What the index was read from, as modification stamps: comparing them again says what changed on disk.
/// No file-system notification is used: a pass over two thousand files takes a few milliseconds.
pub struct Watch {
    files: Vec<(String, (u64, u64))>,
    dirs: Vec<(String, u64)>,
    /// git's index and its log of HEAD: staging moves the first, commits and checkouts the second.
    git: Option<[(PathBuf, u64); 2]>,
}

pub struct Seen {
    pub files: Vec<String>,
    /// A file appeared or went away.
    pub shape: bool,
    pub staged: bool,
    pub head: bool,
}

impl Seen {
    pub fn any(&self) -> bool {
        !self.files.is_empty() || self.shape || self.staged || self.head
    }
}

impl Watch {
    pub fn new(root: &std::path::Path, index: &Index) -> Watch {
        let git_dir = git::git_dir(root);
        Watch {
            files: index
                .files
                .iter()
                .map(|f| (f.path.clone(), stamp(&root.join(&f.path))))
                .collect(),
            dirs: index
                .dirs
                .iter()
                .map(|d| (d.path.clone(), stamp(&root.join(&d.path)).0))
                .collect(),
            git: git_dir.map(|g| {
                [g.join("index"), g.join("logs/HEAD")].map(|p| {
                    let at = stamp(&p).0;
                    (p, at)
                })
            }),
        }
    }

    pub fn look(&self, root: &std::path::Path) -> Seen {
        let files = self
            .files
            .iter()
            .filter(|(path, was)| stamp(&root.join(path)) != *was)
            .map(|(path, _)| path.clone())
            .collect();
        let shape = self
            .dirs
            .iter()
            .any(|(path, was)| stamp(&root.join(path)).0 != *was);
        let moved = |i: usize| {
            self.git
                .as_ref()
                .is_some_and(|g| stamp(&g[i].0).0 != g[i].1)
        };
        Seen {
            files,
            shape,
            staged: moved(0),
            head: moved(1),
        }
    }

    /// Takes git's current state as seen, without reading the files again.
    fn settle_git(&mut self) {
        if let Some(g) = self.git.as_mut() {
            for (path, at) in g.iter_mut() {
                *at = stamp(path).0;
            }
        }
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What the worker does besides answering jobs: only a real window asks for these.
#[derive(Clone, Copy)]
pub struct Live {
    /// Re-read the repository when its files change.
    pub watch: bool,
    /// Ask a local agent gateway which agents work here.
    pub agents: bool,
    /// Return to the view this repository was left in.
    pub state: bool,
}

/// Runs until the window drops its sender. 'wake' nudges the event loop after every message.
pub fn worker(
    root: PathBuf,
    cache: bool,
    live: Live,
    jobs: Receiver<Job>,
    out: Sender<Msg>,
    wake: fn(),
) {
    let send = |m: Msg| {
        let ok = out.send(m).is_ok();
        wake();
        ok
    };
    let Ok(root) = root.canonicalize() else {
        send(Msg::Failed(format!("cannot open {}", root.display())));
        return;
    };
    if let Ok(text) = std::fs::read_to_string(notes_path(&root)) {
        send(Msg::Notes(text));
    }
    if live.state
        && let Ok(text) = std::fs::read_to_string(state_path(&root))
    {
        send(Msg::State(text));
    }
    send(Msg::Stage("reading files"));
    let mut watch = match load(&root, cache) {
        Ok(w) => {
            let watch = live.watch.then(|| Watch::new(&root, &w.index));
            send(Msg::World(Box::new(w), false));
            watch
        }
        Err(e) => {
            send(Msg::Failed(format!("cannot read {}: {e}", root.display())));
            return;
        }
    };
    send(Msg::History(
        git::history(&root, now_secs()),
        git::commit_count(&root),
    ));
    let mut servers = lsp::Servers::detect(&root);
    send(Msg::Servers(servers.status()));
    let mut client = if live.agents {
        Client::discover()
    } else {
        None
    };
    let mut agents = Agents::default();
    let mut agents_at = Instant::now() - Duration::from_secs(60);
    if live.agents && client.is_none() {
        send(Msg::Agents(Box::default()));
    }
    let tick = if live.watch || live.agents {
        Duration::from_millis(700)
    } else {
        Duration::from_secs(3600)
    };
    loop {
        let job = match jobs.recv_timeout(tick) {
            Ok(job) => Some(job),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let ok = match job {
            None => {
                let mut ok = true;
                if let Some(wt) = watch.as_mut() {
                    let mut seen = wt.look(&root);
                    if seen.any() {
                        // a burst of writes (a save, a checkout) settles first
                        for _ in 0..8 {
                            std::thread::sleep(Duration::from_millis(90));
                            let again = wt.look(&root);
                            let same = again.files == seen.files;
                            seen = again;
                            if same {
                                break;
                            }
                        }
                        ok = send(Msg::Changed(seen.files.clone(), seen.staged || seen.head));
                        if !seen.files.is_empty() || seen.shape || seen.head {
                            if let Ok(w) = load(&root, true) {
                                *wt = Watch::new(&root, &w.index);
                                ok = ok && send(Msg::World(Box::new(w), true));
                            }
                            if seen.head {
                                ok = ok
                                    && send(Msg::History(
                                        git::history(&root, now_secs()),
                                        git::commit_count(&root),
                                    ));
                            }
                        } else {
                            wt.settle_git();
                        }
                    }
                }
                if live.agents
                    && agents_at.elapsed()
                        >= Duration::from_secs(if client.is_some() { 3 } else { 30 })
                {
                    agents_at = Instant::now();
                    if client.is_none() {
                        client = Client::discover();
                    }
                    let now = match client.as_mut() {
                        Some(c) => c.poll(&root),
                        None => Agents::default(),
                    };
                    // a gateway that stopped answering may have restarted on another port: read its record again
                    if matches!(now.link, Link::Unreachable(_)) {
                        client = None;
                    }
                    if now != agents {
                        agents = now.clone();
                        ok = ok && send(Msg::Agents(Box::new(now)));
                    }
                }
                ok
            }
            Some(Job::Source(file, path, lang)) => {
                let text = std::fs::read(&path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                send(Msg::Source(file, Box::new(highlight(lang, text))))
            }
            Some(Job::Diff(change)) => {
                let d = git::diff(&root, change);
                let ok = d.is_some();
                let d = d.unwrap_or(git::Diff {
                    text: String::new(),
                    commits: Vec::new(),
                    untracked: Vec::new(),
                });
                send(Msg::Diff(Box::new(DiffResult {
                    change,
                    files: cv_core::review::parse_diff(&d.text),
                    untracked: d.untracked,
                    commits: d.commits,
                    ok,
                })))
            }
            Some(Job::Refs) => send(Msg::Refs(Box::new(git::refs(&root)))),
            Some(Job::Definition {
                file,
                lang,
                line,
                character,
            }) => {
                let found = servers.definition(&file, lang, line, character);
                send(Msg::Servers(servers.status()))
                    && send(Msg::Definition(found, servers.name_of(lang)))
            }
            Some(Job::References {
                file,
                lang,
                line,
                character,
            }) => {
                let found = servers.references(&file, lang, line, character);
                send(Msg::Servers(servers.status()))
                    && send(Msg::References(found, servers.name_of(lang)))
            }
            Some(Job::Start(lang)) => {
                servers.start(lang);
                send(Msg::Servers(servers.status()))
            }
            Some(Job::Save(path, text)) => {
                save(&path, &text);
                true
            }
            Some(Job::Reindex) => match load(&root, true) {
                Ok(w) => {
                    if let Some(wt) = watch.as_mut() {
                        *wt = Watch::new(&root, &w.index);
                    }
                    send(Msg::World(Box::new(w), true))
                }
                Err(e) => send(Msg::Failed(e.to_string())),
            },
        };
        if !ok {
            break;
        }
    }
}

/// Writes a small file whole: to a neighbour first, then renamed over, so a crash never leaves half of it.
pub fn save(path: &std::path::Path, text: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}
