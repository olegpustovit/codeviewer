//! A change set laid over the index: which lines of which files changed, grouped into stops (one per top-level
//! symbol or file), sorted into lanes, and ordered into a route that reads contracts first, then logic with
//! callers before callees and each test after its subject, then the rest.
use crate::graph::Graph;
use crate::layout::View;
use crate::model::{Index, Lang, NONE, Node, SymKind};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord, Hash)]
pub enum Lane {
    Contract,
    Logic,
    Test,
    Config,
    Docs,
    Mech,
}

impl Lane {
    pub const ALL: [Lane; 6] = [
        Lane::Contract,
        Lane::Logic,
        Lane::Test,
        Lane::Config,
        Lane::Docs,
        Lane::Mech,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Lane::Contract => "Contracts",
            Lane::Logic => "Logic",
            Lane::Test => "Tests",
            Lane::Config => "Config & build",
            Lane::Docs => "Docs",
            Lane::Mech => "Mechanical",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Lane::Contract => "types and public signatures: read these first",
            Lane::Logic => "new behaviour, callers before callees, each test after its subject",
            Lane::Test => "tests with no changed subject",
            Lane::Mech => "moved, reformatted, imports-only or generated",
            _ => "",
        }
    }
}

/// One hunk of a parsed diff, before it is matched to the index.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct RawFile {
    pub path: String,
    pub status: Option<Status>,
    pub binary: bool,
    /// (new line number, text) of every added line.
    pub added: Vec<(u32, String)>,
    /// (new line number the removal sits before, text) of every removed line.
    pub removed: Vec<(u32, String)>,
}

/// Parses "git diff --unified=0 --no-renames" output.
pub fn parse_diff(text: &str) -> Vec<RawFile> {
    let mut files: Vec<RawFile> = Vec::new();
    let (mut new_line, mut in_hunk) = (0u32, false);
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("diff --git a/") {
            // without renames both sides name the same path: "a/P b/P"
            let p = if rest.len() >= 3 {
                &rest[..(rest.len() - 3) / 2]
            } else {
                rest
            };
            files.push(RawFile {
                path: p.to_string(),
                ..RawFile::default()
            });
            in_hunk = false;
            continue;
        }
        let Some(f) = files.last_mut() else { continue };
        if let Some(h) = line.strip_prefix("@@ ") {
            // @@ -a,b +c,d @@ : with no context, d == 0 means lines were only removed after line c
            let plus = h.split(' ').find(|p| p.starts_with('+')).unwrap_or("+0");
            let mut nums = plus[1..].split(',');
            let start: u32 = nums.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let count: u32 = nums.next().map_or(1, |n| n.parse().unwrap_or(1));
            new_line = if count == 0 { start + 1 } else { start };
            in_hunk = true;
        } else if !in_hunk {
            if line.starts_with("new file mode") {
                f.status = Some(Status::Added);
            } else if line.starts_with("deleted file mode") {
                f.status = Some(Status::Deleted);
            } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
                f.binary = true;
            }
        } else if let Some(t) = line.strip_prefix('+') {
            f.added.push((new_line, t.to_string()));
            new_line += 1;
        } else if let Some(t) = line.strip_prefix('-') {
            f.removed.push((new_line, t.to_string()));
        }
    }
    files
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// The top-level symbol the change is in, or the file for changes outside any symbol.
    pub node: Node,
    pub file: u32,
    pub first_line: u32,
    pub add: u32,
    pub del: u32,
    /// What the change is, and where the route shows it (a test travels with its subject).
    pub lane: Lane,
    pub shown: Lane,
    pub note: String,
    pub is_new: bool,
    /// Callers of this code that the change set did not touch.
    pub unchanged_callers: u32,
    pub done: bool,
}

/// A run of added lines within one stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Added {
    pub a: u32,
    pub b: u32,
    pub stop: u32,
}

