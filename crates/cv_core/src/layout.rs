//! The fixed map: every file a rectangle whose area is its line count (lines run in columns), packed into its
//! directory's district, districts banded so that what uses the others sits above what everything rests on.
//! The layout depends only on the index, so a repository always looks the same.
use crate::graph::Graph;
use crate::model::*;

/// World units: one source line is LH tall, a text column COL wide (COLCH characters).
pub const LH: f64 = 16.0;
pub const COL: f64 = 660.0;
pub const COLCH: usize = 88;
pub const PADX: f64 = 18.0;
pub const HEAD: f64 = 44.0;
/// Width of one character cell of the code font at world scale.
pub const CHW: f64 = 7.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x <= self.x + self.w && y <= self.y + self.h
    }
}

#[derive(Clone, Debug)]
pub struct VNode {
    /// Node::Dir (the last directory of a collapsed chain) or Node::File.
    pub node: Node,
    pub name: String,
    pub parent: u32,
    pub depth: u16,
    pub children: Vec<u32>,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub lines: u64,
    pub files: u32,
    /// District padding and header height (directories).
    pub pad: f64,
    pub head: f64,
    /// Text columns and rows per column (files).
    pub k: u32,
    pub rows: u32,
    pub hue: f64,
    pub pkg: bool,
    /// The files below this node: a range of View::flat.
    pub f0: u32,
    pub f1: u32,
}

impl VNode {
    pub fn is_dir(&self) -> bool {
        matches!(self.node, Node::Dir(_))
    }
    pub fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub nodes: Vec<VNode>,
    /// View node of each directory (chains share one) and each file; NONE when off the map.
    pub of_dir: Vec<u32>,
    pub of_file: Vec<u32>,
    /// File ids in map order; every node covers a contiguous range.
    pub flat: Vec<u32>,
    /// Lines of large generated files left off the map.
    pub hidden_lines: u64,
}

struct Item {
    w: f64,
    h: f64,
    x: f64,
    y: f64,
    name_key: usize,
}

fn skyline(order: &[usize], items: &[Item], gap: f64, width: f64) -> (Vec<(f64, f64)>, f64, f64) {
    // segments (x, w, y) left to right; the last one is open ended
    let mut sky: Vec<(f64, f64, f64)> = vec![(0.0, f64::INFINITY, 0.0)];
    let mut pos = Vec::with_capacity(order.len());
    let (mut max_x, mut max_y) = (0.0f64, 0.0f64);
    for &i in order {
        let (w, h) = (items[i].w + gap, items[i].h + gap);
        let mut best: Option<(f64, f64)> = None;
        for s in 0..sky.len() {
            let x = sky[s].0;
            if x > 0.0 && x + w > width + gap {
                break;
            }
            let (mut y, mut cover) = (0.0f64, 0.0f64);
            let mut j = s;
            while j < sky.len() && cover < w {
                y = y.max(sky[j].2);
                cover += sky[j].1;
                j += 1;
            }
            if best.is_none_or(|b| y < b.1 - 1e-6) {
                best = Some((x, y));
            }
        }
        let (nx, by) = best.unwrap_or((0.0, 0.0));
        pos.push((nx, by));
        let (ne, ny) = (nx + w, by + h);
        let mut out = Vec::with_capacity(sky.len() + 2);
        for &(sx, sw, sy) in &sky {
            let se = sx + sw;
            if se <= nx || sx >= ne {
                out.push((sx, sw, sy));
                continue;
            }
            if sx < nx {
                out.push((sx, nx - sx, sy));
            }
            if se > ne {
                out.push((ne, se - ne, sy));
            }
        }
        out.push((nx, w, ny));
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        sky = out;
        max_x = max_x.max(ne - gap);
        max_y = max_y.max(ny - gap);
    }
    (pos, max_x, max_y)
}

