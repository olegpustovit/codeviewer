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
use cv_index::git::{self, Commit};
use cv_index::lsp;
use cv_index::repo;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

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
    Definition {
        file: PathBuf,
        lang: Lang,
        line: u32,
        character: u32,
    },
    SaveNotes(PathBuf, String),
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
    World(Box<World>),
    History(HashMap<String, (u32, u32, u64)>, u32),
    Source(u32, Box<Source>),
    Diff(Box<DiffResult>),
    Servers(Vec<lsp::Server>),
    Definition(Option<(PathBuf, u32)>),
    Notes(String),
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

/// Runs until the window drops its sender. 'wake' nudges the event loop after every message.
pub fn worker(root: PathBuf, cache: bool, jobs: Receiver<Job>, out: Sender<Msg>, wake: fn()) {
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
    send(Msg::Stage("reading files"));
    match load(&root, cache) {
        Ok(w) => {
            send(Msg::World(Box::new(w)));
        }
        Err(e) => {
            send(Msg::Failed(format!("cannot read {}: {e}", root.display())));
            return;
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    send(Msg::History(
        git::history(&root, now),
        git::commit_count(&root),
    ));
    let mut servers = lsp::Servers::detect(&root);
    send(Msg::Servers(servers.status()));
    while let Ok(job) = jobs.recv() {
        let ok = match job {
            Job::Source(file, path, lang) => {
                let text = std::fs::read(&path)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                send(Msg::Source(file, Box::new(highlight(lang, text))))
            }
            Job::Diff(change) => {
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
            Job::Definition {
                file,
                lang,
                line,
                character,
            } => {
                let found = servers.definition(&file, lang, line, character);
                send(Msg::Servers(servers.status())) && send(Msg::Definition(found))
            }
            Job::SaveNotes(path, text) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&path, text);
                true
            }
            Job::Reindex => match load(&root, true) {
                Ok(w) => send(Msg::World(Box::new(w))),
                Err(e) => send(Msg::Failed(e.to_string())),
            },
        };
        if !ok {
            break;
        }
    }
}
