//! Turns per-file facts into one index: the directory tree, global symbol ids, imports mapped to files and
//! directories, and name references resolved to definitions by locality (container, import, file, package).
use crate::facts::{
    FileFacts, HOW_FIELD, HOW_GUESS, HOW_OPAQUE, HOW_PLAIN, HOW_TYPED, Manifest, ManifestKind,
};
use crate::model::*;
use std::collections::{HashMap, HashSet};

pub struct Input<'a> {
    pub root: &'a str,
    pub name: &'a str,
    pub head: &'a str,
    pub facts: &'a [FileFacts],
    pub manifests: &'a [Manifest],
}

fn parent_path(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) => &path[..i],
        None => "",
    }
}

fn join(dir: &str, rest: &str) -> String {
    let mut parts: Vec<&str> = if dir.is_empty() {
        Vec::new()
    } else {
        dir.split('/').collect()
    };
    for p in rest.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

struct Paths<'a> {
    files: HashMap<&'a str, u32>,
    dirs: HashMap<String, u32>,
    /// File name to the files that carry it: include and Java imports are matched by suffix.
    by_name: HashMap<&'a str, Vec<u32>>,
}

impl Paths<'_> {
    fn file(&self, path: &str) -> Option<Node> {
        self.files.get(path).map(|&f| Node::File(f))
    }
    fn dir(&self, path: &str) -> Option<Node> {
        self.dirs.get(path).map(|&d| Node::Dir(d))
    }
    fn first_file(&self, candidates: &[String]) -> Option<Node> {
        candidates.iter().find_map(|c| self.file(c))
    }
    /// The file whose path ends with 'suffix' (a whole path component match), nearest to 'from' when several do.
    fn by_suffix(&self, suffix: &str, from: &str, facts: &[FileFacts]) -> Option<Node> {
        let name = suffix.rsplit('/').next()?;
        let list = self.by_name.get(name)?;
        let mut best: Option<(usize, u32)> = None;
        for &f in list {
            let p = facts[f as usize].path.as_str();
            if p == suffix
                || p.ends_with(suffix) && p.as_bytes()[p.len() - suffix.len() - 1] == b'/'
            {
                let common = p
                    .bytes()
                    .zip(from.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                if best.is_none_or(|(c, _)| common > c) {
                    best = Some((common, f));
                }
            }
        }
        best.map(|(_, f)| Node::File(f))
    }
}

fn rust_module_dir(path: &str) -> String {
    let dir = parent_path(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "mod.rs" | "lib.rs" | "main.rs" => dir.to_string(),
        _ => join(dir, name.trim_end_matches(".rs")),
    }
}

fn rust_path(paths: &Paths, base: &str, segs: &[&str]) -> Option<Node> {
    // the longest prefix of the path that names a module file; the rest are items inside it
    for n in (1..=segs.len()).rev() {
        let p = join(base, &segs[..n].join("/"));
        if let Some(f) = paths.first_file(&[format!("{p}.rs"), format!("{p}/mod.rs")]) {
            return Some(f);
        }
    }
    None
}

