//! Type-to-jump: one ranked list over symbols, files and districts. Prefix beats word start beats substring
//! beats scattered letters; shorter and more-used names win ties.
use crate::graph::Graph;
use crate::layout::View;
use crate::model::{Index, Node};

struct Item {
    node: Node,
    /// The lowercased name: a range of Finder::lower.
    start: u32,
    len: u16,
    rank: f32,
}

pub struct Finder {
    items: Vec<Item>,
    lower: String,
    /// The same bytes in original case, to spot camelCase word starts.
    original: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub node: Node,
    pub score: f32,
}

fn score(q: &str, lower: &str, original: &str, rank: f32) -> f32 {
    let len = lower.len() as f32;
    match lower.find(q) {
        Some(0) => (if lower.len() == q.len() { 300.0 } else { 200.0 }) - len * 0.2 + rank,
        Some(i) => {
            let prev = lower.as_bytes()[i - 1];
            let boundary = matches!(prev, b'_' | b'.' | b'/' | b':' | b' ' | b'-')
                || original
                    .as_bytes()
                    .get(i)
                    .is_some_and(u8::is_ascii_uppercase);
            (if boundary { 150.0 } else { 100.0 }) - i as f32 * 0.5 - len * 0.1 + rank
        }
        None => {
            // the letters in order, anywhere
            let (mut at, mut gaps) = (0usize, 0usize);
            for ch in q.bytes() {
                match lower.as_bytes()[at..].iter().position(|b| *b == ch) {
                    Some(n) => {
                        gaps += n;
                        at += n + 1;
                    }
                    None => return -1.0,
                }
            }
            40.0 - gaps as f32 * 0.8 - len * 0.1 + rank
        }
    }
}

impl Finder {
    pub fn build(index: &Index, graph: &Graph, view: &View) -> Finder {
        let mut f = Finder {
            items: Vec::with_capacity(index.syms.len() + index.files.len() + index.dirs.len()),
            lower: String::new(),
            original: String::new(),
        };
        let add = |f: &mut Finder, node: Node, name: &str, rank: f32| {
            if name.is_empty() || name.len() > 200 {
                return;
            }
            let start = f.lower.len() as u32;
            // ASCII lowering keeps byte offsets equal between the two buffers
            f.lower.push_str(name);
            f.lower[start as usize..].make_ascii_lowercase();
            f.original.push_str(name);
            f.items.push(Item {
                node,
                start,
                len: name.len() as u16,
                rank,
            });
        };
        for (i, d) in index.dirs.iter().enumerate() {
            if view.dir(i as u32).is_some() && !d.name.is_empty() {
                add(&mut f, Node::Dir(i as u32), &d.name, 12.0);
            }
        }
        for (i, file) in index.files.iter().enumerate() {
            if view.shows(i as u32) {
                add(
                    &mut f,
                    Node::File(i as u32),
                    &file.name,
                    8.0 - if file.test { 6.0 } else { 0.0 },
                );
            }
        }
        for (i, s) in index.syms.iter().enumerate() {
            if !view.shows(s.file) {
                continue;
            }
            let used = graph.sym_in.of(i as u32).len() as f32;
            let rank = (1.0 + used).ln() * 2.5 + if s.public { 2.0 } else { 0.0 }
                - if s.test { 8.0 } else { 0.0 }
                - s.depth as f32 * 1.5
                + if s.kind.is_type() { 2.0 } else { 0.0 };
            add(&mut f, Node::Sym(i as u32), s.short(), rank);
        }
        f
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// The best matches, best first, written into a list the caller keeps (so typing allocates nothing once warm).
    pub fn query(&self, q: &str, limit: usize, out: &mut Vec<Hit>) {
        out.clear();
        let mut lowered = [0u8; 64];
        let q = q.trim();
        let n = q.len().min(64);
        if n == 0 || !q.is_char_boundary(n) {
            return;
        }
        lowered[..n].copy_from_slice(&q.as_bytes()[..n]);
        lowered[..n].make_ascii_lowercase();
        let Ok(q) = std::str::from_utf8(&lowered[..n]) else {
            return;
        };
        for it in &self.items {
            let range = it.start as usize..it.start as usize + it.len as usize;
            let s = score(
                q,
                &self.lower[range.clone()],
                &self.original[range],
                it.rank,
            );
            if s <= 0.0 || (out.len() == limit && s <= out[limit - 1].score) {
                continue;
            }
            let at = out.partition_point(|h| h.score >= s);
            if out.len() == limit {
                out.pop();
            }
            out.insert(
                at,
                Hit {
                    node: it.node,
                    score: s,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SymKind;
    use crate::resolve::testing::{F, build, sym};

    fn finder() -> (Index, Finder) {
        let index = build(
            vec![
                F::new("server/handler.go", 40)
                    .package("server")
                    .sym("HandleRequest", SymKind::Fn, 1, 10)
                    .sym("render", SymKind::Fn, 12, 20)
                    .sym("Renderer", SymKind::Struct, 22, 30),
                F::new("server/render_test.go", 20)
                    .package("server")
                    .sym("TestRender", SymKind::Fn, 1, 10)
                    .call("render"),
                F::new("store/store.go", 30)
                    .package("store")
                    .sym("Open", SymKind::Fn, 1, 10)
                    .sym("reopen", SymKind::Fn, 12, 20),
            ],
            &[],
        );
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        let f = Finder::build(&index, &graph, &view);
        (index, f)
    }

    fn names(index: &Index, f: &Finder, q: &str) -> Vec<String> {
        let mut out = Vec::new();
        f.query(q, 8, &mut out);
        out.iter()
            .map(|h| index.label(h.node).to_string())
            .collect()
    }

    #[test]
    fn exact_then_prefix_then_word_start_then_inside() {
        let (index, f) = finder();
        let got = names(&index, &f, "render");
        assert_eq!(got[0], "render");
        assert_eq!(got[1], "Renderer");
        assert!(
            got.iter().position(|n| n == "render_test.go").unwrap()
                < got.iter().position(|n| n == "TestRender").unwrap(),
            "{got:?}"
        );
        assert_eq!(names(&index, &f, "open"), ["Open", "reopen"]);
    }

    #[test]
    fn camel_case_starts_count_as_word_starts_and_letters_may_scatter() {
        let (index, f) = finder();
        assert_eq!(names(&index, &f, "request")[0], "HandleRequest");
        assert_eq!(names(&index, &f, "hrq")[0], "HandleRequest");
        assert!(names(&index, &f, "zzz").is_empty());
        assert!(names(&index, &f, "  ").is_empty());
    }

    #[test]
    fn files_and_districts_are_found_and_the_list_is_capped() {
        let (index, f) = finder();
        assert_eq!(names(&index, &f, "store")[0], "store");
        assert!(names(&index, &f, "store").contains(&"store.go".to_string()));
        let mut out = Vec::new();
        f.query("e", 3, &mut out);
        assert_eq!(out.len(), 3);
        assert!(out.windows(2).all(|w| w[0].score >= w[1].score));
        let _ = sym(&index, "Open");
    }
}
