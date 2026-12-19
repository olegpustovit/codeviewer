//! What the window remembers about a repository across a re-index and across runs: the selection, the open
//! panels and their widths, where the flow starts, the open folders, the camera, the review and what was seen in
//! it. Everything is named by path and name, never by an index number, so it survives the files changing.
use crate::app::Camera;
use cv_core::graph::Direction;
use cv_core::model::{Index, Node};
use cv_core::review::Stop;
use cv_index::git;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Saved {
    pub panels: Option<[bool; 4]>,
    pub widths: Option<[f32; 4]>,
    pub sel: String,
    pub flow_root: String,
    pub flow_depth: usize,
    pub dep: Option<(u8, Direction)>,
    pub open: Vec<String>,
    pub cam: Option<Camera>,
    pub review: Option<git::Change>,
    pub seen: Vec<String>,
}

/// A name for a node that a later index can find again.
pub fn key_of(index: &Index, node: Node) -> String {
    match node {
        Node::Dir(d) => format!("d\t{}", index.dirs[d as usize].path),
        Node::File(f) => format!("f\t{}", index.files[f as usize].path),
        Node::Sym(s) => {
            let o = &index.syms[s as usize];
            format!(
                "s\t{}\t{}\t{}",
                index.files[o.file as usize].path, o.name, o.a
            )
        }
    }
}

/// The node a key names in this index: a symbol is found by file and name, the nearest line winning.
pub fn find(index: &Index, key: &str) -> Option<Node> {
    let mut parts = key.split('\t');
    let (kind, path) = (parts.next()?, parts.next()?);
    match kind {
        "d" => index.dir_by_path(path).map(Node::Dir),
        "f" => index.file_by_path(path).map(Node::File),
        "s" => {
            let file = index.file_by_path(path)?;
            let name = parts.next()?;
            let line: u32 = parts.next()?.parse().ok()?;
            index
                .file_syms(file)
                .filter(|&s| index.syms[s as usize].name == name)
                .min_by_key(|&s| index.syms[s as usize].a.abs_diff(line))
                .map(Node::Sym)
        }
        _ => None,
    }
}

/// A review stop as it is remembered: the thing changed and how much, so a stop that changed again reads as unseen.
pub fn stop_key(index: &Index, stop: &Stop) -> String {
    format!("{}\t+{}-{}", key_of(index, stop.node), stop.add, stop.del)
}

fn direction(d: Direction) -> &'static str {
    match d {
        Direction::Both => "both",
        Direction::Out => "out",
        Direction::In => "in",
    }
}

impl Saved {
    pub fn encode(&self) -> String {
        let mut t = String::from("codeviewer state 1\n");
        let mut line = |key: &str, value: &str| {
            if !value.is_empty() && !value.contains('\n') {
                t.push_str(key);
                t.push(' ');
                t.push_str(value);
                t.push('\n');
            }
        };
        if let Some(p) = self.panels {
            line("panels", &p.map(|on| if on { "1" } else { "0" }).concat());
        }
        if let Some(w) = self.widths {
            line("widths", &w.map(|w| format!("{w:.0}")).join(" "));
        }
        line("sel", &self.sel);
        line("flow", &self.flow_root);
        if self.flow_depth > 0 {
            line("flow_depth", &self.flow_depth.to_string());
        }
        if let Some((depth, dir)) = self.dep {
            line("dep", &format!("{depth} {}", direction(dir)));
        }
        if let Some(c) = self.cam {
            line("cam", &format!("{} {} {}", c.x, c.y, c.z));
        }
        if let Some(r) = self.review {
            line("review", &r.encode());
        }
        for o in &self.open {
            line("open", o);
        }
        for s in &self.seen {
            line("seen", s);
        }
        t
    }

    /// Reads what 'encode' wrote; lines it does not know are skipped, so an older or newer file still opens.
    pub fn decode(text: &str) -> Saved {
        let mut s = Saved::default();
        for line in text.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "panels" => {
                    let b = value.as_bytes();
                    if b.len() == 4 && b.contains(&b'1') {
                        s.panels = Some([b[0] == b'1', b[1] == b'1', b[2] == b'1', b[3] == b'1']);
                    }
                }
                "widths" => {
                    let w: Vec<f32> = value.split(' ').filter_map(|v| v.parse().ok()).collect();
                    if w.len() == 4 && w.iter().all(|v| v.is_finite() && *v >= 0.0 && *v < 20000.0)
                    {
                        s.widths = Some([w[0], w[1], w[2], w[3]]);
                    }
                }
                "sel" => s.sel = value.to_string(),
                "flow" => s.flow_root = value.to_string(),
                "flow_depth" => s.flow_depth = value.parse().unwrap_or(0),
                "dep" => {
                    if let Some((depth, dir)) = value.split_once(' ')
                        && let Ok(depth) = depth.parse()
                    {
                        let dir = match dir {
                            "out" => Direction::Out,
                            "in" => Direction::In,
                            _ => Direction::Both,
                        };
                        s.dep = Some((depth, dir));
                    }
                }
                "cam" => {
                    let c: Vec<f64> = value.split(' ').filter_map(|v| v.parse().ok()).collect();
                    if c.len() == 3 && c.iter().all(|v| v.is_finite()) && c[2] > 0.0 {
                        s.cam = Some(Camera {
                            x: c[0],
                            y: c[1],
                            z: c[2],
                        });
                    }
                }
                "review" => s.review = git::Change::decode(value),
                "open" => s.open.push(value.to_string()),
                "seen" => s.seen.push(value.to_string()),
                _ => {}
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_reads_back_and_ignores_what_it_does_not_know() {
        let s = Saved {
            panels: Some([true, false, true, true]),
            widths: Some([250.0, 0.0, 700.0, 560.0]),
            sel: "s\tsrc/a.rs\tStore.get\t12".into(),
            flow_root: "s\tsrc/main.rs\tmain\t3".into(),
            flow_depth: 5,
            dep: Some((3, Direction::In)),
            open: vec!["src".into(), "src/deep dir".into()],
            cam: Some(Camera {
                x: -12.5,
                y: 40.0,
                z: 0.25,
            }),
            review: Some(git::Change::Branch(git::Rev::new("origin/dev").unwrap())),
            seen: vec!["f\tREADME.md\t+3-1".into()],
        };
        let text = s.encode();
        assert_eq!(Saved::decode(&text), s);
        assert_eq!(
            Saved::decode(&format!("{text}future thing\npanels 9\ncam a b c\n")),
            s
        );
        assert_eq!(Saved::decode(""), Saved::default());
    }
}