/// Packs 'items' (optionally in bands, top to bottom) near 'aspect'; writes x, y and returns the bounding size.
fn pack(
    items: &mut [Item],
    bands: Option<Vec<Vec<usize>>>,
    gap: f64,
    aspect: f64,
    aspect_weight: f64,
) -> (f64, f64) {
    if items.len() == 1 {
        (items[0].x, items[0].y) = (0.0, 0.0);
        return (items[0].w, items[0].h);
    }
    let by_size = |items: &[Item], a: &usize, b: &usize| {
        items[*b]
            .h
            .total_cmp(&items[*a].h)
            .then(items[*b].w.total_cmp(&items[*a].w))
            .then(items[*a].name_key.cmp(&items[*b].name_key))
    };
    let bands = bands.unwrap_or_else(|| {
        let mut all: Vec<usize> = (0..items.len()).collect();
        all.sort_by(|a, b| by_size(items, a, b));
        vec![all]
    });
    let (mut area, mut max_w) = (0.0f64, 0.0f64);
    for it in items.iter() {
        area += (it.w + gap) * (it.h + gap);
        max_w = max_w.max(it.w);
    }
    let band_gap = if bands.len() > 1 { gap * 1.6 } else { 0.0 };
    type Rows = Vec<(usize, f64, f64)>;
    let mut best: Option<(f64, Rows, f64, f64)> = None;
    for f in [
        0.6, 0.72, 0.85, 0.95, 1.05, 1.18, 1.32, 1.5, 1.75, 2.1, 2.6, 3.2, 4.0,
    ] {
        let width = max_w.max((area * aspect).sqrt() * f);
        let (mut y, mut w) = (0.0f64, 0.0f64);
        let mut placed = Vec::with_capacity(items.len());
        for band in &bands {
            let (pos, bw, bh) = skyline(band, items, gap, width);
            for (n, &i) in band.iter().enumerate() {
                placed.push((i, pos[n].0, pos[n].1 + y));
            }
            y += bh + band_gap;
            w = w.max(bw);
        }
        let h = y - band_gap;
        let score = (w * h) / area * (1.0 + aspect_weight * ((w / h) / aspect).ln().abs());
        if best.as_ref().is_none_or(|b| score < b.0) {
            best = Some((score, placed, w, h));
        }
    }
    let (_, placed, w, h) = best.expect("at least one width was tried");
    for (i, x, y) in placed {
        (items[i].x, items[i].y) = (x, y);
    }
    (w, h)
}

impl View {
    pub fn build(index: &Index, graph: &Graph) -> View {
        let mut view = View {
            of_dir: vec![NONE; index.dirs.len()],
            of_file: vec![NONE; index.files.len()],
            ..View::default()
        };
        if index.dirs.is_empty() {
            return view;
        }
        let root = view
            .build_dir(index, graph, 0, NONE, 0)
            .expect("the root directory is always built");
        debug_assert_eq!(root, 0);
        view.place(0, 0.0, 0.0, 200.0, 560.0);
        view
    }

    fn build_file(&mut self, index: &Index, f: u32, parent: u32, depth: u16) -> Option<u32> {
        let o = &index.files[f as usize];
        if o.generated && o.lines > 3000 {
            self.hidden_lines += o.lines as u64;
            return None;
        }
        let n = o.lines.max(1) as f64;
        let k = ((n * LH / (COL * 1.25)).sqrt().round()).max(1.0);
        let rows = (n / k).ceil();
        let id = self.nodes.len() as u32;
        self.nodes.push(VNode {
            node: Node::File(f),
            name: o.name.clone(),
            parent,
            depth,
            children: Vec::new(),
            x: 0.0,
            y: 0.0,
            w: k * COL + PADX,
            h: HEAD + rows * LH + 14.0,
            lines: o.lines.max(1) as u64,
            files: 1,
            pad: 0.0,
            head: 0.0,
            k: k as u32,
            rows: rows as u32,
            hue: 0.0,
            pkg: false,
            f0: self.flat.len() as u32,
            f1: self.flat.len() as u32 + 1,
        });
        self.flat.push(f);
        self.of_file[f as usize] = id;
        Some(id)
    }