/// Lines removed just before a line of the new file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Removed {
    pub line: u32,
    pub stop: u32,
    /// The removed text: a range of Change::removed_text.
    pub text0: u32,
    pub text1: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangedFile {
    pub file: u32,
    pub status: Status,
    pub add: u32,
    pub del: u32,
    pub added: Vec<Added>,
    pub removed: Vec<Removed>,
}

impl ChangedFile {
    pub fn is_added(&self, line: u32) -> bool {
        let i = self.added.partition_point(|r| r.b < line);
        self.added.get(i).is_some_and(|r| r.a <= line)
    }
    /// The removal that sits before a line, if any.
    pub fn removed_before(&self, line: u32) -> Option<&Removed> {
        let i = self.removed.partition_point(|r| r.line < line);
        self.removed.get(i).filter(|r| r.line == line)
    }
}

/// A changed path that has no place on the map: deleted, binary, or not indexed.
#[derive(Clone, Debug, PartialEq)]
pub struct Lost {
    pub path: String,
    pub what: &'static str,
    pub add: u32,
    pub del: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Change {
    pub files: Vec<ChangedFile>,
    /// For every file of the index: its entry in files, or NONE.
    pub slot: Vec<u32>,
    pub stops: Vec<Stop>,
    /// Stops in reading order.
    pub route: Vec<u32>,
    pub removed_text: Vec<String>,
    pub lost: Vec<Lost>,
    /// Per symbol: whether the change touches it (or a symbol inside it).
    pub sym_changed: Vec<bool>,
    /// Unchanged files that call changed code.
    pub ripple: Vec<u32>,
    pub unchanged_callers: u32,
    pub add: u32,
    pub del: u32,
    pub districts: u32,
}

fn file_lane(index: &Index, file: u32) -> Lane {
    let f = &index.files[file as usize];
    if f.generated {
        return Lane::Mech;
    }
    if f.lang == Lang::Other {
        let ext = f
            .name
            .rsplit_once('.')
            .map_or("", |(_, e)| e)
            .to_ascii_lowercase();
        return match ext.as_str() {
            "md" | "txt" | "rst" | "adoc" => Lane::Docs,
            "metal" | "comp" | "frag" | "vert" | "glsl" | "wgsl" | "sql" | "css" | "html" => {
                Lane::Logic
            }
            _ => Lane::Config,
        };
    }
    if f.test { Lane::Test } else { Lane::Logic }
}

fn wiring_only(line: &str) -> bool {
    const STARTS: [&str; 12] = [
        "use ",
        "pub use ",
        "pub mod ",
        "mod ",
        "import ",
        "from ",
        "#include",
        "package ",
        "export * ",
        "export {",
        "extern crate ",
        "pub(crate) use ",
    ];
    line.is_empty()
        || matches!(line, "}" | "{" | ")" | "(" | "};" | ");")
        || STARTS.iter().any(|s| line.starts_with(s))
}

impl Change {
    pub fn file(&self, file: u32) -> Option<&ChangedFile> {
        self.files.get(*self.slot.get(file as usize)? as usize)
    }
    pub fn touches(&self, node: Node) -> bool {
        match node {
            Node::Sym(s) => self.sym_changed.get(s as usize).copied().unwrap_or(false),
            Node::File(f) => self.file(f).is_some(),
            Node::Dir(_) => false,
        }
    }
    pub fn stop_of(&self, node: Node) -> Option<u32> {
        self.route
            .iter()
            .copied()
            .find(|&s| self.stops[s as usize].node == node)
    }
    pub fn seen(&self) -> usize {
        self.stops.iter().filter(|s| s.done).count()
    }
    pub fn lines_left(&self) -> u32 {
        self.stops
            .iter()
            .filter(|s| !s.done)
            .map(|s| s.add + s.del)
            .sum()
    }
    /// The next stop not yet seen after a route position, wrapping; None when all are seen.
    pub fn next_unseen(&self, pos: Option<usize>) -> Option<usize> {
        let n = self.route.len();
        let from = pos.map_or(0, |p| p + 1);
        (0..n)
            .map(|k| (from + k) % n)
            .find(|&j| !self.stops[self.route[j] as usize].done)
    }

