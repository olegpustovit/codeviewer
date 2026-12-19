//! Entry points and how execution spreads from one of them: the call graph (name references between callables,
//! kept only where the caller's file can see the target when the repository's imports allow checking), shared
//! helpers that are counted but not followed, the entry point groups, breadth-first levels and the nearest entry.
use crate::graph::Graph;
use crate::layout::View;
use crate::model::*;
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Calls {
    out: Vec<Vec<u32>>,
    inn: Vec<Vec<u32>>,
    pub hub: Vec<bool>,
    pub hub_count: u32,
    pub hub_at: usize,
    /// Whether enough cross-package calls agree with imports for the import check to be trusted.
    pub gated: bool,
    /// Per symbol: something refers to it without being a believed call: a call from a file that does not import
    /// it, a use as a value, a mention from top-level code.
    doubted: Vec<bool>,
    pub dropped: u32,
    pub edges: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Programs,
    Http,
    Commands,
    Uncalled,
}

impl Group {
    pub const ALL: [Group; 4] = [
        Group::Programs,
        Group::Http,
        Group::Commands,
        Group::Uncalled,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Group::Programs => "Programs",
            Group::Http => "HTTP handlers",
            Group::Commands => "Commands",
            Group::Uncalled => "Nothing calls these",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub sym: u32,
    /// Functions reachable from it, and the districts they lie in.
    pub reach: u32,
    pub units: u32,
    pub score: f32,
}

const HTTP: [&str; 18] = [
    "http.ResponseWriter",
    "*http.Request",
    "ServeHTTP",
    "NextRequest",
    "(req,",
    "(req:",
    "(req)",
    "(request,",
    "(request:",
    "gin.Context",
    "echo.Context",
    "fiber.Ctx",
    "HttpRequest",
    "HttpResponse",
    "axum::",
    "actix_web",
    "Request<",
    "HttpServletRequest",
];
const CLI: [&str; 7] = [
    "cobra.Command",
    "clap::",
    "argparse",
    "ArgMatches",
    "commander",
    "yargs",
    "flag.FlagSet",
];

fn callable(index: &Index, s: u32) -> bool {
    index.syms[s as usize].kind.callable()
}

impl Calls {
    pub fn build(index: &Index, graph: &Graph) -> Calls {
        let n = index.syms.len();
        // can file a see file b: same file, same directory, or an import of the file or of a directory above it
        let sees = |fa: u32, fb: u32| -> bool {
            if fa == fb || index.files[fa as usize].dir == index.files[fb as usize].dir {
                return true;
            }
            graph.import_out[fa as usize].iter().any(|&t| match t {
                Node::File(f) => f == fb,
                Node::Dir(d) => {
                    let mut x = index.files[fb as usize].dir;
                    loop {
                        if x == d {
                            return true;
                        }
                        if x == 0 || x == NONE {
                            return false;
                        }
                        x = index.dirs[x as usize].parent;
                    }
                }
                Node::Sym(_) => false,
            })
        };
        let mut raw: Vec<(u32, u32, bool)> = Vec::new();
        let (mut pass, mut total) = (0u32, 0u32);
        for a in 0..n as u32 {
            if !callable(index, a) {
                continue;
            }
            let fa = index.syms[a as usize].file;
            for &b in graph.sym_out.of(a) {
                if a == b || !callable(index, b) {
                    continue;
                }
                let fb = index.syms[b as usize].file;
                // a call linked through the receiver's type or a qualifier needs no import to be believed
                let ok = sees(fa, fb) || index.sure.binary_search(&(a, b)).is_ok();
                if fa != fb && index.files[fa as usize].dir != index.files[fb as usize].dir {
                    total += 1;
                    pass += ok as u32;
                }
                raw.push((a, b, ok));
            }
        }
        let gated = total > 0 && pass as f64 / total as f64 > 0.45;
        let mut calls = Calls {
            out: vec![Vec::new(); n],
            inn: vec![Vec::new(); n],
            hub: vec![false; n],
            doubted: vec![false; n],
            gated,
            ..Calls::default()
        };
        for (a, b, ok) in raw {
            if gated && !ok {
                calls.dropped += 1;
                calls.doubted[b as usize] = true;
                continue;
            }
            calls.out[a as usize].push(b);
            calls.inn[b as usize].push(a);
            calls.edges += 1;
        }
        // a function passed as a value, or named from top-level code (a macro body, a table), is used too
        for r in index.refs.iter().chain(&index.file_refs) {
            if r.from != r.to {
                calls.doubted[r.to as usize] = true;
            }
        }
        let mut fan: Vec<usize> = calls.inn.iter().map(Vec::len).filter(|&l| l > 0).collect();
        fan.sort_unstable();
        calls.hub_at = fan
            .get((fan.len() as f64 * 0.995) as usize)
            .copied()
            .unwrap_or(24)
            .max(24);
        for s in 0..n {
            if calls.inn[s].len() >= calls.hub_at {
                calls.hub[s] = true;
                calls.hub_count += 1;
            }
        }
        calls
    }
    pub fn callees(&self, s: u32) -> &[u32] {
        &self.out[s as usize]
    }
    pub fn callers(&self, s: u32) -> &[u32] {
        &self.inn[s as usize]
    }

