//! Adjacency over symbols and files, and the dependency distances a selection lights on the map.
use crate::layout::View;
use crate::model::*;

/// Compressed adjacency: the neighbours of i are to[start[i]..start[i + 1]].
#[derive(Clone, Debug, Default)]
pub struct Adj {
    start: Vec<u32>,
    to: Vec<u32>,
    weight: Vec<u32>,
}

impl Adj {
    fn build(n: usize, edges: impl Iterator<Item = (u32, u32, u32)> + Clone) -> Adj {
        let mut start = vec![0u32; n + 1];
        for (a, _, _) in edges.clone() {
            start[a as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut at = start.clone();
        let mut to = vec![0u32; start[n] as usize];
        let mut weight = vec![0u32; start[n] as usize];
        for (a, b, w) in edges {
            let slot = &mut at[a as usize];
            to[*slot as usize] = b;
            weight[*slot as usize] = w;
            *slot += 1;
        }
        Adj { start, to, weight }
    }
    pub fn of(&self, i: u32) -> &[u32] {
        &self.to[self.start[i as usize] as usize..self.start[i as usize + 1] as usize]
    }
    pub fn weights(&self, i: u32) -> &[u32] {
        &self.weight[self.start[i as usize] as usize..self.start[i as usize + 1] as usize]
    }
    pub fn len(&self) -> usize {
        self.to.len()
    }
    pub fn is_empty(&self) -> bool {
        self.to.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub sym_out: Adj,
    pub sym_in: Adj,
    pub file_out: Adj,
    pub file_in: Adj,
    /// What each file imports (files and directories), for the call graph's import check.
    pub import_out: Vec<Vec<Node>>,
}

impl Graph {
    pub fn build(index: &Index) -> Graph {
        let ns = index.syms.len();
        let nf = index.files.len();
        let sym_out = Adj::build(ns, index.refs.iter().map(|r| (r.from, r.to, r.weight)));
        let sym_in = Adj::build(ns, index.refs.iter().map(|r| (r.to, r.from, r.weight)));
        let mut fe: std::collections::HashMap<(u32, u32), u32> = std::collections::HashMap::new();
        let mut add = |a: u32, b: u32, w: u32| {
            if a != b {
                *fe.entry((a, b)).or_insert(0) += w.max(1);
            }
        };
        for r in &index.refs {
            add(
                index.syms[r.from as usize].file,
                index.syms[r.to as usize].file,
                r.weight,
            );
        }
        for r in &index.file_refs {
            add(r.from, index.syms[r.to as usize].file, r.weight);
        }
        let mut import_out = vec![Vec::new(); nf];
        for i in &index.imports {
            import_out[i.file as usize].push(i.target);
            match i.target {
                Node::File(t) => add(i.file, t, i.weight),
                Node::Dir(d) => {
                    for &t in index.dirs[d as usize]
                        .files
                        .iter()
                        .filter(|&&t| !index.files[t as usize].test)
                    {
                        add(i.file, t, 1);
                    }
                }
                Node::Sym(_) => {}
            }
        }
        let mut list: Vec<(u32, u32, u32)> = fe.into_iter().map(|((a, b), w)| (a, b, w)).collect();
        list.sort_unstable();
        let file_out = Adj::build(nf, list.iter().copied());
        list.sort_unstable_by_key(|&(a, b, _)| (b, a));
        let file_in = Adj::build(nf, list.iter().map(|&(a, b, w)| (b, a, w)));
        Graph {
            sym_out,
            sym_in,
            file_out,
            file_in,
            import_out,
        }
    }
    pub fn fan_in(&self, file: u32) -> usize {
        self.file_in.of(file).len()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Direction {
    #[default]
    Both,
    /// What the selection uses.
    Out,
    /// What uses the selection.
    In,
}

/// What a selection lights: per file, how many steps away it is used (out) or uses the selection (in); 0 = not reached.
#[derive(Clone, Debug, Default)]
pub struct Rel {
    pub out: Vec<u8>,
    pub inn: Vec<u8>,
    pub out_files: u32,
    pub in_files: u32,
    /// The selection's own files: neither lit nor dimmed.
    pub own: Vec<bool>,
    /// For a symbol selection: the symbols it uses and that use it, directly.
    pub sym_out: Vec<u32>,
    pub sym_in: Vec<u32>,
    pub sym_level: bool,
}

impl Rel {
    pub fn lit(&self, file: u32) -> bool {
        self.out[file as usize] != 0 || self.inn[file as usize] != 0
    }
}

fn walk(adj: &Adj, start: &[u32], depth: u8, n: usize, mut each: impl FnMut(u32, u8)) {
    let mut dist = vec![u8::MAX; n];
    let mut frontier: Vec<u32> = start.to_vec();
    for &s in start {
        dist[s as usize] = 0;
    }
    let mut next = Vec::new();
    for d in 1..=depth {
        if frontier.is_empty() {
            break;
        }
        next.clear();
        for &x in &frontier {
            for &t in adj.of(x) {
                if dist[t as usize] == u8::MAX {
                    dist[t as usize] = d;
                    next.push(t);
                    each(t, d);
                }
            }
        }
        std::mem::swap(&mut frontier, &mut next);
    }
}

/// Dependency distances from 'sel' out to 'depth' steps (1..=6), in the chosen direction.
pub fn relations(
    index: &Index,
    graph: &Graph,
    view: &View,
    sel: Node,
    depth: u8,
    direction: Direction,
) -> Rel {
    let nf = index.files.len();
    let mut rel = Rel {
        out: vec![0; nf],
        inn: vec![0; nf],
        own: vec![false; nf],
        ..Rel::default()
    };
    let depth = depth.clamp(1, 6);
    match sel {
        Node::Sym(s) => {
            rel.sym_level = true;
            let own_file = index.syms[s as usize].file;
            rel.own[own_file as usize] = true;
            // the symbol and everything nested in it
            let mut start = vec![s];
            let mut i = s as usize + 1;
            while i < index.syms.len()
                && index.syms[i].file == own_file
                && index.syms[i].a <= index.syms[s as usize].b
                && index.syms[i].depth > index.syms[s as usize].depth
            {
                start.push(i as u32);
                i += 1;
            }
            let inside = |t: u32| start.binary_search(&t).is_ok();
            for &x in &start {
                for &t in graph.sym_out.of(x) {
                    if !inside(t) && !rel.sym_out.contains(&t) {
                        rel.sym_out.push(t);
                    }
                }
                for &t in graph.sym_in.of(x) {
                    if !inside(t) && !rel.sym_in.contains(&t) {
                        rel.sym_in.push(t);
                    }
                }
            }
            let lift = |adj: &Adj, into: &mut Vec<u8>| {
                walk(adj, &start, depth, index.syms.len(), |t, d| {
                    let f = index.syms[t as usize].file;
                    if f != own_file && into[f as usize] == 0 && view.shows(f) {
                        into[f as usize] = d;
                    }
                });
            };
            if direction != Direction::In {
                lift(&graph.sym_out, &mut rel.out);
            }
            if direction != Direction::Out {
                lift(&graph.sym_in, &mut rel.inn);
            }
        }
        Node::File(_) | Node::Dir(_) => {
            let start: Vec<u32> = match sel {
                Node::File(f) => vec![f],
                Node::Dir(d) => view.files_under_dir(d).to_vec(),
                Node::Sym(_) => unreachable!(),
            };
            for &f in &start {
                rel.own[f as usize] = true;
            }
            let own = rel.own.clone();
            let lift = |adj: &Adj, into: &mut Vec<u8>| {
                walk(adj, &start, depth, nf, |t, d| {
                    if !own[t as usize] && view.shows(t) {
                        into[t as usize] = d;
                    }
                });
            };
            if direction != Direction::In {
                lift(&graph.file_out, &mut rel.out);
            }
            if direction != Direction::Out {
                lift(&graph.file_in, &mut rel.inn);
            }
        }
    }
    rel.out_files = rel.out.iter().filter(|&&d| d != 0).count() as u32;
    rel.in_files = rel.inn.iter().filter(|&&d| d != 0).count() as u32;
    rel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::testing::*;

    fn chain() -> (Index, Graph, View) {
        // a -> b -> c -> d, one function per file, all in one directory
        let index = build(
            vec![
                F::new("p/a.go", 10).sym("a", SymKind::Fn, 1, 5).call("b"),
                F::new("p/b.go", 10).sym("b", SymKind::Fn, 1, 5).call("c"),
                F::new("p/c.go", 10).sym("c", SymKind::Fn, 1, 5).call("d"),
                F::new("p/d.go", 10).sym("d", SymKind::Fn, 1, 5),
            ],
            &[],
        );
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        (index, graph, view)
    }

    #[test]
    fn adjacency_is_grouped_by_source() {
        let adj = Adj::build(3, [(2u32, 0u32, 5u32), (0, 1, 1), (2, 1, 7)].into_iter());
        assert_eq!(adj.of(0), [1]);
        assert_eq!(adj.of(1), [] as [u32; 0]);
        assert_eq!(adj.of(2), [0, 1]);
        assert_eq!(adj.weights(2), [5, 7]);
    }

    #[test]
    fn distances_grow_one_step_per_edge_in_both_directions() {
        let (index, graph, view) = chain();
        let b = Node::File(index.file_by_path("p/b.go").unwrap());
        let rel = relations(&index, &graph, &view, b, 6, Direction::Both);
        assert_eq!(rel.out, [0, 0, 1, 2]);
        assert_eq!(rel.inn, [1, 0, 0, 0]);
        assert_eq!((rel.out_files, rel.in_files), (2, 1));
        assert!(rel.own[1] && !rel.lit(1));
    }

    #[test]
    fn depth_and_direction_limit_what_is_lit() {
        let (index, graph, view) = chain();
        let a = Node::File(0);
        let one = relations(&index, &graph, &view, a, 1, Direction::Both);
        assert_eq!(one.out, [0, 1, 0, 0]);
        let d = Node::File(3);
        let uses_only = relations(&index, &graph, &view, d, 6, Direction::Out);
        assert_eq!((uses_only.out_files, uses_only.in_files), (0, 0));
        let used_by = relations(&index, &graph, &view, d, 2, Direction::In);
        assert_eq!(used_by.inn, [0, 2, 1, 0]);
    }

    #[test]
    fn a_symbol_selection_walks_symbol_edges_and_reports_direct_neighbours() {
        let (index, graph, view) = chain();
        let rel = relations(
            &index,
            &graph,
            &view,
            Node::Sym(sym(&index, "b")),
            2,
            Direction::Both,
        );
        assert!(rel.sym_level);
        assert_eq!(rel.sym_out, [sym(&index, "c")]);
        assert_eq!(rel.sym_in, [sym(&index, "a")]);
        assert_eq!(rel.out, [0, 0, 1, 2]);
    }

    #[test]
    fn a_directory_import_spreads_over_its_files() {
        let index = build(
            vec![
                F::new("cmd/main.go", 5).import("m/lib", ""),
                F::new("lib/a.go", 5).package("lib"),
                F::new("lib/b.go", 5).package("lib"),
                F::new("lib/a_test.go", 5).package("lib"),
            ],
            &[crate::facts::Manifest {
                dir: String::new(),
                kind: crate::facts::ManifestKind::Go,
                name: "m".into(),
            }],
        );
        let graph = Graph::build(&index);
        let main = index.file_by_path("cmd/main.go").unwrap();
        let names: Vec<&str> = graph
            .file_out
            .of(main)
            .iter()
            .map(|&f| index.files[f as usize].name.as_str())
            .collect();
        assert_eq!(names, ["a.go", "b.go"]);
    }
}
