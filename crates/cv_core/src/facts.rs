//! What one file contributes before anything is resolved across files: the unit the indexer extracts in parallel and caches on disk.
use crate::model::{Lang, NONE, Shape, SymKind};

#[derive(Clone, Debug, PartialEq)]
pub struct RawSym {
    pub name: String,
    pub kind: SymKind,
    pub a: u32,
    pub b: u32,
    /// Index of the enclosing symbol in the same file, or NONE.
    pub parent: u32,
    pub sig: String,
    pub doc: String,
    pub public: bool,
    pub test: bool,
    pub cx: u16,
}

/// A name used inside a symbol (or at file level): resolved to a definition later, across files.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawRef {
    /// Index of the innermost enclosing symbol in the same file, or NONE for top-level code.
    pub sym: u32,
    /// Index into FileFacts::names.
    pub name: u32,
    /// Index into FileFacts::names of the qualifier ('pkg' in pkg.Func, 'Type' in Type::new), or NONE.
    pub qual: u32,
    pub call: bool,
    pub count: u32,
    /// What the qualifier is: one of the HOW_ constants.
    pub how: u8,
    /// For HOW_FIELD: index into FileFacts::names of the type that owns the field ('self' for the enclosing type), or NONE.
    pub owner: u32,
}

/// The qualifier is the name as written: a module, a type, a global, or a value nothing is known about.
pub const HOW_PLAIN: u8 = 0;
/// The qualifier is the declared type of the receiver.
pub const HOW_TYPED: u8 = 1;
/// The qualifier is a type guessed from a constructor-like initialiser (Foo::new(), NewFoo(), Foo()).
pub const HOW_GUESS: u8 = 2;
/// The qualifier is a field name, read through a value whose type is RawRef::owner.
pub const HOW_FIELD: u8 = 3;
/// The receiver is a local value or an expression of unknown type: the qualifier says nothing.
pub const HOW_OPAQUE: u8 = 4;

/// A field declared with a nameable type: what lets a.field.method() find the method's type.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawField {
    pub owner: u32,
    pub name: u32,
    pub ty: u32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct RawImport {
    /// The import as the language writes it: a Go import path, a flattened Rust use path, a module specifier, an include path.
    pub path: String,
    /// Local names the import binds, space separated (an alias, the imported items); may be empty.
    pub names: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileFacts {
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub lang: Lang,
    pub lines: u32,
    pub test: bool,
    pub generated: bool,
    pub outlined: bool,
    /// The package the file declares (Go package clause, Java package), if any.
    pub package: String,
    pub shapes: Vec<Shape>,
    pub syms: Vec<RawSym>,
    pub names: Vec<String>,
    pub refs: Vec<RawRef>,
    pub fields: Vec<RawField>,
    pub imports: Vec<RawImport>,
}

impl FileFacts {
    /// A file with no outline: its lines and nothing else.
    pub fn plain(path: &str, text: &str) -> FileFacts {
        let (test, generated) = classify_path(path);
        let shapes: Vec<Shape> = text.lines().map(|l| Shape::of(l, false)).collect();
        FileFacts {
            path: path.to_string(),
            size: text.len() as u64,
            mtime: 0,
            lang: Lang::of_path(path),
            lines: shapes.len().max(1) as u32,
            test,
            generated: generated || looks_generated(text),
            outlined: false,
            package: String::new(),
            shapes: if shapes.is_empty() {
                vec![Shape::default()]
            } else {
                shapes
            },
            syms: Vec::new(),
            names: Vec::new(),
            refs: Vec::new(),
            fields: Vec::new(),
            imports: Vec::new(),
        }
    }
    pub fn name_of(&self, i: u32) -> &str {
        if i == NONE {
            ""
        } else {
            &self.names[i as usize]
        }
    }
}

/// A module or package root found in the repository: what import paths are resolved against.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// Directory of the manifest, repository relative ("" for the root).
    pub dir: String,
    pub kind: ManifestKind,
    /// Go module path, Cargo package name, npm package name.
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManifestKind {
    Go,
    Cargo,
    Npm,
}

/// (is test code, is generated or vendored) from the path alone.
pub fn classify_path(path: &str) -> (bool, bool) {
    let lower = path.to_ascii_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let stem = name.split('.').next().unwrap_or(name);
    let in_dir = |d: &str| lower.starts_with(&format!("{d}/")) || lower.contains(&format!("/{d}/"));
    let test = name.ends_with("_test.go")
        || name.ends_with("_test.rs")
        || name.ends_with("_tests.rs")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("tests") && name.ends_with(".swift")
        || stem.ends_with("test") && name.ends_with(".java")
        || in_dir("tests")
        || in_dir("test")
        || in_dir("__tests__")
        || in_dir("testdata")
        || in_dir("fixtures")
        || in_dir("e2e");
    let generated = name.ends_with(".pb.go")
        || name.ends_with(".gen.go")
        || name.ends_with("_gen.go")
        || name.ends_with(".generated.ts")
        || name.ends_with(".g.dart")
        || name.ends_with(".min.js")
        || name.ends_with(".min.css")
        || name.ends_with(".lock")
        || name.ends_with("-lock.json")
        || name.ends_with("-lock.yaml")
        || name == "go.sum"
        || name.contains("_generated.")
        || name.contains(".generated.")
        || in_dir("vendor")
        || in_dir("node_modules")
        || in_dir("third_party")
        || in_dir("dist")
        || in_dir("generated");
    (test, generated)
}

/// The conventional markers generators leave in the first lines of a file.
pub fn looks_generated(text: &str) -> bool {
    text.lines().take(6).any(|l| {
        (l.contains("Code generated") && l.contains("DO NOT EDIT"))
            || l.contains("@generated")
            || l.contains("automatically generated")
            || l.contains("AUTO-GENERATED")
            || l.contains("auto-generated by")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_say_test_and_generated() {
        assert_eq!(
            classify_path("internal/server/server_test.go"),
            (true, false)
        );
        assert_eq!(classify_path("web/src/app.test.tsx"), (true, false));
        assert_eq!(classify_path("crates/x/tests/it.rs"), (true, false));
        assert_eq!(classify_path("api/v1/types.pb.go"), (false, true));
        assert_eq!(classify_path("vendor/github.com/x/y.go"), (false, true));
        assert_eq!(classify_path("src/main.rs"), (false, false));
        assert_eq!(classify_path("Cargo.lock"), (false, true));
        assert_eq!(classify_path("latest/run.go"), (false, false));
    }

    #[test]
    fn a_generator_header_marks_the_file() {
        assert!(looks_generated(
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage x\n"
        ));
        assert!(!looks_generated(
            "package x\n// generated code is elsewhere\n"
        ));
    }

    #[test]
    fn a_plain_file_has_one_shape_per_line() {
        let f = FileFacts::plain("notes.md", "# Title\n\n  text\n");
        assert_eq!(f.lines, 3);
        assert_eq!(f.shapes[2].indent(), 2);
        assert!(!f.outlined);
        assert_eq!(FileFacts::plain("empty.txt", "").lines, 1);
    }
}
