//! The data model: directories, files, symbols with line ranges, reference and import edges, history counts.
//!
//! Three id spaces (directory, file, symbol), each a dense u32 index into its vector. Symbols of one file are
//! contiguous and sorted by start line, outer before inner, so a line is found by a short scan.

pub const NONE: u32 = u32::MAX;

/// Anything that can be selected, hovered or commented on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Node {
    Dir(u32),
    File(u32),
    Sym(u32),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
#[repr(u8)]
pub enum Lang {
    Rust = 0,
    Go = 1,
    C = 2,
    Cpp = 3,
    Python = 4,
    TypeScript = 5,
    Tsx = 6,
    JavaScript = 7,
    Java = 8,
    Swift = 9,
    Other = 10,
}

impl Lang {
    pub const ALL: [Lang; 11] = [
        Lang::Rust,
        Lang::Go,
        Lang::C,
        Lang::Cpp,
        Lang::Python,
        Lang::TypeScript,
        Lang::Tsx,
        Lang::JavaScript,
        Lang::Java,
        Lang::Swift,
        Lang::Other,
    ];
    pub fn from_u8(v: u8) -> Lang {
        Lang::ALL.get(v as usize).copied().unwrap_or(Lang::Other)
    }
    pub fn name(self) -> &'static str {
        match self {
            Lang::Rust => "Rust",
            Lang::Go => "Go",
            Lang::C => "C",
            Lang::Cpp => "C++",
            Lang::Python => "Python",
            Lang::TypeScript => "TypeScript",
            Lang::Tsx => "TSX",
            Lang::JavaScript => "JavaScript",
            Lang::Java => "Java",
            Lang::Swift => "Swift",
            Lang::Other => "other",
        }
    }
    /// Languages whose symbols may refer to each other by name.
    pub fn family(self) -> u8 {
        match self {
            Lang::TypeScript | Lang::Tsx | Lang::JavaScript => 5,
            Lang::C | Lang::Cpp => 2,
            other => other as u8,
        }
    }
    /// The language of a path by its extension; Other for anything without a grammar.
    pub fn of_path(path: &str) -> Lang {
        let name = path.rsplit('/').next().unwrap_or(path);
        let ext = match name.rfind('.') {
            Some(i) if i > 0 => &name[i + 1..],
            _ => "",
        };
        match ext.to_ascii_lowercase().as_str() {
            "rs" => Lang::Rust,
            "go" => Lang::Go,
            "c" | "h" | "m" => Lang::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "mm" | "inl" => Lang::Cpp,
            "py" | "pyi" => Lang::Python,
            "ts" | "mts" | "cts" => Lang::TypeScript,
            "tsx" => Lang::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Lang::JavaScript,
            "java" => Lang::Java,
            "swift" => Lang::Swift,
            _ => Lang::Other,
        }
    }
    /// Whether '#' starts a line comment (the fallback tokenizer needs to know).
    pub fn hash_comments(self) -> bool {
        matches!(self, Lang::Python | Lang::Other)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum SymKind {
    Fn = 0,
    Method = 1,
    Struct = 2,
    Enum = 3,
    Trait = 4,
    Impl = 5,
    Class = 6,
    Interface = 7,
    Type = 8,
    Const = 9,
    Static = 10,
    Macro = 11,
    Mod = 12,
    Var = 13,
}

impl SymKind {
    pub fn from_u8(v: u8) -> SymKind {
        const ALL: [SymKind; 14] = [
            SymKind::Fn,
            SymKind::Method,
            SymKind::Struct,
            SymKind::Enum,
            SymKind::Trait,
            SymKind::Impl,
            SymKind::Class,
            SymKind::Interface,
            SymKind::Type,
            SymKind::Const,
            SymKind::Static,
            SymKind::Macro,
            SymKind::Mod,
            SymKind::Var,
        ];
        ALL.get(v as usize).copied().unwrap_or(SymKind::Var)
    }
    pub fn name(self) -> &'static str {
        match self {
            SymKind::Fn => "fn",
            SymKind::Method => "method",
            SymKind::Struct => "struct",
            SymKind::Enum => "enum",
            SymKind::Trait => "trait",
            SymKind::Impl => "impl",
            SymKind::Class => "class",
            SymKind::Interface => "interface",
            SymKind::Type => "type",
            SymKind::Const => "const",
            SymKind::Static => "static",
            SymKind::Macro => "macro",
            SymKind::Mod => "mod",
            SymKind::Var => "var",
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            SymKind::Fn | SymKind::Method => "ƒ",
            SymKind::Struct | SymKind::Class => "▣",
            SymKind::Enum => "◫",
            SymKind::Trait | SymKind::Interface => "◇",
            SymKind::Impl => "▤",
            SymKind::Type => "≡",
            SymKind::Const | SymKind::Static | SymKind::Var => "π",
            SymKind::Macro => "!",
            SymKind::Mod => "▦",
        }
    }
    pub fn callable(self) -> bool {
        matches!(self, SymKind::Fn | SymKind::Method)
    }
    /// Types and the containers that hold members.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            SymKind::Struct
                | SymKind::Enum
                | SymKind::Trait
                | SymKind::Class
                | SymKind::Interface
                | SymKind::Type
        )
    }
    pub fn container(self) -> bool {
        matches!(
            self,
            SymKind::Impl
                | SymKind::Class
                | SymKind::Mod
                | SymKind::Trait
                | SymKind::Interface
                | SymKind::Struct
                | SymKind::Enum
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct Dir {
    pub name: String,
    pub path: String,
    pub parent: u32,
    pub dirs: Vec<u32>,
    pub files: Vec<u32>,
    /// A package or module name, when the directory is one (go package, a Cargo crate, a package.json).
    pub pkg: String,
}

#[derive(Clone, Debug)]
pub struct File {
    pub name: String,
    pub path: String,
    pub dir: u32,
    pub lang: Lang,
    pub lines: u32,
    pub test: bool,
    pub generated: bool,
    /// Whether the grammar parsed it (false: plain file, or the parse failed).
    pub outlined: bool,
    /// First line's index into Index::shapes.
    pub shape: u32,
    /// Its symbols: a contiguous range of Index::syms.
    pub sym0: u32,
    pub sym1: u32,
    pub churn: u32,
    pub recent: u32,
    pub last: u64,
}

#[derive(Clone, Debug)]
pub struct Sym {
    pub name: String,
    pub kind: SymKind,
    pub file: u32,
    /// The enclosing symbol, or NONE.
    pub parent: u32,
    /// First and last line, 1-based, inclusive.
    pub a: u32,
    pub b: u32,
    pub depth: u8,
    pub sig: String,
    pub doc: String,
    pub public: bool,
    pub test: bool,
    /// Branch count of a callable (a rough complexity).
    pub cx: u16,
}

impl Sym {
    /// The last segment of a qualified name: what a reference in source text says.
    pub fn short(&self) -> &str {
        short_name(&self.name)
    }
    pub fn lines(&self) -> u32 {
        self.b - self.a + 1
    }
}

pub fn short_name(name: &str) -> &str {
    match name.rfind(['.', ':']) {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// One source line as the far zoom levels draw it: leading indent (7 bits) with the comment flag in the top bit, and its length.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Shape {
    pub indent: u8,
    pub len: u8,
}

impl Shape {
    pub const COMMENT: u8 = 128;
    pub fn of(line: &str, comment: bool) -> Shape {
        let mut indent = 0usize;
        let mut chars = 0usize;
        let mut leading = true;
        for c in line.chars() {
            let w = if c == '\t' { 4 } else { 1 };
            if leading && (c == ' ' || c == '\t') {
                indent += w;
            } else {
                leading = false;
                chars += w;
            }
        }
        let chars = if line.trim().is_empty() { 0 } else { chars };
        Shape {
            indent: (indent.min(127) as u8)
                | if comment && chars > 0 {
                    Shape::COMMENT
                } else {
                    0
                },
            len: chars.min(255) as u8,
        }
    }
    pub fn is_comment(self) -> bool {
        self.indent & Shape::COMMENT != 0
    }
    pub fn indent(self) -> u32 {
        (self.indent & 127) as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ref {
    pub from: u32,
    pub to: u32,
    pub weight: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Import {
    pub file: u32,
    pub target: Node,
    pub weight: u32,
}

/// Per-language totals, for the project panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LangStat {
    pub files: u32,
    pub lines: u32,
    pub syms: u32,
    pub parsed: u32,
    pub failed: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    pub root: String,
    pub name: String,
    pub head: String,
    pub dirs: Vec<Dir>,
    pub files: Vec<File>,
    pub syms: Vec<Sym>,
    pub shapes: Vec<Shape>,
    /// Symbol-to-symbol references, aggregated.
    pub refs: Vec<Ref>,
    /// References from top-level code of a file (outside any symbol) to a symbol.
    pub file_refs: Vec<Ref>,
    pub imports: Vec<Import>,
    pub total_lines: u64,
    pub langs: Vec<(Lang, LangStat)>,
    /// Names that had candidates but were left unresolved (too ambiguous), and all name references seen.
    pub unresolved: u64,
    pub seen_refs: u64,
    /// Member uses whose receiver has a declared type defined outside the repository.
    pub external: u64,
    /// Per symbol: some call site that could not be linked may be calling it.
    pub maybe_called: Vec<bool>,
    /// Symbol pairs (from, to), sorted, linked on strong evidence: the receiver's type, a qualifier, an import of the name.
    pub sure: Vec<(u32, u32)>,
    /// Member uses linked through the receiver's known type (declared, constructed, or a typed field).
    pub typed: u64,
}

impl Index {
    pub fn file_of(&self, node: Node) -> Option<u32> {
        match node {
            Node::File(f) => Some(f),
            Node::Sym(s) => Some(self.syms[s as usize].file),
            Node::Dir(_) => None,
        }
    }
    pub fn file_syms(&self, file: u32) -> std::ops::Range<u32> {
        let f = &self.files[file as usize];
        f.sym0..f.sym1
    }
    /// The innermost symbol whose range holds 'line' (1-based).
    pub fn sym_at_line(&self, file: u32, line: u32) -> Option<u32> {
        let mut best: Option<u32> = None;
        for s in self.file_syms(file) {
            let o = &self.syms[s as usize];
            if o.a > line {
                break;
            }
            if o.b >= line && best.is_none_or(|b| o.depth >= self.syms[b as usize].depth) {
                best = Some(s);
            }
        }
        best
    }
    /// The outermost symbol enclosing 's' (itself when it is top level).
    pub fn top_of(&self, mut s: u32) -> u32 {
        while self.syms[s as usize].parent != NONE {
            s = self.syms[s as usize].parent;
        }
        s
    }
    pub fn has_children(&self, s: u32) -> bool {
        self.syms.get(s as usize + 1).is_some_and(|n| n.parent == s)
    }
    pub fn label(&self, node: Node) -> &str {
        match node {
            Node::Dir(0) => &self.name,
            Node::Dir(d) => &self.dirs[d as usize].name,
            Node::File(f) => &self.files[f as usize].name,
            Node::Sym(s) => &self.syms[s as usize].name,
        }
    }
    /// 'path' for a file, 'path:line name' for a symbol, 'path/' for a directory: what a note or a copy carries.
    pub fn locate(&self, node: Node) -> String {
        match node {
            Node::Dir(d) => format!(
                "{}/",
                if d == 0 {
                    self.name.as_str()
                } else {
                    self.dirs[d as usize].path.as_str()
                }
            ),
            Node::File(f) => self.files[f as usize].path.clone(),
            Node::Sym(s) => {
                let o = &self.syms[s as usize];
                format!("{}:{} {}", self.files[o.file as usize].path, o.a, o.name)
            }
        }
    }
    pub fn file_by_path(&self, path: &str) -> Option<u32> {
        self.files
            .iter()
            .position(|f| f.path == path)
            .map(|i| i as u32)
    }
    pub fn dir_by_path(&self, path: &str) -> Option<u32> {
        self.dirs
            .iter()
            .position(|d| d.path == path)
            .map(|i| i as u32)
    }
    pub fn shapes_of(&self, file: u32) -> &[Shape] {
        let f = &self.files[file as usize];
        &self.shapes[f.shape as usize..(f.shape + f.lines) as usize]
    }
}

pub fn fmt_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 10_000 {
        format!("{}k", (n as f64 / 1e3).round() as u64)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_keeps_indent_length_and_the_comment_flag() {
        let s = Shape::of("\t  let x = 1;", false);
        assert_eq!((s.indent(), s.len, s.is_comment()), (6, 10, false));
        let c = Shape::of("    // note", true);
        assert_eq!((c.indent(), c.len, c.is_comment()), (4, 7, true));
        assert_eq!(Shape::of("   ", true), Shape { indent: 3, len: 0 });
    }

    #[test]
    fn languages_come_from_extensions_and_share_families() {
        assert_eq!(Lang::of_path("a/b/main.go"), Lang::Go);
        assert_eq!(Lang::of_path("x.TSX"), Lang::Tsx);
        assert_eq!(Lang::of_path("Makefile"), Lang::Other);
        assert_eq!(Lang::of_path(".gitignore"), Lang::Other);
        assert_eq!(Lang::Tsx.family(), Lang::JavaScript.family());
        assert_ne!(Lang::Go.family(), Lang::Rust.family());
    }

    #[test]
    fn counts_format_as_the_prototype_does() {
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_count(1500), "1.5k");
        assert_eq!(fmt_count(12_400), "12k");
        assert_eq!(fmt_count(2_340_000), "2.3M");
    }

    #[test]
    fn short_names_drop_the_qualifier() {
        assert_eq!(short_name("Server.Start"), "Start");
        assert_eq!(short_name("Foo::new"), "new");
        assert_eq!(short_name("main"), "main");
    }
}