    fn reach(
        &self,
        index: &Index,
        view: &View,
        s: u32,
        cap: usize,
        seen: &mut [u32],
        stamp: u32,
        queue: &mut Vec<u32>,
        units: &mut Vec<u32>,
    ) -> (u32, u32) {
        queue.clear();
        units.clear();
        queue.push(s);
        seen[s as usize] = stamp;
        let mut i = 0;
        while i < queue.len() && queue.len() < cap {
            for &t in &self.out[queue[i] as usize] {
                if seen[t as usize] == stamp || self.hub[t as usize] {
                    continue;
                }
                seen[t as usize] = stamp;
                queue.push(t);
                if let Some(u) = view.unit_of(index.syms[t as usize].file)
                    && !units.contains(&u)
                {
                    units.push(u);
                }
            }
            i += 1;
        }
        (queue.len() as u32 - 1, units.len() as u32)
    }

    /// The entry points by group, each group ranked by how far and how widely execution spreads from it.
    pub fn entries(&self, index: &Index, view: &View) -> Vec<(Group, Vec<Entry>)> {
        let mut groups: HashMap<Group, Vec<u32>> = HashMap::new();
        for (i, o) in index.syms.iter().enumerate() {
            let f = &index.files[o.file as usize];
            if !o.kind.callable()
                || o.test
                || f.test
                || f.generated
                || !view.shows(o.file)
                || self.out[i].is_empty()
            {
                continue;
            }
            let callers = self.inn[i].len();
            let script = f.path.ends_with("build.rs")
                || f.path.split('/').any(|p| {
                    matches!(
                        p,
                        "benches" | "bench" | "examples" | "example" | "testdata" | "fixtures"
                    )
                });
            let group = if o.short() == "main" {
                if f.path.ends_with("build.rs") {
                    continue;
                }
                Group::Programs
            } else if callers <= 2 && HTTP.iter().any(|p| o.sig.contains(p)) {
                Group::Http
            } else if callers <= 2 && CLI.iter().any(|p| o.sig.contains(p)) {
                Group::Commands
            } else if callers == 0
                && (o.public || o.depth == 0)
                && !script
                && !index.maybe_called.get(i).copied().unwrap_or(false)
                && !self.doubted[i]
                && !answers_an_interface(index, o)
            {
                Group::Uncalled
            } else {
                continue;
            };
            groups.entry(group).or_default().push(i as u32);
        }
        if let Some(other) = groups.get_mut(&Group::Uncalled)
            && other.len() > 500
        {
            other.sort_by(|&a, &b| {
                self.out[b as usize]
                    .len()
                    .cmp(&self.out[a as usize].len())
                    .then(a.cmp(&b))
            });
            other.truncate(500);
        }
        let mut seen = vec![0u32; index.syms.len()];
        let (mut queue, mut units) = (Vec::new(), Vec::new());
        let mut stamp = 0;
        let mut out = Vec::new();
        for g in Group::ALL {
            let Some(ids) = groups.get(&g) else { continue };
            let mut ranked: Vec<Entry> = ids
                .iter()
                .map(|&sym| {
                    stamp += 1;
                    let (reach, units) = self.reach(
                        index, view, sym, 1500, &mut seen, stamp, &mut queue, &mut units,
                    );
                    Entry {
                        sym,
                        reach,
                        units,
                        score: units as f32 * (2.0 + reach as f32).ln(),
                    }
                })
                .filter(|e| e.reach > 0)
                .collect();
            ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.sym.cmp(&b.sym)));
            if !ranked.is_empty() {
                out.push((g, ranked));
            }
        }
        out
    }

    /// Breadth-first levels from 'root' out to 'depth' calls; shared helpers are counted per level, not entered.
    pub fn levels(&self, root: u32, depth: usize) -> Levels {
        let mut dist: HashMap<u32, u32> = HashMap::new();
        dist.insert(root, 0);
        let mut cols = vec![vec![root]];
        let mut hubs = vec![0u32];
        let mut frontier = vec![root];
        let mut seen_hubs: Vec<u32> = Vec::new();
        for d in 1..=depth as u32 {
            if frontier.is_empty() {
                break;
            }
            let mut next = Vec::new();
            seen_hubs.clear();
            for &a in &frontier {
                for &t in &self.out[a as usize] {
                    if self.hub[t as usize] {
                        if !seen_hubs.contains(&t) {
                            seen_hubs.push(t);
                        }
                        continue;
                    }
                    if dist.contains_key(&t) {
                        continue;
                    }
                    dist.insert(t, d);
                    next.push(t);
                }
            }
            cols.push(next.clone());
            hubs.push(seen_hubs.len() as u32);
            frontier = next;
        }
        Levels {
            root,
            dist,
            cols,
            hubs,
        }
    }

    /// The entry point nearest above 'pick' (fewest calls; then the better ranked), else the topmost caller found.
    pub fn find_start(&self, pick: u32, groups: &[(Group, Vec<Entry>)]) -> Start {
        let mut rank: HashMap<u32, (usize, usize, Group)> = HashMap::new();
        for (gi, (g, es)) in groups.iter().enumerate() {
            for (i, e) in es.iter().enumerate() {
                rank.entry(e.sym).or_insert((gi, i, *g));
            }
        }
        let mut dist: HashMap<u32, u32> = HashMap::new();
        dist.insert(pick, 0);
        let mut queue = vec![pick];
        let mut best: Option<(u32, u32, (usize, usize, Group))> = None;
        let mut top: Option<(u32, u32)> = None;
        let mut i = 0;
        while i < queue.len() && queue.len() < 6000 {
            let x = queue[i];
            let d = dist[&x];
            i += 1;
            if x != pick
                && let Some(&r) = rank.get(&x)
                && best.is_none_or(|(_, bd, br)| d < bd || (d == bd && (r.0, r.1) < (br.0, br.1)))
            {
                best = Some((x, d, r));
            }
            let callers: &[u32] =
                if (x == pick || !self.hub[x as usize]) && !self.hub[pick as usize] {
                    &self.inn[x as usize]
                } else {
                    &[]
                };
            if callers.is_empty() {
                if x != pick && top.is_none_or(|(_, td)| d > td) {
                    top = Some((x, d));
                }
                continue;
            }
            if d >= 8 {
                continue;
            }
            for &c in callers {
                if let std::collections::hash_map::Entry::Vacant(e) = dist.entry(c) {
                    e.insert(d + 1);
                    queue.push(c);
                }
            }
        }
        if let Some((root, d, r)) = best {
            return Start {
                root,
                distance: d,
                group: (r.1 >= 6).then_some(r.2),
            };
        }
        if let Some((root, d)) = top {
            return Start {
                root,
                distance: d,
                group: None,
            };
        }
        Start {
            root: pick,
            distance: 0,
            group: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub root: u32,
    pub distance: u32,
    /// The group to expand in the list when the entry is not among its first six.
    pub group: Option<Group>,
}

#[derive(Clone, Debug, Default)]
pub struct Levels {
    pub root: u32,
    pub dist: HashMap<u32, u32>,
    /// New functions per number of calls from the root; cols[0] is the root.
    pub cols: Vec<Vec<u32>>,
    pub hubs: Vec<u32>,
}

impl Levels {
    pub fn total(&self) -> usize {
        self.dist.len() - 1
    }
    /// One call path from the root to 'pick' inside these levels (root first), or empty when it is not reached.
    pub fn chain(&self, calls: &Calls, pick: u32) -> Vec<u32> {
        let Some(&d) = self.dist.get(&pick) else {
            return Vec::new();
        };
        let mut chain = vec![pick];
        let mut cur = pick;
        for want in (0..d).rev() {
            let Some(&p) = calls
                .callers(cur)
                .iter()
                .find(|&&x| self.dist.get(&x) == Some(&want))
            else {
                break;
            };
            chain.push(p);
            cur = p;
        }
        chain.reverse();
        chain
    }
}

/// One district's row of the chart: which functions it contributes at each number of calls from the start.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub unit: u32,
    pub first: u32,
    pub count: u32,
    pub cells: Vec<Vec<u32>>,
}