    fn build_dir(
        &mut self,
        index: &Index,
        graph: &Graph,
        dir: u32,
        parent: u32,
        depth: u16,
    ) -> Option<u32> {
        // a chain of directories with nothing but one subdirectory reads as one district: a/b/c
        let mut cur = dir;
        let mut name = if dir == 0 {
            index.name.clone()
        } else {
            index.dirs[dir as usize].name.clone()
        };
        let mut chain = vec![dir];
        let mut pkg = !index.dirs[dir as usize].pkg.is_empty();
        while dir != 0
            && index.dirs[cur as usize].files.is_empty()
            && index.dirs[cur as usize].dirs.len() == 1
        {
            cur = index.dirs[cur as usize].dirs[0];
            name.push('/');
            name.push_str(&index.dirs[cur as usize].name);
            chain.push(cur);
            pkg |= !index.dirs[cur as usize].pkg.is_empty();
        }
        let id = self.nodes.len() as u32;
        self.nodes.push(VNode {
            node: Node::Dir(cur),
            name,
            parent,
            depth,
            children: Vec::new(),
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            lines: 0,
            files: 0,
            pad: 0.0,
            head: 0.0,
            k: 0,
            rows: 0,
            hue: 0.0,
            pkg,
            f0: self.flat.len() as u32,
            f1: 0,
        });
        let mut children = Vec::new();
        for &d in &index.dirs[cur as usize].dirs {
            if let Some(c) = self.build_dir(index, graph, d, id, depth + 1) {
                children.push(c);
            }
        }
        for &f in &index.dirs[cur as usize].files {
            if let Some(c) = self.build_file(index, f, id, depth + 1) {
                children.push(c);
            }
        }
        children.retain(|&c| self.nodes[c as usize].lines > 0);
        if children.is_empty() && dir != 0 {
            // nothing visible below: forget the node (it is the last one pushed, with no descendants kept)
            self.nodes.truncate(id as usize);
            self.flat
                .truncate(self.nodes.last().map_or(0, |n| n.f1.max(n.f0)) as usize);
            return None;
        }
        for &c in &chain {
            self.of_dir[c as usize] = id;
        }
        let (mut lines, mut files, mut area) = (0u64, 0u32, 0.0f64);
        for &c in &children {
            let n = &self.nodes[c as usize];
            lines += n.lines;
            files += n.files;
            area += n.w * n.h;
        }
        let f1 = self.flat.len() as u32;
        let gap = (0.02 * area.sqrt()).max(24.0);
        let mut order: Vec<usize> = (0..children.len()).collect();
        order.sort_by(|&a, &b| {
            self.nodes[children[a] as usize]
                .name
                .cmp(&self.nodes[children[b] as usize].name)
        });
        let mut key = vec![0usize; children.len()];
        for (rank, &i) in order.iter().enumerate() {
            key[i] = rank;
        }
        let mut items: Vec<Item> = children
            .iter()
            .enumerate()
            .map(|(i, &c)| Item {
                w: self.nodes[c as usize].w,
                h: self.nodes[c as usize].h,
                x: 0.0,
                y: 0.0,
                name_key: key[i],
            })
            .collect();
        let bands = self.strata(index, graph, &children, &items);
        let (w, h) = if items.is_empty() {
            (COL, LH * 4.0)
        } else {
            pack(
                &mut items,
                bands,
                gap,
                if depth == 0 { 1.6 } else { 1.3 },
                if depth == 0 { 1.4 } else { 0.45 },
            )
        };
        let pad = (0.012 * w).max(20.0);
        let head = (0.05 * w.max(h * 0.7)).max(60.0);
        for (i, &c) in children.iter().enumerate() {
            let n = &mut self.nodes[c as usize];
            n.x = items[i].x + pad;
            n.y = items[i].y + head + pad * 0.4;
        }
        let n = &mut self.nodes[id as usize];
        (n.children, n.lines, n.files, n.f1) = (children, lines, files, f1);
        (n.pad, n.head, n.w, n.h) = (pad, head, w + 2.0 * pad, h + pad + head + pad * 0.4);
        Some(id)
    }