fn resolve_import(
    f: &FileFacts,
    path: &str,
    paths: &Paths,
    facts: &[FileFacts],
    manifests: &[Manifest],
) -> Option<Node> {
    let dir = parent_path(&f.path);
    match f.lang {
        Lang::Go => {
            for m in manifests.iter().filter(|m| m.kind == ManifestKind::Go) {
                if path == m.name {
                    return paths.dir(&m.dir);
                }
                if let Some(rest) = path.strip_prefix(&m.name).and_then(|r| r.strip_prefix('/')) {
                    return paths.dir(&join(&m.dir, rest));
                }
            }
            None
        }
        Lang::Rust => {
            if let Some(name) = path.strip_prefix("mod:") {
                let base = rust_module_dir(&f.path);
                return paths.first_file(&[
                    format!("{}.rs", join(&base, name)),
                    format!("{}/mod.rs", join(&base, name)),
                ]);
            }
            let segs: Vec<&str> = path.split("::").filter(|s| !s.is_empty()).collect();
            let (&first, rest) = segs.split_first()?;
            let crate_src = |from: &str| -> Option<String> {
                let mut best: Option<&Manifest> = None;
                for m in manifests.iter().filter(|m| m.kind == ManifestKind::Cargo) {
                    if (m.dir.is_empty()
                        || from == m.dir
                        || from.starts_with(&format!("{}/", m.dir)))
                        && best.is_none_or(|b| m.dir.len() > b.dir.len())
                    {
                        best = Some(m);
                    }
                }
                best.map(|m| join(&m.dir, "src"))
            };
            match first {
                "crate" => {
                    let src = crate_src(dir)?;
                    rust_path(paths, &src, rest).or_else(|| {
                        paths.first_file(&[format!("{src}/lib.rs"), format!("{src}/main.rs")])
                    })
                }
                "self" => rust_path(paths, &rust_module_dir(&f.path), rest),
                "super" => {
                    let mut base = rust_module_dir(&f.path);
                    let mut rest = rest;
                    base = parent_path(&base).to_string();
                    while let Some((&"super", r)) = rest.split_first() {
                        base = parent_path(&base).to_string();
                        rest = r;
                    }
                    rust_path(paths, &base, rest).or_else(|| {
                        paths.first_file(&[
                            format!("{base}.rs"),
                            format!("{base}/mod.rs"),
                            format!("{base}/lib.rs"),
                            format!("{base}/main.rs"),
                        ])
                    })
                }
                krate => {
                    let wanted = krate.replace('-', "_");
                    if let Some(m) = manifests.iter().find(|m| {
                        m.kind == ManifestKind::Cargo && m.name.replace('-', "_") == wanted
                    }) {
                        let src = join(&m.dir, "src");
                        return rust_path(paths, &src, rest)
                            .or_else(|| paths.first_file(&[format!("{src}/lib.rs")]));
                    }
                    // a sibling module named without a prefix (edition 2015 style, or 'use module::item' in the crate root)
                    rust_path(paths, &rust_module_dir(&f.path), &segs)
                }
            }
        }
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => {
            let try_base = |base: String| -> Option<Node> {
                let stripped = base
                    .strip_suffix(".js")
                    .or_else(|| base.strip_suffix(".mjs"))
                    .or_else(|| base.strip_suffix(".jsx"))
                    .unwrap_or(&base);
                let mut c = vec![base.clone()];
                for b in [base.as_str(), stripped] {
                    for ext in ["ts", "tsx", "js", "jsx", "mjs", "cjs", "d.ts", "mts"] {
                        c.push(format!("{b}.{ext}"));
                    }
                    for ext in ["ts", "tsx", "js", "jsx", "mjs"] {
                        c.push(format!("{b}/index.{ext}"));
                    }
                }
                paths.first_file(&c)
            };
            if path.starts_with('.') {
                return try_base(join(dir, path));
            }
            for m in manifests
                .iter()
                .filter(|m| m.kind == ManifestKind::Npm && !m.name.is_empty())
            {
                if path == m.name {
                    return try_base(join(&m.dir, "src/index"))
                        .or_else(|| try_base(join(&m.dir, "index")))
                        .or_else(|| paths.dir(&m.dir));
                }
                if let Some(rest) = path.strip_prefix(&m.name).and_then(|r| r.strip_prefix('/')) {
                    return try_base(join(&m.dir, rest))
                        .or_else(|| try_base(join(&join(&m.dir, "src"), rest)));
                }
            }
            // path aliases such as @/x or ~/x: try from each ancestor's src
            let rest = path
                .strip_prefix("@/")
                .or_else(|| path.strip_prefix("~/"))?;
            let mut base = dir;
            loop {
                if let Some(n) =
                    try_base(join(&join(base, "src"), rest)).or_else(|| try_base(join(base, rest)))
                {
                    return Some(n);
                }
                if base.is_empty() {
                    return None;
                }
                base = parent_path(base);
            }
        }
        Lang::Python => {
            let dots = path.bytes().take_while(|&b| b == b'.').count();
            let module = path[dots..].replace('.', "/");
            let try_at = |base: &str| -> Option<Node> {
                let p = join(base, &module);
                if module.is_empty() {
                    return paths
                        .first_file(&[format!("{}/__init__.py", base)])
                        .or_else(|| paths.dir(base));
                }
                paths
                    .first_file(&[
                        format!("{p}.py"),
                        format!("{p}/__init__.py"),
                        format!("{p}.pyi"),
                    ])
                    .or_else(|| paths.dir(&p))
            };
            if dots > 0 {
                let mut base = dir;
                for _ in 1..dots {
                    base = parent_path(base);
                }
                return try_at(base);
            }
            let mut base = dir;
            loop {
                if let Some(n) = try_at(base).or_else(|| try_at(&join(base, "src"))) {
                    return Some(n);
                }
                if base.is_empty() {
                    return None;
                }
                base = parent_path(base);
            }
        }
        Lang::C | Lang::Cpp => paths
            .file(&join(dir, path))
            .or_else(|| paths.by_suffix(path.trim_start_matches("./"), &f.path, facts)),
        Lang::Java => {
            let p = path.replace('.', "/");
            if let Some(pkg) = p.strip_suffix("/*") {
                let suffix = format!("/{pkg}");
                return paths
                    .dirs
                    .iter()
                    .filter(|(d, _)| d.as_str() == pkg || d.ends_with(&suffix))
                    .map(|(_, &d)| Node::Dir(d))
                    .min();
            }
            paths.by_suffix(&format!("{p}.java"), &f.path, facts)
        }
        Lang::Swift | Lang::Other => None,
    }
}

