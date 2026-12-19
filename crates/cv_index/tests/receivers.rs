//! Member calls linked through what is known about the receiver: a declared parameter or local type, a
//! constructor-like initialiser, a typed field; and uses of plain locals that are not references at all.
use cv_core::facts::FileFacts;
use cv_core::model::Index;
use cv_core::resolve::{Input, resolve};
use cv_index::extract::extract;

fn index(files: &[(&str, &str)]) -> Index {
    let mut parser = tree_sitter::Parser::new();
    let mut facts: Vec<FileFacts> = files
        .iter()
        .map(|(path, text)| extract(&mut parser, path, text, text.len() as u64, 0))
        .collect();
    facts.sort_by(|a, b| a.path.cmp(&b.path));
    resolve(&Input {
        root: "/repo",
        name: "repo",
        head: "",
        facts: &facts,
        manifests: &[],
    })
}

/// Whether 'from' links to the definition 'to' that lives in the file 'file'.
fn links(index: &Index, from: &str, to: &str, file: &str) -> bool {
    index.refs.iter().any(|r| {
        let (a, b) = (&index.syms[r.from as usize], &index.syms[r.to as usize]);
        a.name == from && b.name == to && index.files[b.file as usize].path == file
    })
}

#[test]
fn rust_receivers() {
    let index = index(&[
        (
            "store/src/store.rs",
            "pub struct Store {\n    cache: Cache,\n}\n\nimpl Store {\n    pub fn get(&self) -> u32 {\n        self.cache.lookup()\n    }\n    pub fn len(&self) -> usize {\n        self.count()\n    }\n}\n",
        ),
        (
            "store/src/more.rs",
            "impl Store {\n    pub fn count(&self) -> usize {\n        0\n    }\n}\n",
        ),
        (
            "cache/src/cache.rs",
            "pub struct Cache;\n\nimpl Cache {\n    pub fn new() -> Cache {\n        Cache\n    }\n    pub fn lookup(&self) -> u32 {\n        1\n    }\n    pub fn len(&self) -> usize {\n        1\n    }\n}\n\npub fn total() -> usize {\n    0\n}\n",
        ),
        (
            "app/src/run.rs",
            "fn run(store: &Store, names: Vec<String>) -> usize {\n    let cache = Cache::new();\n    cache.lookup();\n    let total = names.len();\n    store.len() + total\n}\n",
        ),
    ]);
    // a parameter's declared type picks the method, across directories and with a same-named method elsewhere
    assert!(links(&index, "run", "len", "store/src/store.rs"));
    assert!(!links(&index, "run", "len", "cache/src/cache.rs"));
    // a constructor call types the local
    assert!(links(&index, "run", "lookup", "cache/src/cache.rs"));
    // a typed field read through self
    assert!(links(&index, "get", "lookup", "cache/src/cache.rs"));
    // self.method() defined in another impl block of the same type, in another file
    assert!(links(&index, "len", "count", "store/src/more.rs"));
    // a local called 'total' is not the function 'total'
    assert!(!links(&index, "run", "total", "cache/src/cache.rs"));
    // names.len() is a method of a type from outside
    assert_eq!(index.external, 1);
    assert!(index.typed >= 3, "{}", index.typed);
}

#[test]
fn go_receivers() {
    let index = index(&[
        (
            "server/server.go",
            "package server\n\ntype Server struct {\n\tstore *Store\n}\n\nfunc (s *Server) Handle() {\n\ts.store.Get()\n}\n",
        ),
        (
            "server/store.go",
            "package server\n\ntype Store struct{}\n\nfunc NewStore() *Store {\n\treturn &Store{}\n}\n\nfunc (s *Store) Get() int {\n\treturn 1\n}\n",
        ),
        (
            "other/other.go",
            "package other\n\ntype Thing struct{}\n\nfunc (t *Thing) Get() int {\n\treturn 2\n}\n\nfunc name() string {\n\treturn \"\"\n}\n",
        ),
        (
            "cmd/main.go",
            "package main\n\nfunc main() {\n\tst := NewStore()\n\tst.Get()\n\tthing := &Thing{}\n\tthing.Get()\n\tname := \"x\"\n\tprintln(name)\n}\n",
        ),
    ]);
    assert!(links(
        &index,
        "Server.Handle",
        "Store.Get",
        "server/store.go"
    ));
    assert!(!links(
        &index,
        "Server.Handle",
        "Thing.Get",
        "other/other.go"
    ));
    assert!(links(&index, "main", "Store.Get", "server/store.go"));
    assert!(links(&index, "main", "Thing.Get", "other/other.go"));
    assert!(!links(&index, "main", "name", "other/other.go"));
}

#[test]
fn typescript_receivers() {
    let index = index(&[
        (
            "src/api.ts",
            "export class Api {\n  fetch(): number {\n    return 1;\n  }\n}\n\nexport class Other {\n  fetch(): number {\n    return 2;\n  }\n}\n\nexport function items(): number {\n  return 0;\n}\n",
        ),
        (
            "app/run.ts",
            "function run(api: Api, items: string[]) {\n  api.fetch();\n  const other = new Other();\n  other.fetch();\n  return items;\n}\n",
        ),
    ]);
    let name = |n: &str| index.syms.iter().any(|s| s.name == n);
    assert!(
        name("Api.fetch") || name("fetch"),
        "{:?}",
        index.syms.iter().map(|s| &s.name).collect::<Vec<_>>()
    );
    let fetch = |file_line: u32| {
        index.refs.iter().any(|r| {
            let (a, b) = (&index.syms[r.from as usize], &index.syms[r.to as usize]);
            a.name == "run" && b.short() == "fetch" && b.a == file_line
        })
    };
    assert!(fetch(2), "api.fetch() goes to Api");
    assert!(fetch(8), "other.fetch() goes to Other");
    assert!(!links(&index, "run", "items", "src/api.ts"));
}