    /// Sibling districts in bands: mostly-users on top, mixed in the middle, mostly-used at the bottom, loose files last.
    fn strata(
        &self,
        index: &Index,
        graph: &Graph,
        children: &[u32],
        items: &[Item],
    ) -> Option<Vec<Vec<usize>>> {
        if children
            .iter()
            .filter(|&&c| self.nodes[c as usize].is_dir())
            .count()
            < 3
        {
            return None;
        }
        let mut child_of = vec![usize::MAX; index.files.len()];
        for (i, &c) in children.iter().enumerate() {
            let n = &self.nodes[c as usize];
            let f1 = if n.is_dir() { n.f1 } else { n.f0 + 1 };
            for &f in &self.flat[n.f0 as usize..f1 as usize] {
                child_of[f as usize] = i;
            }
        }
        let mut inn = vec![0.0f64; children.len()];
        let mut out = vec![0.0f64; children.len()];
        let mut any = false;
        for (f, &i) in child_of.iter().enumerate() {
            if i == usize::MAX {
                continue;
            }
            for (&t, &w) in graph
                .file_out
                .of(f as u32)
                .iter()
                .zip(graph.file_out.weights(f as u32))
            {
                let j = child_of[t as usize];
                if j != usize::MAX && j != i {
                    out[i] += w as f64;
                    inn[j] += w as f64;
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }
        let mut bands: [Vec<usize>; 4] = Default::default();
        for (i, &c) in children.iter().enumerate() {
            let total = inn[i] + out[i];
            let strat = if total > 0.0 {
                (inn[i] - out[i]) / (total + 1.0)
            } else {
                2.0
            };
            let band = if !self.nodes[c as usize].is_dir() || total == 0.0 {
                3
            } else if strat < -0.25 {
                0
            } else if strat > 0.25 {
                2
            } else {
                1
            };
            bands[band].push(i);
        }
        let mut used: Vec<Vec<usize>> = bands.into_iter().filter(|b| !b.is_empty()).collect();
        if used.len() < 2 {
            return None;
        }
        let mut all = Vec::with_capacity(children.len());
        for b in &mut used {
            b.sort_by(|&a, &c| {
                items[c]
                    .h
                    .total_cmp(&items[a].h)
                    .then(items[c].w.total_cmp(&items[a].w))
                    .then(items[a].name_key.cmp(&items[c].name_key))
            });
            all.extend_from_slice(b);
        }
        // one skyline over the banded order keeps the bands' vertical order without wasting a full row per band
        Some(vec![all])
    }

    fn place(&mut self, v: u32, x: f64, y: f64, h0: f64, h1: f64) {
        let (children, depth, lines) = {
            let n = &mut self.nodes[v as usize];
            (n.x, n.y, n.hue) = (x, y, (h0 + h1) / 2.0);
            if !n.is_dir() {
                return;
            }
            (n.children.clone(), n.depth, n.lines.max(1) as f64)
        };
        let mut by_name = children.clone();
        by_name.sort_by(|&a, &b| {
            self.nodes[a as usize]
                .name
                .cmp(&self.nodes[b as usize].name)
        });
        let span = h1 - h0;
        let mut t = h0;
        let mut ranges = Vec::with_capacity(children.len());
        for &c in &by_name {
            let s = span * self.nodes[c as usize].lines as f64 / lines;
            let m = if depth == 0 { 0.0 } else { s * 0.12 };
            ranges.push((c, t + m, t + s - m));
            t += s;
        }
        for (c, a, b) in ranges {
            let (cx, cy) = (self.nodes[c as usize].x, self.nodes[c as usize].y);
            self.place(c, x + cx, y + cy, a, b);
        }
    }

    pub fn root(&self) -> &VNode {
        &self.nodes[0]
    }
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
    pub fn shows(&self, file: u32) -> bool {
        self.of_file[file as usize] != NONE
    }
    pub fn file(&self, file: u32) -> Option<&VNode> {
        self.of_file
            .get(file as usize)
            .filter(|&&v| v != NONE)
            .map(|&v| &self.nodes[v as usize])
    }
    pub fn dir(&self, dir: u32) -> Option<&VNode> {
        self.of_dir
            .get(dir as usize)
            .filter(|&&v| v != NONE)
            .map(|&v| &self.nodes[v as usize])
    }
    /// The view node a model node is drawn in (a symbol's file).
    pub fn vnode_of(&self, index: &Index, node: Node) -> Option<u32> {
        let v = match node {
            Node::Dir(d) => *self.of_dir.get(d as usize)?,
            Node::File(f) => *self.of_file.get(f as usize)?,
            Node::Sym(s) => *self
                .of_file
                .get(index.syms.get(s as usize)?.file as usize)?,
        };
        (v != NONE).then_some(v)
    }
    pub fn files_under_dir(&self, dir: u32) -> &[u32] {
        match self.dir(dir) {
            Some(n) => &self.flat[n.f0 as usize..n.f1 as usize],
            None => &[],
        }
    }
    pub fn files_under(&self, v: u32) -> &[u32] {
        let n = &self.nodes[v as usize];
        &self.flat[n.f0 as usize..n.f1 as usize]
    }
    /// The root without its empty header strip: what "the whole repository" frames.
    pub fn root_box(&self) -> Rect {
        let r = self.root();
        let (top, pad) = (r.head * 0.86, r.pad * 0.5);
        Rect {
            x: r.x + pad,
            y: r.y + top,
            w: r.w - pad * 2.0,
            h: r.h - top,
        }
    }
    /// World position of a line (1-based) of a file node: the top-left of its text cell.
    pub fn line_pos(&self, v: &VNode, line: u32) -> (f64, f64) {
        let i = (line.max(1) as u64 - 1).min(v.lines.saturating_sub(1)) as u32;
        let (c, r) = (i / v.rows.max(1), i % v.rows.max(1));
        (v.x + PADX + c as f64 * COL, v.y + HEAD + r as f64 * LH)
    }
    /// The rectangles covering lines a..=b of a file node, one per column touched; calls 'each' for every one.
    pub fn segments(&self, v: &VNode, a: u32, b: u32, mut each: impl FnMut(Rect)) {
        let rows = v.rows.max(1);
        let mut i = a.max(1) - 1;
        let end = (b as u64).min(v.lines) as u32;
        while i < end {
            let (c, r) = (i / rows, i % rows);
            let count = (end - i).min(rows - r);
            each(Rect {
                x: v.x + PADX + c as f64 * COL,
                y: v.y + HEAD + r as f64 * LH,
                w: COL - 22.0,
                h: count as f64 * LH,
            });
            i += count;
        }
    }
    /// The world rectangle of any node; for a symbol the bounds of its segments and the first segment.
    pub fn box_of(&self, index: &Index, node: Node) -> Option<(Rect, Rect)> {
        let v = &self.nodes[self.vnode_of(index, node)? as usize];
        match node {
            Node::Sym(s) => {
                let o = &index.syms[s as usize];
                let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                let mut first = None;
                self.segments(v, o.a, o.b, |r| {
                    first.get_or_insert(r);
                    (x0, y0, x1, y1) = (
                        x0.min(r.x),
                        y0.min(r.y),
                        x1.max(r.x + r.w),
                        y1.max(r.y + r.h),
                    );
                });
                first.map(|f| {
                    (
                        Rect {
                            x: x0,
                            y: y0,
                            w: x1 - x0,
                            h: y1 - y0,
                        },
                        f,
                    )
                })
            }
            _ => Some((v.rect(), v.rect())),
        }
    }
    /// The chain of view-level nodes from the root to 'node', then enclosing symbols, outermost first.
    pub fn path_of(&self, index: &Index, node: Node, out: &mut Vec<Node>) {
        out.clear();
        let mut cur = node;
        while let Node::Sym(s) = cur {
            out.push(cur);
            let o = &index.syms[s as usize];
            cur = if o.parent == NONE {
                Node::File(o.file)
            } else {
                Node::Sym(o.parent)
            };
        }
        let mut v = self.vnode_of(index, cur).unwrap_or(NONE);
        while v != NONE {
            out.push(self.nodes[v as usize].node);
            v = self.nodes[v as usize].parent;
        }
        out.reverse();
    }
    /// Whether the map node 'v' lies inside the map node 'anc' (or is it).
    pub fn inside(&self, anc: u32, mut v: u32) -> bool {
        while v != NONE {
            if v == anc {
                return true;
            }
            v = self.nodes[v as usize].parent;
        }
        false
    }
    /// The district a file is counted under in the flow chart: its package, else an ancestor near the top.
    pub fn unit_of(&self, file: u32) -> Option<u32> {
        let v = *self.of_file.get(file as usize)?;
        if v == NONE {
            return None;
        }
        let start = self.nodes[v as usize].parent;
        let mut best = start;
        let mut x = start;
        while x != NONE && self.nodes[x as usize].parent != NONE {
            let n = &self.nodes[x as usize];
            if n.pkg {
                best = x;
                break;
            }
            if n.depth <= 2 {
                best = x;
            }
            x = n.parent;
        }
        Some(
            if best != NONE && self.nodes[best as usize].parent != NONE {
                best
            } else {
                start
            },
        )
    }
    /// What lies under a world point: the deepest node at least 'min_px' big on screen at zoom 'z', and the line under it.
    pub fn hit(&self, index: &Index, wx: f64, wy: f64, z: f64) -> Option<(Node, u32)> {
        let mut v = 0u32;
        if self.is_empty() || !self.nodes[0].rect().contains(wx, wy) {
            return None;
        }
        loop {
            let n = &self.nodes[v as usize];
            if !n.is_dir() {
                break;
            }
            let next = n
                .children
                .iter()
                .copied()
                .find(|&c| self.nodes[c as usize].rect().contains(wx, wy));
            match next {
                Some(c) if self.nodes[c as usize].w.max(self.nodes[c as usize].h) * z >= 7.0 => {
                    v = c
                }
                _ => break,
            }
        }
        let n = &self.nodes[v as usize];
        if let Node::File(f) = n.node
            && LH * z >= 1.1
            && wy > n.y + HEAD
        {
            let col = ((wx - n.x - PADX) / COL).floor();
            let row = ((wy - n.y - HEAD) / LH).floor();
            if col >= 0.0 && (col as u32) < n.k && row >= 0.0 && (row as u32) < n.rows {
                let line = col as u32 * n.rows + row as u32 + 1;
                if line as u64 <= n.lines {
                    let mut s = index.sym_at_line(f, line);
                    // a symbol too small to see gives way to the one around it
                    while let Some(x) = s {
                        let o = &index.syms[x as usize];
                        if o.lines() as f64 * LH * z < 5.0 && o.parent != NONE {
                            s = Some(o.parent)
                        } else {
                            break;
                        }
                    }
                    return Some((s.map_or(n.node, Node::Sym), line));
                }
            }
        }
        Some((n.node, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::testing::*;

    fn repo() -> (Index, Graph, View) {
        let mut files = Vec::new();
        for d in ["cmd/app", "internal/api", "internal/store", "pkg/util"] {
            for (i, n) in [120u32, 400, 60, 900].iter().enumerate() {
                files.push(F::new(&format!("{d}/f{i}.go"), *n).sym(
                    &format!("{}{i}", d.replace('/', "_")),
                    SymKind::Fn,
                    3,
                    40,
                ));
            }
        }
        files.push(F::new("README.md", 80));
        let index = build(files, &[]);
        let graph = Graph::build(&index);
        let view = View::build(&index, &graph);
        (index, graph, view)
    }

    fn overlap(a: &VNode, b: &VNode) -> bool {
        a.x < b.x + b.w - 1e-6
            && b.x < a.x + a.w - 1e-6
            && a.y < b.y + b.h - 1e-6
            && b.y < a.y + a.h - 1e-6
    }

    #[test]
    fn siblings_never_overlap_and_stay_inside_their_parent() {
        let (_, _, view) = repo();
        for n in &view.nodes {
            for (i, &a) in n.children.iter().enumerate() {
                let na = &view.nodes[a as usize];
                assert!(
                    na.x >= n.x
                        && na.y >= n.y + n.head
                        && na.x + na.w <= n.x + n.w + 1e-6
                        && na.y + na.h <= n.y + n.h + 1e-6,
                    "{} inside {}",
                    na.name,
                    n.name
                );
                for &b in &n.children[i + 1..] {
                    assert!(
                        !overlap(na, &view.nodes[b as usize]),
                        "{} overlaps {}",
                        na.name,
                        view.nodes[b as usize].name
                    );
                }
            }
        }
    }

    #[test]
    fn a_file_has_room_for_every_line_and_area_follows_lines() {
        let (index, _, view) = repo();
        for (f, file) in index.files.iter().enumerate() {
            let v = view.file(f as u32).unwrap();
            assert!(v.k * v.rows >= file.lines, "{}", file.path);
            assert!(
                (v.k * v.rows) < file.lines + v.k.max(1) + v.rows,
                "{} is not padded by more than a column",
                file.path
            );
        }
        let small = view
            .file(index.file_by_path("cmd/app/f2.go").unwrap())
            .unwrap();
        let large = view
            .file(index.file_by_path("cmd/app/f3.go").unwrap())
            .unwrap();
        assert!(large.w * large.h > small.w * small.h * 5.0);
    }

    #[test]
    fn the_layout_is_the_same_every_time() {
        let (_, _, a) = repo();
        let (_, _, b) = repo();
        for (x, y) in a.nodes.iter().zip(&b.nodes) {
            assert_eq!(
                (x.x, x.y, x.w, x.h, x.hue),
                (y.x, y.y, y.w, y.h, y.hue),
                "{}",
                x.name
            );
        }
    }

    #[test]
    fn single_child_chains_collapse_into_one_district() {
        let index = build(
            vec![
                F::new("a/b/c/x.go", 10),
                F::new("a/b/c/y.go", 10),
                F::new("z.go", 5),
            ],
            &[],
        );
        let view = View::build(&index, &Graph::build(&index));
        let names: Vec<&str> = view
            .nodes
            .iter()
            .filter(|n| n.is_dir())
            .map(|n| n.name.as_str())
            .collect();
        assert_eq!(names, ["repo", "a/b/c"]);
        assert_eq!(
            view.of_dir[index.dir_by_path("a").unwrap() as usize],
            view.of_dir[index.dir_by_path("a/b/c").unwrap() as usize]
        );
        assert_eq!(
            view.files_under_dir(index.dir_by_path("a/b").unwrap())
                .len(),
            2
        );
    }

    #[test]
    fn hues_partition_by_lines_and_children_stay_within_their_parent() {
        let (_, _, view) = repo();
        let root = view.root();
        for &c in &root.children {
            let n = &view.nodes[c as usize];
            assert!((200.0..=560.0).contains(&n.hue));
            for &g in &n.children {
                let span = 360.0 * n.lines as f64 / root.lines as f64;
                assert!((view.nodes[g as usize].hue - n.hue).abs() <= span / 2.0 + 1e-9);
            }
        }
    }

    #[test]
    fn lines_map_to_cells_and_back_through_hit_testing() {
        let (index, _, view) = repo();
        let f = index.file_by_path("pkg/util/f3.go").unwrap();
        let v = view.file(f).unwrap();
        assert!(v.k > 1, "a 900 line file runs in several columns");
        for line in [1u32, 2, v.rows, v.rows + 1, 900] {
            let (x, y) = view.line_pos(v, line);
            let hit = view.hit(&index, x + 3.0, y + 3.0, 1.0).unwrap();
            assert_eq!(hit.1, line);
        }
        // inside the symbol's lines the symbol is hit; far out only the district is
        let (x, y) = view.line_pos(v, 10);
        assert_eq!(
            view.hit(&index, x + 3.0, y + 3.0, 1.0).unwrap().0,
            Node::Sym(index.files[f as usize].sym0)
        );
        assert!(matches!(
            view.hit(&index, x + 3.0, y + 3.0, 0.0001).unwrap().0,
            Node::Dir(_)
        ));
        assert!(view.hit(&index, -10.0, -10.0, 1.0).is_none());
    }

    #[test]
    fn segments_cover_a_range_across_columns() {
        let (index, _, view) = repo();
        let v = view
            .file(index.file_by_path("pkg/util/f3.go").unwrap())
            .unwrap();
        let mut total = 0.0;
        let mut n = 0;
        view.segments(v, v.rows - 4, v.rows + 5, |r| {
            total += r.h;
            n += 1;
        });
        assert_eq!((n, total), (2, 10.0 * LH));
    }

    #[test]
    fn big_generated_files_stay_off_the_map() {
        let mut gen_file = F::new("api/types.pb.go", 5000);
        gen_file.0.generated = true;
        let index = build(vec![gen_file, F::new("api/a.go", 10)], &[]);
        let view = View::build(&index, &Graph::build(&index));
        assert_eq!(view.hidden_lines, 5000);
        assert!(!view.shows(index.file_by_path("api/types.pb.go").unwrap()));
        assert_eq!(view.root().files, 1);
    }

    #[test]
    fn users_sit_above_what_they_use() {
        // app uses api uses store; util is used by all: bands put app first and util last
        let mut files = Vec::new();
        for (d, calls) in [
            ("app", vec!["api_f", "util_f"]),
            ("api", vec!["store_f", "util_f"]),
            ("store", vec!["util_f"]),
            ("util", vec![]),
        ] {
            let mut f =
                F::new(&format!("{d}/x.go"), 300).sym(&format!("{d}_f"), SymKind::Fn, 1, 200);
            for c in calls {
                f = f.call(c);
            }
            files.push(f);
        }
        let index = build(files, &[]);
        let view = View::build(&index, &Graph::build(&index));
        let y = |d: &str| view.dir(index.dir_by_path(d).unwrap()).unwrap().y;
        let x = |d: &str| view.dir(index.dir_by_path(d).unwrap()).unwrap().x;
        assert!(
            (y("app"), x("app")) < (y("util"), x("util")),
            "app {:?} util {:?}",
            (y("app"), x("app")),
            (y("util"), x("util"))
        );
    }
}