const SELF_NAMES: [&str; 5] = ["self", "this", "Self", "cls", "super"];

pub fn resolve(input: &Input) -> Index {
    let facts = input.facts;
    let mut index = Index {
        root: input.root.to_string(),
        name: input.name.to_string(),
        head: input.head.to_string(),
        ..Index::default()
    };

    // directories
    index.dirs.push(Dir {
        name: input.name.to_string(),
        path: String::new(),
        parent: NONE,
        ..Dir::default()
    });
    let mut dir_ids: HashMap<String, u32> = HashMap::new();
    dir_ids.insert(String::new(), 0);
    fn dir_of(path: &str, index: &mut Index, ids: &mut HashMap<String, u32>) -> u32 {
        if let Some(&d) = ids.get(path) {
            return d;
        }
        let parent = dir_of(parent_path(path), index, ids);
        let id = index.dirs.len() as u32;
        index.dirs.push(Dir {
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            path: path.to_string(),
            parent,
            ..Dir::default()
        });
        index.dirs[parent as usize].dirs.push(id);
        ids.insert(path.to_string(), id);
        id
    }

    // files and symbols
    let mut stats: HashMap<Lang, LangStat> = HashMap::new();
    for (fi, f) in facts.iter().enumerate() {
        let dir = dir_of(parent_path(&f.path), &mut index, &mut dir_ids);
        index.dirs[dir as usize].files.push(fi as u32);
        let sym0 = index.syms.len() as u32;
        for s in &f.syms {
            let parent = if s.parent == NONE {
                NONE
            } else {
                sym0 + s.parent
            };
            let depth = if parent == NONE {
                0
            } else {
                index.syms[parent as usize].depth.saturating_add(1)
            };
            index.syms.push(Sym {
                name: s.name.clone(),
                kind: s.kind,
                file: fi as u32,
                parent,
                a: s.a.max(1),
                b: s.b.max(s.a).min(f.lines.max(1)),
                depth,
                sig: s.sig.clone(),
                doc: s.doc.clone(),
                public: s.public,
                test: s.test || f.test,
                cx: s.cx,
            });
        }
        let shape = index.shapes.len() as u32;
        index.shapes.extend_from_slice(&f.shapes);
        index
            .shapes
            .resize((shape + f.lines) as usize, Shape::default());
        index.files.push(File {
            name: f.path.rsplit('/').next().unwrap_or(&f.path).to_string(),
            path: f.path.clone(),
            dir,
            lang: f.lang,
            lines: f.lines,
            test: f.test,
            generated: f.generated,
            outlined: f.outlined,
            shape,
            sym0,
            sym1: index.syms.len() as u32,
            churn: 0,
            recent: 0,
            last: 0,
        });
        index.total_lines += f.lines as u64;
        let st = stats.entry(f.lang).or_default();
        st.files += 1;
        st.lines += f.lines;
        st.syms += f.syms.len() as u32;
        if f.lang != Lang::Other {
            if f.outlined {
                st.parsed += 1
            } else {
                st.failed += 1
            }
        }
        if f.lang == Lang::Go
            && !f.package.is_empty()
            && index.dirs[dir as usize].pkg.is_empty()
            && !f.test
        {
            index.dirs[dir as usize].pkg = f.package.clone();
        }
    }
    index.langs = stats.into_iter().collect();
    index
        .langs
        .sort_by(|a, b| b.1.lines.cmp(&a.1.lines).then(a.0.cmp(&b.0)));
    for m in input.manifests {
        if let Some(&d) = dir_ids.get(&m.dir)
            && d != 0
            && index.dirs[d as usize].pkg.is_empty()
            && m.kind != ManifestKind::Go
        {
            index.dirs[d as usize].pkg = m.name.clone();
        }
    }

    // imports
    let mut by_name: HashMap<&str, Vec<u32>> = HashMap::new();
    for (fi, f) in facts.iter().enumerate() {
        by_name
            .entry(f.path.rsplit('/').next().unwrap_or(&f.path))
            .or_default()
            .push(fi as u32);
    }
    let paths = Paths {
        files: facts
            .iter()
            .enumerate()
            .map(|(i, f)| (f.path.as_str(), i as u32))
            .collect(),
        dirs: dir_ids,
        by_name,
    };
    // per file: what each bound name points at, and everything it imports
    let mut aliases: Vec<HashMap<&str, Node>> = Vec::with_capacity(facts.len());
    let mut imported: Vec<Vec<Node>> = Vec::with_capacity(facts.len());
    let mut import_weights: HashMap<(u32, Node), u32> = HashMap::new();
    for (fi, f) in facts.iter().enumerate() {
        let mut alias = HashMap::new();
        let mut targets = Vec::new();
        for imp in &f.imports {
            let Some(target) = resolve_import(f, &imp.path, &paths, facts, input.manifests) else {
                continue;
            };
            if target == Node::File(fi as u32) {
                continue;
            }
            *import_weights.entry((fi as u32, target)).or_insert(0) += 1;
            if !targets.contains(&target) {
                targets.push(target);
            }
            for name in imp.names.split(' ').filter(|n| !n.is_empty()) {
                alias.insert(name, target);
            }
            if f.lang == Lang::Go && imp.names.is_empty() {
                // the package name is the directory's declared package, by convention its last path segment
                if let Node::Dir(d) = target {
                    let pkg = index.dirs[d as usize].pkg.as_str();
                    let seg = imp.path.rsplit('/').next().unwrap_or("");
                    let name = facts
                        .iter()
                        .find(|x| {
                            !x.package.is_empty()
                                && x.package == pkg
                                && parent_path(&x.path) == index.dirs[d as usize].path
                        })
                        .map(|x| x.package.as_str())
                        .unwrap_or(seg);
                    alias.insert(name, target);
                }
            }
        }
        aliases.push(alias);
        imported.push(targets);
    }
    index.imports = import_weights
        .into_iter()
        .map(|((file, target), weight)| Import {
            file,
            target,
            weight,
        })
        .collect();
    index.imports.sort_by_key(|a| (a.file, a.target));

    // names
    let mut defs: HashMap<&str, Vec<u32>> = HashMap::new();
    for (i, s) in index.syms.iter().enumerate() {
        defs.entry(short_name(&s.name)).or_default().push(i as u32);
    }
    let within = |file: u32, target: Node, index: &Index| -> bool {
        match target {
            Node::File(t) => t == file,
            Node::Dir(d) => {
                let mut x = index.files[file as usize].dir;
                // a directory import reaches the package itself, and for path-like module systems what lies below it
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
        }
    };
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    let mut file_edges: HashMap<(u32, u32), u32> = HashMap::new();
    let mut scored: Vec<(i32, u32)> = Vec::new();
    let mut maybe = vec![false; index.syms.len()];
    let mut sure: Vec<(u32, u32)> = Vec::new();
    // what a field holds: by owning type, and by field name alone when every declaration agrees
    let mut field_types: HashMap<(&str, &str), &str> = HashMap::new();
    let mut field_any: HashMap<&str, &str> = HashMap::new();
    for f in facts {
        for d in &f.fields {
            let (owner, name, ty) = (f.name_of(d.owner), f.name_of(d.name), f.name_of(d.ty));
            field_types.insert((owner, name), ty);
            field_any
                .entry(name)
                .and_modify(|e| {
                    if *e != ty {
                        *e = "";
                    }
                })
                .or_insert(ty);
        }
    }
    let type_names: HashSet<&str> = index
        .syms
        .iter()
        .filter(|s| s.kind.is_type() || s.kind == SymKind::Impl)
        .map(container_name)
        .collect();
    for (fi, f) in facts.iter().enumerate() {
        let fi = fi as u32;
        let file = &index.files[fi as usize];
        let family = f.lang.family();
        for r in &f.refs {
            let name = f.name_of(r.name);
            let Some(cands) = defs.get(name) else {
                continue;
            };
            index.seen_refs += 1;
            let mut qual = f.name_of(r.qual);
            let from = if r.sym == NONE {
                NONE
            } else {
                file.sym0 + r.sym
            };
            let mut how = r.how;
            if how == HOW_FIELD {
                let owner = f.name_of(r.owner);
                let owner = if SELF_NAMES.contains(&owner) {
                    self_type(&index, from)
                } else {
                    owner
                };
                let ty = field_types
                    .get(&(owner, qual))
                    .or_else(|| field_any.get(qual))
                    .copied()
                    .unwrap_or("");
                if ty.is_empty() {
                    how = HOW_PLAIN;
                } else {
                    (qual, how) = (ty, HOW_TYPED);
                }
            }
            if SELF_NAMES.contains(&qual) {
                how = HOW_PLAIN;
            }
            if matches!(how, HOW_TYPED | HOW_GUESS) && !type_names.contains(qual) {
                if how == HOW_TYPED && qual.len() > 2 {
                    // a method of a type defined outside the repository (the standard library, a dependency)
                    index.external += 1;
                    continue;
                }
                how = HOW_OPAQUE;
            }
            let opaque = how == HOW_OPAQUE;
            let typed = matches!(how, HOW_TYPED | HOW_GUESS);
            let alias_target = if qual.is_empty() || opaque {
                None
            } else {
                aliases[fi as usize].get(qual).copied()
            };
            let name_target = aliases[fi as usize].get(name).copied();
            let self_qual = SELF_NAMES.contains(&qual);
            let self_ty = if self_qual {
                self_type(&index, from)
            } else {
                ""
            };
            let from_top = if from == NONE {
                NONE
            } else {
                index.top_of(from)
            };
            scored.clear();
            let mut in_family = 0;
            for &c in cands {
                let cs = &index.syms[c as usize];
                let cf = &index.files[cs.file as usize];
                if c == from {
                    continue;
                }
                if cf.lang.family() != family {
                    // a long name called from another language is most likely a foreign-function call
                    if r.call && name.len() >= 8 {
                        maybe[c as usize] = true;
                    }
                    continue;
                }
                // a symbol does not refer to its own container by using a member name, nor to its own members' definitions
                if from != NONE && (index.syms[from as usize].parent == c && !r.call) {
                    continue;
                }
                in_family += 1;
                let mut score = 0i32;
                if !qual.is_empty() && !opaque {
                    let container = if cs.parent != NONE {
                        container_name(&index.syms[cs.parent as usize])
                    } else {
                        ""
                    };
                    let own = &cs.name[..cs.name.len() - name.len()];
                    let own = own.trim_end_matches(['.', ':']);
                    let own = if own.is_empty() { "" } else { short_name(own) };
                    if container == qual || own == qual {
                        score += 1000;
                    }
                    // self.method() where the method sits in another block or file of the same type
                    if self_qual && !self_ty.is_empty() && (container == self_ty || own == self_ty)
                    {
                        score += 1000;
                    }
                    if alias_target.is_some_and(|t| within(cs.file, t, &index)) {
                        score += 600;
                    }
                    if self_qual && from_top != NONE && index.top_of(c) == from_top {
                        score += 500;
                    }
                }
                if name_target.is_some_and(|t| within(cs.file, t, &index)) {
                    score += 400;
                }
                if cs.file == fi {
                    // a bare name defined in this very file is that definition, whatever else is imported
                    score += if qual.is_empty() && cs.kind != SymKind::Method {
                        720
                    } else {
                        300
                    };
                } else if cf.dir == file.dir {
                    score += if matches!(f.lang, Lang::Go | Lang::Java | Lang::Swift) {
                        260
                    } else {
                        200
                    };
                } else if imported[fi as usize]
                    .iter()
                    .any(|&t| within(cs.file, t, &index))
                {
                    score += 220;
                } else if f.lang == Lang::Swift {
                    // one module per target directory tree: siblings under the same top-level directory see each other
                    let top = |p: &str| p.split('/').next().unwrap_or("").len();
                    if cf.path[..top(&cf.path)] == file.path[..top(&file.path)] {
                        score += 200;
                    }
                }
                // an unqualified method call on some value says nothing about which type it is
                if !qual.is_empty()
                    && score < 500
                    && cs.kind == SymKind::Method
                    && alias_target.is_none()
                    && !self_qual
                    && cs.file != fi
                {
                    score -= 150;
                }
                if qual.is_empty()
                    && cs.kind == SymKind::Method
                    && cs.file != fi
                    && f.lang != Lang::Rust
                {
                    score -= 120;
                }
                if r.call {
                    score += if cs.kind.callable() || cs.kind == SymKind::Macro {
                        30
                    } else if cs.kind.is_type() {
                        20
                    } else {
                        -40
                    };
                } else if cs.kind.is_type()
                    || matches!(cs.kind, SymKind::Const | SymKind::Static | SymKind::Var)
                {
                    score += 30;
                }
                if cs.test && !file.test {
                    score -= 200;
                }
                score -= cs.depth as i32 * 5;
                scored.push((score, c));
            }
            if scored.is_empty() {
                continue;
            }
            scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            let best = scored[0].0;
            if typed && best >= 1000 {
                // the receiver's type is known and has this member: nothing else is a candidate
                scored.retain(|s| s.0 >= 1000);
            }
            let local = best >= 190;
            let ties = scored.iter().take_while(|s| s.0 == best).count();
            let accept = if local {
                ties <= 2 || best >= 500
            } else {
                in_family == 1 && name.len() >= 5 && best > -100
            };
            if !accept {
                index.unresolved += 1;
                // any of them may be the one meant: none can be called unused
                for &(_, c) in &scored {
                    maybe[c as usize] = true;
                }
                continue;
            }
            if typed && best >= 1000 {
                index.typed += 1;
            }
            for &(_, to) in scored.iter().take(if local { ties.min(2) } else { 1 }) {
                if best >= 500 && ties == 1 && from != NONE {
                    sure.push((from, to));
                }
                if from == NONE {
                    *file_edges.entry((fi, to)).or_insert(0) += r.count;
                } else if to != from && (r.call || !is_ancestor(&index, to, from)) {
                    *edges.entry((from, to)).or_insert(0) += r.count;
                }
            }
        }
    }
    index.maybe_called = maybe;
    sure.sort_unstable();
    sure.dedup();
    index.sure = sure;
    index.refs = edges
        .into_iter()
        .map(|((from, to), weight)| Ref { from, to, weight })
        .collect();
    index.refs.sort_by_key(|a| (a.from, a.to));
    index.file_refs = file_edges
        .into_iter()
        .map(|((from, to), weight)| Ref { from, to, weight })
        .collect();
    index.file_refs.sort_by_key(|a| (a.from, a.to));
    index
}

/// The type name a symbol stands for as a container: 'Foo' for struct Foo, for impl Foo and for impl Trait for Foo.
fn container_name(s: &Sym) -> &str {
    let name = s.name.rsplit(' ').next().unwrap_or(&s.name);
    short_name(name)
}

/// The type whose member the symbol is: what 'self' means inside it.
fn self_type(index: &Index, mut s: u32) -> &str {
    while s != NONE {
        let sym = &index.syms[s as usize];
        if sym.kind.is_type() || sym.kind == SymKind::Impl {
            return container_name(sym);
        }
        if let Some(i) = sym.name.rfind(['.', ':']) {
            return short_name(sym.name[..i].trim_end_matches(['.', ':']));
        }
        s = sym.parent;
    }
    ""
}

fn is_ancestor(index: &Index, anc: u32, mut s: u32) -> bool {
    while s != NONE {
        if s == anc {
            return true;
        }
        s = index.syms[s as usize].parent;
    }
    false
}

/// Per-path history counts (commits ever, commits in the recent window, last commit time) folded into the index.
pub fn apply_history(index: &mut Index, history: &HashMap<String, (u32, u32, u64)>) {
    for f in &mut index.files {
        if let Some(&(churn, recent, last)) = history.get(&f.path) {
            (f.churn, f.recent, f.last) = (churn, recent, last);
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::facts::{RawImport, RawRef, RawSym};

    /// A small builder for facts in tests: 'sym' adds a symbol, 'call'/'uses' add a reference from the last symbol.
    pub struct F(pub FileFacts);
    impl F {
        pub fn new(path: &str, lines: u32) -> F {
            let mut f = FileFacts::plain(path, &"x\n".repeat(lines as usize));
            f.outlined = true;
            F(f)
        }
        pub fn package(mut self, p: &str) -> F {
            self.0.package = p.into();
            self
        }
        pub fn import(mut self, path: &str, names: &str) -> F {
            self.0.imports.push(RawImport {
                path: path.into(),
                names: names.into(),
            });
            self
        }
        pub fn sym(mut self, name: &str, kind: SymKind, a: u32, b: u32) -> F {
            let parent = self
                .0
                .syms
                .iter()
                .rposition(|s| s.a <= a && s.b >= b)
                .map(|i| i as u32)
                .unwrap_or(NONE);
            self.0.syms.push(RawSym {
                name: name.into(),
                kind,
                a,
                b,
                parent,
                sig: format!("{} {name}()", kind.name()),
                doc: String::new(),
                public: true,
                test: false,
                cx: 1,
            });
            self
        }
        fn name(&mut self, n: &str) -> u32 {
            if n.is_empty() {
                return NONE;
            }
            match self.0.names.iter().position(|x| x == n) {
                Some(i) => i as u32,
                None => {
                    self.0.names.push(n.into());
                    self.0.names.len() as u32 - 1
                }
            }
        }
        fn reference(mut self, name: &str, call: bool) -> F {
            let (qual, name) = match name.rsplit_once('.') {
                Some((q, n)) => (q, n),
                None => ("", name),
            };
            let (n, q) = (self.name(name), self.name(qual));
            let sym = if self.0.syms.is_empty() {
                NONE
            } else {
                self.0.syms.len() as u32 - 1
            };
            self.0.refs.push(RawRef {
                sym,
                name: n,
                qual: q,
                call,
                count: 1,
                how: HOW_PLAIN,
                owner: NONE,
            });
            self
        }
        pub fn call(self, name: &str) -> F {
            self.reference(name, true)
        }
        pub fn uses(self, name: &str) -> F {
            self.reference(name, false)
        }
    }

    pub fn build(files: Vec<F>, manifests: &[Manifest]) -> Index {
        let mut facts: Vec<FileFacts> = files.into_iter().map(|f| f.0).collect();
        facts.sort_by(|a, b| a.path.cmp(&b.path));
        resolve(&Input {
            root: "/repo",
            name: "repo",
            head: "abc1234",
            facts: &facts,
            manifests,
        })
    }

    pub fn sym(index: &Index, name: &str) -> u32 {
        index
            .syms
            .iter()
            .position(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol {name}")) as u32
    }

    pub fn has_ref(index: &Index, from: &str, to: &str) -> bool {
        let (a, b) = (sym(index, from), sym(index, to));
        index.refs.iter().any(|r| r.from == a && r.to == b)
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn go_mod() -> Vec<Manifest> {
        vec![Manifest {
            dir: String::new(),
            kind: ManifestKind::Go,
            name: "example.com/app".into(),
        }]
    }

    #[test]
    fn directories_files_and_symbols_get_dense_ids() {
        let index = build(
            vec![
                F::new("cmd/app/main.go", 10).sym("main", SymKind::Fn, 1, 5),
                F::new("internal/store/store.go", 20)
                    .sym("Store", SymKind::Struct, 1, 4)
                    .sym("Store.Get", SymKind::Method, 6, 9),
            ],
            &[],
        );
        assert_eq!(
            index
                .dirs
                .iter()
                .map(|d| d.path.as_str())
                .collect::<Vec<_>>(),
            ["", "cmd", "cmd/app", "internal", "internal/store"]
        );
        assert_eq!(index.files[1].sym0..index.files[1].sym1, 1..3);
        assert_eq!(index.total_lines, 30);
        assert_eq!(index.sym_at_line(1, 7), Some(2));
        assert_eq!(index.sym_at_line(1, 5), None);
    }

    #[test]
    fn a_go_import_resolves_to_the_package_directory_and_gates_a_qualified_call() {
        let index = build(
            vec![
                F::new("cmd/app/main.go", 10)
                    .package("main")
                    .import("example.com/app/internal/store", "")
                    .sym("main", SymKind::Fn, 1, 5)
                    .call("store.Open"),
                F::new("internal/store/store.go", 20).package("store").sym(
                    "Open",
                    SymKind::Fn,
                    1,
                    4,
                ),
                F::new("internal/other/other.go", 20).package("other").sym(
                    "Open",
                    SymKind::Fn,
                    1,
                    4,
                ),
            ],
            &go_mod(),
        );
        assert_eq!(index.imports.len(), 1);
        assert_eq!(
            index.imports[0].target,
            Node::Dir(index.dir_by_path("internal/store").unwrap())
        );
        let main = sym(&index, "main");
        let targets: Vec<u32> = index
            .refs
            .iter()
            .filter(|r| r.from == main)
            .map(|r| r.to)
            .collect();
        assert_eq!(
            targets,
            [index.files[index.file_by_path("internal/store/store.go").unwrap() as usize].sym0]
        );
    }

    #[test]
    fn the_same_package_beats_a_stranger_and_ambiguous_strangers_are_dropped() {
        let index = build(
            vec![
                F::new("a/x.go", 10)
                    .sym("run", SymKind::Fn, 1, 5)
                    .call("helper")
                    .call("faraway")
                    .call("Shutdown"),
                F::new("a/y.go", 10).sym("helper", SymKind::Fn, 1, 5),
                F::new("b/z.go", 10)
                    .sym("helper", SymKind::Fn, 1, 5)
                    .sym("faraway", SymKind::Fn, 6, 7)
                    .sym("Shutdown", SymKind::Fn, 8, 9),
                F::new("c/z.go", 10).sym("faraway", SymKind::Fn, 1, 5),
            ],
            &[],
        );
        let run = sym(&index, "run");
        let to: Vec<&str> = index
            .refs
            .iter()
            .filter(|r| r.from == run)
            .map(|r| {
                index.files[index.syms[r.to as usize].file as usize]
                    .path
                    .as_str()
            })
            .collect();
        // helper in the same directory; Shutdown is unique in the repository; faraway is ambiguous and far, so dropped
        assert_eq!(to, ["a/y.go", "b/z.go"]);
        assert_eq!(index.unresolved, 1);
    }

    #[test]
    fn a_qualifier_naming_the_container_picks_that_type() {
        let index = build(
            vec![
                F::new("src/a.rs", 30)
                    .sym("impl Parser", SymKind::Impl, 1, 10)
                    .sym("new", SymKind::Method, 2, 4)
                    .sym("impl Lexer", SymKind::Impl, 11, 20)
                    .sym("new", SymKind::Method, 12, 14)
                    .sym("start", SymKind::Fn, 21, 30)
                    .call("Lexer.new"),
            ],
            &[],
        );
        let start = sym(&index, "start");
        let to: Vec<u32> = index
            .refs
            .iter()
            .filter(|r| r.from == start)
            .map(|r| index.syms[r.to as usize].a)
            .collect();
        assert_eq!(to, [12]);
    }

    #[test]
    fn rust_use_paths_reach_module_files() {
        let manifests = vec![
            Manifest {
                dir: "crates/core".into(),
                kind: ManifestKind::Cargo,
                name: "my-core".into(),
            },
            Manifest {
                dir: "crates/app".into(),
                kind: ManifestKind::Cargo,
                name: "app".into(),
            },
        ];
        let index = build(
            vec![
                F::new("crates/core/src/lib.rs", 5).import("mod:graph", "graph"),
                F::new("crates/core/src/graph.rs", 20).sym("build", SymKind::Fn, 1, 9),
                F::new("crates/core/src/flow/mod.rs", 20)
                    .import("crate::graph::build", "build")
                    .import("super::graph", "graph")
                    .sym("levels", SymKind::Fn, 1, 9)
                    .call("build"),
                F::new("crates/app/src/main.rs", 20)
                    .import("my_core::graph::build", "build")
                    .sym("main", SymKind::Fn, 1, 9)
                    .call("build"),
                F::new("crates/app/src/build.rs", 20).sym("build", SymKind::Fn, 1, 9),
            ],
            &manifests,
        );
        let graph = Node::File(index.file_by_path("crates/core/src/graph.rs").unwrap());
        let of = |p: &str| -> Vec<Node> {
            let f = index.file_by_path(p).unwrap();
            index
                .imports
                .iter()
                .filter(|i| i.file == f)
                .map(|i| i.target)
                .collect()
        };
        assert_eq!(of("crates/core/src/lib.rs"), [graph]);
        assert_eq!(of("crates/core/src/flow/mod.rs"), [graph]);
        assert_eq!(of("crates/app/src/main.rs"), [graph]);
        // main.rs imports 'build' from the other crate, so the sibling build.rs is not what it calls
        let main = sym(&index, "main");
        let to: Vec<&str> = index
            .refs
            .iter()
            .filter(|r| r.from == main)
            .map(|r| {
                index.files[index.syms[r.to as usize].file as usize]
                    .path
                    .as_str()
            })
            .collect();
        assert_eq!(to, ["crates/core/src/graph.rs"]);
    }

    #[test]
    fn relative_module_specifiers_python_modules_includes_and_java_imports_resolve() {
        let index = build(
            vec![
                F::new("web/src/app.ts", 5)
                    .import("./util/format.js", "fmt")
                    .import("../lib", "lib"),
                F::new("web/src/util/format.ts", 5),
                F::new("web/lib/index.ts", 5),
                F::new("py/pkg/a.py", 5)
                    .import(".b", "thing")
                    .import("pkg.sub.c", "c"),
                F::new("py/pkg/b.py", 5),
                F::new("py/pkg/sub/c.py", 5),
                F::new("native/src/render.c", 5)
                    .import("render.h", "")
                    .import("util/math.h", ""),
                F::new("native/src/render.h", 5),
                F::new("native/include/util/math.h", 5),
                F::new("java/src/com/x/App.java", 5).import("com.x.store.Store", "Store"),
                F::new("java/src/com/x/store/Store.java", 5),
            ],
            &[],
        );
        let of = |p: &str| -> Vec<String> {
            let f = index.file_by_path(p).unwrap();
            index
                .imports
                .iter()
                .filter(|i| i.file == f)
                .map(|i| index.locate(i.target))
                .collect()
        };
        assert_eq!(
            of("web/src/app.ts"),
            ["web/lib/index.ts", "web/src/util/format.ts"]
        );
        assert_eq!(of("py/pkg/a.py"), ["py/pkg/b.py", "py/pkg/sub/c.py"]);
        assert_eq!(
            of("native/src/render.c"),
            ["native/include/util/math.h", "native/src/render.h"]
        );
        assert_eq!(
            of("java/src/com/x/App.java"),
            ["java/src/com/x/store/Store.java"]
        );
    }

    #[test]
    fn languages_do_not_resolve_into_each_other() {
        let index = build(
            vec![
                F::new("a/x.go", 10)
                    .sym("run", SymKind::Fn, 1, 5)
                    .call("render"),
                F::new("a/y.ts", 10).sym("render", SymKind::Fn, 1, 5),
            ],
            &[],
        );
        assert!(index.refs.is_empty());
    }

    #[test]
    fn history_lands_on_files() {
        let mut index = build(vec![F::new("a.go", 3)], &[]);
        apply_history(
            &mut index,
            &HashMap::from([("a.go".to_string(), (7, 2, 1_700_000_000))]),
        );
        assert_eq!(
            (
                index.files[0].churn,
                index.files[0].recent,
                index.files[0].last
            ),
            (7, 2, 1_700_000_000)
        );
    }
}