/// A chart cell: (column, row).
pub type Cell = (u32, u32);

#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub rows: Vec<Row>,
    /// Rows that did not fit: how many districts, how many functions, and their functions per column.
    pub rest_units: u32,
    pub rest_count: u32,
    pub rest_cells: Vec<u32>,
    /// Calls between cells of adjacent columns: ((row, col), (row, col)) -> count.
    pub links: Vec<(Cell, Cell, u32)>,
    pub units: u32,
}

pub fn chart(index: &Index, view: &View, calls: &Calls, levels: &Levels, max_rows: usize) -> Chart {
    let mut rows: Vec<Row> = Vec::new();
    let mut row_of: HashMap<u32, usize> = HashMap::new();
    for (d, col) in levels.cols.iter().enumerate() {
        for &s in col {
            let Some(u) = view.unit_of(index.syms[s as usize].file) else {
                continue;
            };
            let r = *row_of.entry(u).or_insert_with(|| {
                rows.push(Row {
                    unit: u,
                    first: d as u32,
                    count: 0,
                    cells: vec![Vec::new(); levels.cols.len()],
                });
                rows.len() - 1
            });
            rows[r].count += 1;
            rows[r].cells[d].push(s);
        }
    }
    rows.sort_by(|a, b| {
        a.first
            .cmp(&b.first)
            .then(b.count.cmp(&a.count))
            .then(a.unit.cmp(&b.unit))
    });
    let mut chart = Chart {
        units: rows.len() as u32,
        rest_cells: vec![0; levels.cols.len()],
        ..Chart::default()
    };
    if rows.len() > max_rows.max(2) {
        let mut by_count: Vec<(u32, u32)> = rows.iter().map(|r| (r.count, r.unit)).collect();
        by_count.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        let keep: Vec<u32> = by_count
            .iter()
            .take(max_rows.max(2) - 1)
            .map(|x| x.1)
            .collect();
        rows.retain(|r| {
            if keep.contains(&r.unit) {
                return true;
            }
            chart.rest_units += 1;
            chart.rest_count += r.count;
            for (d, c) in r.cells.iter().enumerate() {
                chart.rest_cells[d] += c.len() as u32;
            }
            false
        });
    }
    let mut cell_of: HashMap<u32, (u32, u32)> = HashMap::new();
    for (i, r) in rows.iter().enumerate() {
        for (d, c) in r.cells.iter().enumerate() {
            for &s in c {
                cell_of.insert(s, (i as u32, d as u32));
            }
        }
    }
    let mut links: HashMap<(Cell, Cell), u32> = HashMap::new();
    for (&a, &d) in &levels.dist {
        let Some(&ca) = cell_of.get(&a) else { continue };
        for &t in calls.callees(a) {
            if levels.dist.get(&t) != Some(&(d + 1)) {
                continue;
            }
            if let Some(&cb) = cell_of.get(&t) {
                *links.entry((ca, cb)).or_insert(0) += 1;
            }
        }
    }
    chart.links = links.into_iter().map(|((a, b), n)| (a, b, n)).collect();
    chart.links.sort_unstable();
    chart.rows = rows;
    chart
}