    /// Lays parsed diff files over the index. Untracked files count as wholly added.
    pub fn build(
        index: &Index,
        graph: &Graph,
        view: &View,
        raw: &[RawFile],
        untracked: &[String],
    ) -> Change {
        let mut c = Change {
            slot: vec![NONE; index.files.len()],
            sym_changed: vec![false; index.syms.len()],
            ..Change::default()
        };
        let mut stop_of: HashMap<Node, u32> = HashMap::new();
        let mut added_text: Vec<Vec<String>> = Vec::new();
        let mut removed_by_stop: Vec<Vec<String>> = Vec::new();
        let whole: Vec<RawFile> = untracked
            .iter()
            .filter_map(|p| {
                let f = index.file_by_path(p)?;
                Some(RawFile {
                    path: p.clone(),
                    status: Some(Status::Added),
                    binary: false,
                    added: (1..=index.files[f as usize].lines)
                        .map(|l| (l, "+".to_string()))
                        .collect(),
                    removed: Vec::new(),
                })
            })
            .collect();
        for rf in raw.iter().chain(&whole) {
            let (add, del) = (rf.added.len() as u32, rf.removed.len() as u32);
            c.add += add;
            c.del += del;
            let status = rf.status.unwrap_or(Status::Modified);
            let file = index.file_by_path(&rf.path).filter(|f| view.shows(*f));
            let Some(file) = file.filter(|_| status != Status::Deleted) else {
                let what = if status == Status::Deleted {
                    "deleted"
                } else if rf.binary {
                    "binary"
                } else {
                    "not on the map"
                };
                c.lost.push(Lost {
                    path: rf.path.clone(),
                    what,
                    add,
                    del,
                });
                continue;
            };
            if c.slot[file as usize] != NONE {
                continue;
            }
            let lines = index.files[file as usize].lines;
            let mut stop_for = |c: &mut Change, line: u32| -> u32 {
                let line = line.clamp(1, lines);
                let node = match index.sym_at_line(file, line) {
                    Some(s) => {
                        let mut x = s;
                        loop {
                            c.sym_changed[x as usize] = true;
                            let p = index.syms[x as usize].parent;
                            if p == NONE {
                                break;
                            }
                            x = p;
                        }
                        Node::Sym(x)
                    }
                    None => Node::File(file),
                };
                *stop_of.entry(node).or_insert_with(|| {
                    c.stops.push(Stop {
                        node,
                        file,
                        first_line: line,
                        add: 0,
                        del: 0,
                        lane: Lane::Logic,
                        shown: Lane::Logic,
                        note: String::new(),
                        is_new: false,
                        unchanged_callers: 0,
                        done: false,
                    });
                    c.stops.len() as u32 - 1
                })
            };
            let mut cf = ChangedFile {
                file,
                status,
                add,
                del,
                added: Vec::new(),
                removed: Vec::new(),
            };
            for (line, text) in &rf.added {
                let st = stop_for(&mut c, *line);
                added_text.resize(c.stops.len(), Vec::new());
                c.stops[st as usize].add += 1;
                added_text[st as usize].push(text.trim().to_string());
                match cf.added.last_mut() {
                    Some(run) if run.b + 1 == *line && run.stop == st => run.b = *line,
                    _ => cf.added.push(Added {
                        a: *line,
                        b: *line,
                        stop: st,
                    }),
                }
            }
            for (line, text) in &rf.removed {
                let at = (*line).clamp(1, lines);
                let st = stop_for(&mut c, at);
                removed_by_stop.resize(c.stops.len(), Vec::new());
                c.stops[st as usize].del += 1;
                removed_by_stop[st as usize].push(text.trim().to_string());
                c.removed_text.push(text.clone());
                let n = c.removed_text.len() as u32;
                match cf.removed.last_mut() {
                    Some(r) if r.line == at => r.text1 = n,
                    _ => cf.removed.push(Removed {
                        line: at,
                        stop: st,
                        text0: n - 1,
                        text1: n,
                    }),
                }
            }
            if rf.added.is_empty() && rf.removed.is_empty() {
                let st = stop_for(&mut c, 1);
                let s = &mut c.stops[st as usize];
                s.note = if rf.binary {
                    "binary"
                } else {
                    "mode or metadata only"
                }
                .to_string();
                s.lane = Lane::Mech;
                s.shown = Lane::Config; // marker: forced mechanical, resolved below
            }
            cf.added.sort_by_key(|r| r.a);
            cf.removed.sort_by_key(|r| r.line);
            c.slot[file as usize] = c.files.len() as u32;
            c.files.push(cf);
        }

        added_text.resize(c.stops.len(), Vec::new());
        removed_by_stop.resize(c.stops.len(), Vec::new());
        // lanes
        for (i, st) in c.stops.iter_mut().enumerate() {
            let forced = st.lane == Lane::Mech && st.shown == Lane::Config;
            let mut lane = file_lane(index, st.file);
            let mut a: Vec<&str> = added_text[i]
                .iter()
                .map(String::as_str)
                .filter(|l| !l.is_empty())
                .collect();
            let mut d: Vec<&str> = removed_by_stop[i]
                .iter()
                .map(String::as_str)
                .filter(|l| !l.is_empty())
                .collect();
            a.sort_unstable();
            d.sort_unstable();
            let status = c.files[c.slot[st.file as usize] as usize].status;
            let untracked_whole =
                !a.is_empty() && a.iter().all(|l| *l == "+") && status == Status::Added;
            if forced {
                lane = Lane::Mech;
            } else if !a.is_empty() && a == d {
                lane = Lane::Mech;
                st.note = "moved or reformatted: same lines before and after".to_string();
            } else if a.is_empty() && d.is_empty() {
                lane = Lane::Mech;
                st.note = "whitespace only".to_string();
            } else if lane == Lane::Logic || lane == Lane::Test {
                match st.node {
                    Node::Sym(s) => {
                        let sym = &index.syms[s as usize];
                        let cf = &c.files[c.slot[st.file as usize] as usize];
                        if sym.test || index.files[st.file as usize].test {
                            lane = Lane::Test;
                        } else if sym.kind.is_type() {
                            lane = Lane::Contract;
                        } else if sym.public && cf.is_added(sym.a) && st.del > 0 {
                            lane = Lane::Contract;
                            st.note = "public signature changed".to_string();
                        } else if matches!(sym.kind, SymKind::Impl | SymKind::Mod) {
                            let members = index
                                .file_syms(st.file)
                                .filter(|&k| {
                                    index.syms[k as usize].parent == s && c.sym_changed[k as usize]
                                })
                                .count();
                            if members > 0 {
                                st.note = format!(
                                    "{members} member{} changed",
                                    if members > 1 { "s" } else { "" }
                                );
                            }
                        }
                    }
                    _ => {
                        let has_syms = !index.file_syms(st.file).is_empty();
                        if has_syms
                            && !untracked_whole
                            && a.iter().chain(&d).all(|l| wiring_only(l))
                        {
                            lane = Lane::Mech;
                            st.note = "imports and module wiring only".to_string();
                        } else if has_syms {
                            st.note = "top-level code".to_string();
                        }
                    }
                }
            }
            st.lane = lane;
            st.shown = lane;
            st.is_new = match st.node {
                Node::Sym(s) => st.del == 0 && st.add >= index.syms[s as usize].lines(),
                _ => status == Status::Added,
            };
        }

        // callers the change did not touch
        let mut ripple = vec![false; index.files.len()];
        for s in 0..index.syms.len() as u32 {
            if !c.sym_changed[s as usize] || index.syms[s as usize].test {
                continue;
            }
            let top = index.top_of(s);
            let stop = stop_of.get(&Node::Sym(top)).copied();
            if stop.is_some_and(|st| c.stops[st as usize].lane == Lane::Mech) {
                continue;
            }
            // count against the innermost changed symbol only
            if index
                .file_syms(index.syms[s as usize].file)
                .any(|k| index.syms[k as usize].parent == s && c.sym_changed[k as usize])
            {
                continue;
            }
            for &caller in graph.sym_in.of(s) {
                let cfile = index.syms[caller as usize].file;
                if c.sym_changed[caller as usize]
                    || !view.shows(cfile)
                    || index.top_of(caller) == top
                {
                    continue;
                }
                c.unchanged_callers += 1;
                if let Some(st) = stop {
                    c.stops[st as usize].unchanged_callers += 1;
                }
                if c.slot[cfile as usize] == NONE {
                    ripple[cfile as usize] = true;
                }
            }
        }
        c.ripple = (0..index.files.len() as u32)
            .filter(|f| ripple[*f as usize])
            .collect();

        // what each stop calls among the other stops
        let n = c.stops.len();
        let outs: Vec<Vec<u32>> = (0..n)
            .map(|i| {
                let Node::Sym(top) = c.stops[i].node else {
                    return Vec::new();
                };
                let mut out: Vec<u32> = Vec::new();
                for k in index.file_syms(c.stops[i].file) {
                    if k != top && index.top_of(k) != top {
                        continue;
                    }
                    for &t in graph.sym_out.of(k) {
                        if let Some(&st) = stop_of.get(&Node::Sym(index.top_of(t)))
                            && st as usize != i
                            && !out.contains(&st)
                        {
                            out.push(st);
                        }
                    }
                }
                out
            })
            .collect();
        let positions: Vec<(i64, i64, u32)> = c
            .stops
            .iter()
            .map(|s| {
                let v = view.file(s.file);
                (
                    v.map_or(0, |v| v.y as i64),
                    v.map_or(0, |v| v.x as i64),
                    s.first_line,
                )
            })
            .collect();
        let pos = |st: u32| positions[st as usize];
        // each test rides behind the first changed subject it calls
        let mut tests_of: HashMap<u32, Vec<u32>> = HashMap::new();
        let mut paired = vec![false; n];
        for i in 0..n {
            if c.stops[i].lane != Lane::Test {
                continue;
            }
            if let Some(&subject) = outs[i]
                .iter()
                .find(|&&o| matches!(c.stops[o as usize].lane, Lane::Logic | Lane::Contract))
            {
                tests_of.entry(subject).or_default().push(i as u32);
                paired[i] = true;
            }
        }
        // logic in story order: depth-first from the stops no other changed logic calls
        let logic: Vec<u32> = (0..n as u32)
            .filter(|&i| c.stops[i as usize].lane == Lane::Logic)
            .collect();
        let mut called = vec![false; n];
        for &i in &logic {
            for &o in &outs[i as usize] {
                if c.stops[o as usize].lane == Lane::Logic {
                    called[o as usize] = true;
                }
            }
        }
        let mut by_pos = logic.clone();
        by_pos.sort_by_key(|&s| pos(s));
        let mut ordered: Vec<u32> = Vec::new();
        let mut seen = vec![false; n];
        let mut stack: Vec<u32> = Vec::new();
        let roots = by_pos
            .iter()
            .copied()
            .filter(|&s| !called[s as usize])
            .chain(by_pos.iter().copied());
        for root in roots.collect::<Vec<_>>() {
            stack.push(root);
            while let Some(s) = stack.pop() {
                if seen[s as usize] {
                    continue;
                }
                seen[s as usize] = true;
                ordered.push(s);
                ordered.extend(tests_of.get(&s).into_iter().flatten().copied());
                let mut next: Vec<u32> = outs[s as usize]
                    .iter()
                    .copied()
                    .filter(|&o| c.stops[o as usize].lane == Lane::Logic && !seen[o as usize])
                    .collect();
                next.sort_by_key(|&o| std::cmp::Reverse(pos(o)));
                stack.extend(next);
            }
        }
        for lane in Lane::ALL {
            let list: Vec<u32> = if lane == Lane::Logic {
                ordered.clone()
            } else {
                let mut list: Vec<u32> = (0..n as u32)
                    .filter(|&i| c.stops[i as usize].lane == lane && !paired[i as usize])
                    .collect();
                if lane == Lane::Contract {
                    let fan = |s: u32| match c.stops[s as usize].node {
                        Node::Sym(x) => graph.sym_in.of(x).len(),
                        _ => 0,
                    };
                    list.sort_by_key(|&s| (std::cmp::Reverse(fan(s)), pos(s)));
                    list = list
                        .into_iter()
                        .flat_map(|s| {
                            std::iter::once(s)
                                .chain(tests_of.get(&s).into_iter().flatten().copied())
                        })
                        .collect();
                } else {
                    list.sort_by_key(|&s| pos(s));
                }
                list
            };
            for s in list {
                c.stops[s as usize].shown = lane;
                c.route.push(s);
            }
        }
        let mut districts: Vec<u32> = c
            .files
            .iter()
            .filter_map(|f| view.unit_of(f.file))
            .collect();
        districts.sort_unstable();
        districts.dedup();
        c.districts = districts.len() as u32;
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::testing::{F, build};

    const DIFF: &str = "diff --git a/api/handler.go b/api/handler.go\nindex 1..2 100644\n--- a/api/handler.go\n+++ b/api/handler.go\n@@ -3,2 +3,3 @@ func Handle() {\n-\told()\n-\tgone()\n+\tstore.LoadAll()\n+\tnewer()\n+\tmore()\n@@ -30,1 +30,0 @@\n-import \"x\"\ndiff --git a/store/store.go b/store/store.go\n--- a/store/store.go\n+++ b/store/store.go\n@@ -2 +2 @@\n-\treturn 1\n+\treturn 2\ndiff --git a/store/types.go b/store/types.go\n--- a/store/types.go\n+++ b/store/types.go\n@@ -2,0 +3 @@\n+\tName string\ndiff --git a/store/store_test.go b/store/store_test.go\n--- a/store/store_test.go\n+++ b/store/store_test.go\n@@ -2 +2 @@\n-\tx\n+\ty\ndiff --git a/old name.go b/old name.go\ndeleted file mode 100644\n--- a/old name.go\n+++ /dev/null\n@@ -1,2 +0,0 @@\n-package x\n-func Gone() {}\ndiff --git a/README.md b/README.md\n--- a/README.md\n+++ b/README.md\n@@ -1 +1 @@\n-# Old\n+# New\ndiff --git a/logo.png b/logo.png\nBinary files a/logo.png and b/logo.png differ\n";

    fn fixture() -> (Index, Graph, View) {
        let index = build(
            vec![
                F::new("api/handler.go", 40)
                    .package("api")
                    .import("example.com/app/store", "store")
                    .sym("Handle", SymKind::Fn, 1, 10)
                    .call("store.LoadAll")
                    .sym("Other", SymKind::Fn, 12, 20)
                    .call("store.LoadAll"),
                F::new("store/store.go", 30)
                    .package("store")
                    .sym("LoadAll", SymKind::Fn, 1, 10)
                    .sym("unused", SymKind::Fn, 12, 20),
                F::new("store/types.go", 30)
                    .package("store")
                    .sym("Record", SymKind::Struct, 1, 10),
                F::new("store/store_test.go", 30)
                    .package("store")
                    .sym("TestLoadAll", SymKind::Fn, 1, 10)
                    .call("LoadAll"),
                F::new("README.md", 10),
            ],
            &[crate::facts::Manifest {
                dir: String::new(),
                kind: crate::facts::ManifestKind::Go,
                name: "example.com/app".to_string(),
            }],
        );
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        (index, graph, view)
    }

    #[test]
    fn a_diff_parses_into_added_and_removed_lines_per_file() {
        let raw = parse_diff(DIFF);
        assert_eq!(raw.len(), 7);
        assert_eq!(raw[0].path, "api/handler.go");
        assert_eq!(
            raw[0].added.iter().map(|a| a.0).collect::<Vec<_>>(),
            [3, 4, 5]
        );
        assert_eq!(
            raw[0].removed.iter().map(|a| a.0).collect::<Vec<_>>(),
            [3, 3, 31]
        );
        assert_eq!(raw[4].path, "old name.go");
        assert_eq!(raw[4].status, Some(Status::Deleted));
        assert!(raw[6].binary);
        assert_eq!(raw[2].added, [(3, "\tName string".to_string())]);
    }

    #[test]
    fn the_route_reads_contracts_then_callers_before_callees_with_tests_after_their_subject() {
        let (index, graph, view) = fixture();
        let c = Change::build(&index, &graph, &view, &parse_diff(DIFF), &[]);
        let names: Vec<(&str, Lane)> = c
            .route
            .iter()
            .map(|&s| {
                (
                    index.label(c.stops[s as usize].node),
                    c.stops[s as usize].shown,
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("Record", Lane::Contract),
                ("Handle", Lane::Logic),
                ("LoadAll", Lane::Logic),
                ("TestLoadAll", Lane::Logic),
                ("README.md", Lane::Docs),
                ("handler.go", Lane::Mech)
            ],
            "{names:?}"
        );
        assert_eq!(c.stops[c.route[3] as usize].lane, Lane::Test);
        assert_eq!((c.add, c.del), (7, 8));
        assert_eq!(
            c.lost
                .iter()
                .map(|l| (l.path.as_str(), l.what))
                .collect::<Vec<_>>(),
            [("old name.go", "deleted"), ("logo.png", "binary")]
        );
    }

    #[test]
    fn changed_lines_and_untouched_callers_are_known() {
        let (index, graph, view) = fixture();
        let c = Change::build(&index, &graph, &view, &parse_diff(DIFF), &[]);
        let handler = c
            .file(index.file_by_path("api/handler.go").unwrap())
            .unwrap();
        assert!(handler.is_added(3) && handler.is_added(5) && !handler.is_added(6));
        let removed = handler.removed_before(3).unwrap();
        assert_eq!(
            &c.removed_text[removed.text0 as usize..removed.text1 as usize],
            ["\told()", "\tgone()"]
        );
        assert!(handler.removed_before(4).is_none());
        // Other calls LoadAll and was not changed
        let load = c
            .stops
            .iter()
            .find(|s| index.label(s.node) == "LoadAll")
            .unwrap();
        assert_eq!(load.unchanged_callers, 1);
        assert_eq!(c.unchanged_callers, 1);
        assert!(
            c.touches(load.node)
                && !c.touches(Node::File(index.file_by_path("README.md").unwrap() + 100))
        );
        assert!(
            c.ripple.is_empty(),
            "the caller's file is itself part of the change"
        );
        assert_eq!(c.districts, 3);
    }

    #[test]
    fn untracked_files_are_new_and_seen_stops_are_skipped() {
        let (index, graph, view) = fixture();
        let mut c = Change::build(
            &index,
            &graph,
            &view,
            &[],
            &["store/types.go".to_string(), "nowhere.bin".to_string()],
        );
        assert_eq!(c.route.len(), 2, "{:?}", c.stops);
        let record = c
            .stops
            .iter()
            .position(|s| index.label(s.node) == "Record")
            .unwrap();
        assert!(c.stops[record].is_new);
        assert_eq!(c.stops[record].lane, Lane::Contract);
        assert_eq!(c.next_unseen(None), Some(0));
        let first = c.route[0] as usize;
        c.stops[first].done = true;
        assert_eq!(c.next_unseen(Some(0)), Some(1));
        let second = c.route[1] as usize;
        c.stops[second].done = true;
        assert_eq!(c.next_unseen(Some(1)), None);
        assert_eq!((c.seen(), c.lines_left()), (2, 0));
    }
}