/// Methods the language calls through an interface the call site never names: a trait implementation, or a
/// method with one of the standard library's interface names.
fn answers_an_interface(index: &Index, o: &Sym) -> bool {
    const WELL_KNOWN: [&str; 24] = [
        "Error",
        "String",
        "Write",
        "Read",
        "Close",
        "ServeHTTP",
        "Len",
        "Less",
        "Swap",
        "MarshalJSON",
        "UnmarshalJSON",
        "MarshalText",
        "UnmarshalText",
        "RoundTrip",
        "Unwrap",
        "Is",
        "As",
        "Scan",
        "Value",
        "Format",
        "GoString",
        "Seek",
        "Flush",
        "toString",
    ];
    if o.kind != SymKind::Method && o.parent == NONE {
        return false;
    }
    let in_trait_impl = o.parent != NONE && {
        let p = &index.syms[o.parent as usize];
        p.kind == SymKind::Impl && p.name.contains(" for ")
    };
    in_trait_impl || (o.kind == SymKind::Method && WELL_KNOWN.contains(&o.short()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::testing::*;

    /// main -> serve -> {handle, log}; handle -> {query, log}; query -> log; tool -> query. 'log' is called from everywhere.
    fn sample() -> (Index, Graph, View, Calls) {
        let mut files = vec![
            F::new("cmd/main.go", 40)
                .sym("main", SymKind::Fn, 1, 9)
                .call("serve"),
            F::new("cmd/tool.go", 40)
                .sym("tool", SymKind::Fn, 1, 9)
                .call("query"),
            F::new("cmd/serve.go", 40)
                .sym("serve", SymKind::Fn, 1, 9)
                .call("handle")
                .call("log"),
            F::new("cmd/handle.go", 40)
                .sym("handle", SymKind::Fn, 1, 9)
                .call("query")
                .call("log"),
            F::new("cmd/query.go", 40)
                .sym("query", SymKind::Fn, 1, 9)
                .call("log"),
            F::new("cmd/log.go", 40).sym("log", SymKind::Fn, 1, 9),
        ];
        // enough other callers to make 'log' a shared helper
        for i in 0..30 {
            files.push(
                F::new(&format!("cmd/w{i:02}.go"), 12)
                    .sym(&format!("worker{i:02}"), SymKind::Fn, 1, 9)
                    .call("log"),
            );
        }
        let index = build(files, &[]);
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        let calls = Calls::build(&index, &graph);
        (index, graph, view, calls)
    }

    #[test]
    fn a_function_called_from_everywhere_is_a_shared_helper() {
        let (index, _, _, calls) = sample();
        assert!(calls.hub[sym(&index, "log") as usize]);
        assert_eq!(calls.hub_count, 1);
        assert!(!calls.hub[sym(&index, "query") as usize]);
    }

    #[test]
    fn entries_are_mains_first_then_uncalled_functions_ranked_by_reach() {
        let (index, _, view, calls) = sample();
        let groups = calls.entries(&index, &view);
        assert_eq!(groups[0].0, Group::Programs);
        assert_eq!(
            groups[0]
                .1
                .iter()
                .map(|e| index.syms[e.sym as usize].name.as_str())
                .collect::<Vec<_>>(),
            ["main"]
        );
        assert_eq!(
            groups[0].1[0].reach, 3,
            "serve, handle, query: log is not followed"
        );
        assert_eq!(groups[1].0, Group::Uncalled);
        // workers reach only the helper, so they are not entry points at all; tool reaches query
        assert_eq!(
            groups[1]
                .1
                .iter()
                .map(|e| index.syms[e.sym as usize].name.as_str())
                .collect::<Vec<_>>(),
            ["tool"]
        );
    }

    #[test]
    fn levels_are_calls_away_and_helpers_are_counted_per_level() {
        let (index, _, _, calls) = sample();
        let l = calls.levels(sym(&index, "main"), 8);
        let names: Vec<Vec<&str>> = l
            .cols
            .iter()
            .map(|c| {
                c.iter()
                    .map(|&s| index.syms[s as usize].name.as_str())
                    .collect()
            })
            .collect();
        assert_eq!(
            names,
            [
                vec!["main"],
                vec!["serve"],
                vec!["handle"],
                vec!["query"],
                vec![]
            ]
        );
        assert_eq!(l.hubs, [0, 0, 1, 1, 1]);
        assert_eq!(l.total(), 3);
        assert_eq!(calls.levels(sym(&index, "main"), 2).total(), 2);
    }

    #[test]
    fn the_chain_is_the_call_path_from_the_start() {
        let (index, _, _, calls) = sample();
        let l = calls.levels(sym(&index, "main"), 8);
        let chain: Vec<&str> = l
            .chain(&calls, sym(&index, "query"))
            .iter()
            .map(|&s| index.syms[s as usize].name.as_str())
            .collect();
        assert_eq!(chain, ["main", "serve", "handle", "query"]);
        assert!(l.chain(&calls, sym(&index, "tool")).is_empty());
    }

    #[test]
    fn the_nearest_entry_above_a_function_wins() {
        let (index, _, view, calls) = sample();
        let groups = calls.entries(&index, &view);
        // query is 1 call below tool and 3 below main
        let s = calls.find_start(sym(&index, "query"), &groups);
        assert_eq!(
            (index.syms[s.root as usize].name.as_str(), s.distance),
            ("tool", 1)
        );
        let s = calls.find_start(sym(&index, "handle"), &groups);
        assert_eq!(
            (index.syms[s.root as usize].name.as_str(), s.distance),
            ("main", 2)
        );
        // an entry itself starts at itself; a helper is not traced upwards
        assert_eq!(
            calls.find_start(sym(&index, "main"), &groups).root,
            sym(&index, "main")
        );
        assert_eq!(
            calls.find_start(sym(&index, "log"), &groups).root,
            sym(&index, "log")
        );
    }

    #[test]
    fn the_import_check_drops_calls_the_caller_cannot_see() {
        let manifests = [crate::facts::Manifest {
            dir: String::new(),
            kind: crate::facts::ManifestKind::Go,
            name: "m".into(),
        }];
        let mut files = vec![
            F::new("a/a.go", 20)
                .import("m/b", "")
                .sym("run", SymKind::Fn, 1, 9)
                .call("b.Open")
                .call("Secret"),
            F::new("b/b.go", 20)
                .package("b")
                .sym("Open", SymKind::Fn, 1, 9),
            F::new("c/c.go", 20)
                .package("c")
                .sym("Secret", SymKind::Fn, 1, 9),
        ];
        for i in 0..4 {
            files.push(
                F::new(&format!("u{i}/u.go"), 20)
                    .import("m/b", "")
                    .sym(&format!("user{i}"), SymKind::Fn, 1, 9)
                    .call("b.Open"),
            );
        }
        let index = build(files, &manifests);
        let graph = Graph::build(&index);
        let calls = Calls::build(&index, &graph);
        assert!(calls.gated);
        assert_eq!(calls.dropped, 1);
        let run = sym(&index, "run");
        assert_eq!(calls.callees(run), [sym(&index, "Open")]);
    }

    #[test]
    fn the_chart_groups_functions_by_district_and_counts_calls_between_cells() {
        let index = build(
            vec![
                F::new("cmd/main.go", 40)
                    .sym("main", SymKind::Fn, 1, 9)
                    .call("Serve"),
                F::new("api/serve.go", 40)
                    .sym("Serve", SymKind::Fn, 1, 9)
                    .call("LoadAll")
                    .call("SaveAll"),
                F::new("store/store.go", 40)
                    .sym("LoadAll", SymKind::Fn, 1, 9)
                    .sym("SaveAll", SymKind::Fn, 11, 19),
            ],
            &[],
        );
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        let calls = Calls::build(&index, &graph);
        let levels = calls.levels(sym(&index, "main"), 3);
        let c = chart(&index, &view, &calls, &levels, 10);
        let names: Vec<&str> = c
            .rows
            .iter()
            .map(|r| view.nodes[r.unit as usize].name.as_str())
            .collect();
        assert_eq!(names, ["cmd", "api", "store"]);
        assert_eq!(c.rows[2].cells[2].len(), 2);
        assert_eq!(c.links, [((0, 0), (1, 1), 1), ((1, 1), (2, 2), 2)]);
        let small = chart(&index, &view, &calls, &levels, 2);
        assert_eq!(
            (small.rows.len(), small.rest_units, small.rest_count),
            (1, 2, 2)
        );
    }
}
