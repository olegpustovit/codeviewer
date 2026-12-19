use cv_core::facts::FileFacts;
use cv_core::model::SymKind;
use cv_index::extract::extract;

fn facts(path: &str, text: &str) -> FileFacts {
    let mut parser = tree_sitter::Parser::new();
    extract(&mut parser, path, text, text.len() as u64, 0)
}

fn sym<'a>(f: &'a FileFacts, name: &str) -> &'a cv_core::facts::RawSym {
    f.syms.iter().find(|s| s.name == name).unwrap_or_else(|| {
        panic!(
            "no symbol {name} in {:?}",
            f.syms.iter().map(|s| &s.name).collect::<Vec<_>>()
        )
    })
}

fn calls(f: &FileFacts, from: &str, qual: &str, name: &str) -> bool {
    let from = f.syms.iter().position(|s| s.name == from).unwrap() as u32;
    f.refs
        .iter()
        .any(|r| r.sym == from && r.call && f.name_of(r.name) == name && f.name_of(r.qual) == qual)
}

fn imports(f: &FileFacts, path: &str) -> bool {
    f.imports.iter().any(|i| i.path == path)
}

#[test]
fn rust() {
    let f = facts(
        "src/a.rs",
        "use crate::graph::{Graph, build as mk};\nuse std::fmt;\n\n/// Holds things.\npub struct Store {\n    n: u32,\n}\n\nimpl Store {\n    /// Makes one.\n    pub fn new() -> Self {\n        let g = Graph::build(1);\n        if g.ok() { helper(2) } else { mk() };\n        Store { n: 0 }\n    }\n}\n\nfn helper(x: u32) -> u32 { x }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn works() { super::helper(1); }\n}\n",
    );
    assert!(f.outlined);
    assert_eq!(sym(&f, "Store").kind, SymKind::Struct);
    assert_eq!(sym(&f, "Store").doc, "Holds things.");
    assert!(sym(&f, "Store").public);
    assert_eq!((sym(&f, "Store").a, sym(&f, "Store").b), (5, 7));
    assert_eq!(sym(&f, "impl Store").kind, SymKind::Impl);
    let new = sym(&f, "new");
    assert_eq!(new.kind, SymKind::Method);
    assert_eq!(new.sig, "pub fn new() -> Self");
    assert_eq!(new.doc, "Makes one.");
    assert_eq!(new.cx, 2);
    assert_eq!(sym(&f, "helper").kind, SymKind::Fn);
    assert!(!sym(&f, "helper").public);
    assert!(sym(&f, "works").test);
    assert!(
        calls(&f, "new", "Graph", "build"),
        "{:?}",
        f.refs
            .iter()
            .map(|r| (r.sym, f.name_of(r.name), f.name_of(r.qual), r.call))
            .collect::<Vec<_>>()
    );
    assert!(calls(&f, "new", "", "helper"));
    assert!(calls(&f, "new", "", "mk"));
    assert!(calls(&f, "works", "super", "helper"));
    assert!(imports(&f, "crate::graph::Graph"));
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "crate::graph::build" && i.names == "mk")
    );
    assert!(f.shapes[3].indent & 128 != 0, "doc comment line is flagged");
}

#[test]
fn go() {
    let f = facts(
        "internal/store/store.go",
        "package store\n\nimport (\n\t\"fmt\"\n\tcfg \"example.com/app/internal/config\"\n)\n\n// Store keeps rows.\ntype Store struct{ n int }\n\ntype Reader interface{ Read() }\n\n// Open opens it.\nfunc Open(path string) (*Store, error) {\n\tc := cfg.Load(path)\n\tfor i := 0; i < 3; i++ {\n\t\tfmt.Println(c)\n\t}\n\treturn &Store{}, nil\n}\n\nfunc (s *Store) Close() error { return s.flush() }\n\nfunc (s *Store) flush() error { return nil }\n\nconst Max = 3\n",
    );
    assert_eq!(f.package, "store");
    assert_eq!(sym(&f, "Store").kind, SymKind::Struct);
    assert_eq!(sym(&f, "Store").doc, "Store keeps rows.");
    assert_eq!(sym(&f, "Reader").kind, SymKind::Interface);
    assert_eq!(
        sym(&f, "Open").sig,
        "func Open(path string) (*Store, error)"
    );
    assert_eq!(sym(&f, "Open").cx, 2);
    assert_eq!(sym(&f, "Store.Close").kind, SymKind::Method);
    assert!(!sym(&f, "Store.flush").public);
    assert_eq!(sym(&f, "Max").kind, SymKind::Const);
    assert!(calls(&f, "Open", "cfg", "Load"));
    assert!(calls(&f, "Open", "fmt", "Println"));
    assert!(calls(&f, "Open", "", "Store"));
    assert!(calls(&f, "Store.Close", "Store", "flush"));
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "example.com/app/internal/config" && i.names == "cfg")
    );
}

#[test]
fn c_and_cpp() {
    let f = facts(
        "src/ui.c",
        "#include \"ui.h\"\n#include <stdio.h>\n\n#define MAX_ITEMS 64\n\ntypedef struct {\n  int n;\n} Ui;\n\nstruct Node { int id; };\n\n/* Draws it. */\nstatic int draw(Ui *ui) {\n  while (ui->n) { layout(ui); }\n  return printf(\"x\");\n}\n\nint ui_frame(Ui *ui) { return draw(ui); }\n",
    );
    assert!(imports(&f, "ui.h") && imports(&f, "stdio.h"));
    assert_eq!(sym(&f, "MAX_ITEMS").kind, SymKind::Macro);
    assert_eq!(sym(&f, "Ui").kind, SymKind::Struct);
    assert_eq!(sym(&f, "Node").kind, SymKind::Struct);
    assert_eq!(sym(&f, "draw").kind, SymKind::Fn);
    assert_eq!(sym(&f, "draw").doc, "Draws it.");
    assert!(!sym(&f, "draw").public);
    assert!(calls(&f, "draw", "", "layout"));
    assert!(calls(&f, "ui_frame", "", "draw"));
    let f = facts(
        "src/a.cpp",
        "#include \"a.hpp\"\nnamespace app {\nclass Widget {\n public:\n  void paint() { helper(); }\n};\nvoid Widget::resize(int w) { if (w) paint(); }\nusing Id = int;\n}\n",
    );
    assert_eq!(sym(&f, "app").kind, SymKind::Mod);
    assert_eq!(sym(&f, "Widget").kind, SymKind::Class);
    assert_eq!(sym(&f, "paint").kind, SymKind::Method);
    assert_eq!(sym(&f, "Widget::resize").kind, SymKind::Method);
    assert_eq!(sym(&f, "Id").kind, SymKind::Type);
    assert!(calls(&f, "paint", "", "helper"));
}

#[test]
fn python() {
    let f = facts(
        "pkg/mod.py",
        "import os.path as osp\nfrom .util import load, save as store\n\nclass Repo:\n    \"\"\"A repository.\"\"\"\n\n    def open(self, p):\n        \"\"\"Opens it.\"\"\"\n        if p:\n            return self._read(osp.join(p))\n        return load(p)\n\n    def _read(self, p):\n        return store(p)\n\ndef main():\n    Repo().open('x')\n",
    );
    assert_eq!(sym(&f, "Repo").kind, SymKind::Class);
    assert_eq!(sym(&f, "Repo").doc, "A repository.");
    assert_eq!(sym(&f, "open").kind, SymKind::Method);
    assert_eq!(sym(&f, "open").doc, "Opens it.");
    assert_eq!(sym(&f, "open").sig, "def open(self, p)");
    assert!(!sym(&f, "_read").public);
    assert_eq!(sym(&f, "main").kind, SymKind::Fn);
    assert!(calls(&f, "open", "self", "_read"));
    assert!(calls(&f, "open", "osp", "join"));
    assert!(calls(&f, "open", "", "load"));
    assert!(calls(&f, "main", "", "Repo"));
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == ".util" && i.names == "load store"),
        "{:?}",
        f.imports
    );
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "os.path" && i.names.contains("osp"))
    );
}

#[test]
fn typescript_and_javascript() {
    let f = facts(
        "src/app.ts",
        "import { render, h as el } from './dom';\nimport * as api from '../api';\n\nexport interface Props { id: string }\n\nexport type Id = string;\n\n/** Draws the app. */\nexport function draw(p: Props): void {\n  if (p.id) render(el('div'));\n  api.fetchAll();\n}\n\nexport const boot = async () => {\n  draw({ id: '1' });\n};\n\nexport class View {\n  private n = 0;\n  paint(): void { this.layout(); new Painter(); }\n  layout() {}\n}\n\nconst LIMIT = 3;\n",
    );
    assert_eq!(sym(&f, "Props").kind, SymKind::Interface);
    assert_eq!(sym(&f, "Id").kind, SymKind::Type);
    assert_eq!(sym(&f, "draw").kind, SymKind::Fn);
    assert_eq!(sym(&f, "draw").doc, "Draws the app.");
    assert!(sym(&f, "draw").public);
    assert_eq!(sym(&f, "boot").kind, SymKind::Fn);
    assert_eq!(sym(&f, "View").kind, SymKind::Class);
    assert_eq!(sym(&f, "paint").kind, SymKind::Method);
    assert_eq!(sym(&f, "LIMIT").kind, SymKind::Const);
    assert!(calls(&f, "draw", "", "render"));
    assert!(calls(&f, "draw", "", "el"));
    assert!(calls(&f, "draw", "api", "fetchAll"));
    assert!(calls(&f, "boot", "", "draw"));
    assert!(calls(&f, "paint", "this", "layout"));
    assert!(calls(&f, "paint", "", "Painter"));
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "./dom" && i.names == "render el"),
        "{:?}",
        f.imports
    );
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "../api" && i.names == "api")
    );
    let f = facts(
        "lib/x.jsx",
        "const fs = require('fs');\nfunction App() { return <Panel title=\"a\" />; }\nmodule.exports = { App };\n",
    );
    assert_eq!(sym(&f, "App").kind, SymKind::Fn);
    assert!(imports(&f, "fs"));
    assert!(calls(&f, "App", "", "Panel"));
}

#[test]
fn java() {
    let f = facts(
        "src/main/java/com/x/App.java",
        "package com.x;\n\nimport com.x.util.Loader;\nimport java.util.*;\n\n/** The app. */\npublic class App {\n    private int n;\n\n    public App() { this.n = 0; }\n\n    public static void main(String[] args) {\n        Loader l = new Loader();\n        for (String a : args) { l.load(a); }\n        helper();\n    }\n\n    private static void helper() {}\n}\n",
    );
    assert_eq!(f.package, "com.x");
    assert_eq!(sym(&f, "App").kind, SymKind::Class);
    assert_eq!(sym(&f, "App").doc, "The app.");
    assert_eq!(sym(&f, "main").kind, SymKind::Method);
    assert!(sym(&f, "main").public && !sym(&f, "helper").public);
    assert!(calls(&f, "main", "Loader", "load"));
    assert!(calls(&f, "main", "", "helper"));
    assert!(calls(&f, "main", "", "Loader"));
    assert!(
        f.imports
            .iter()
            .any(|i| i.path == "com.x.util.Loader" && i.names == "Loader")
    );
    assert!(imports(&f, "java.util.*"));
}

#[test]
fn swift() {
    let f = facts(
        "Sources/App/View.swift",
        "import Foundation\n\n/// A view.\nstruct View {\n    var n: Int\n    init(n: Int) { self.n = n }\n    func draw() {\n        if n > 0 { layout() }\n        Painter.paint(n)\n    }\n    private func layout() {}\n}\n\nprotocol Drawable { func draw() }\n\nextension View: Drawable {}\n\nfunc main() { View(n: 1).draw() }\n",
    );
    assert_eq!(sym(&f, "View").kind, SymKind::Struct);
    assert_eq!(sym(&f, "View").doc, "A view.");
    assert_eq!(sym(&f, "draw").kind, SymKind::Method);
    assert_eq!(sym(&f, "Drawable").kind, SymKind::Trait);
    assert_eq!(sym(&f, "extension View").kind, SymKind::Impl);
    assert_eq!(sym(&f, "main").kind, SymKind::Fn);
    assert!(calls(&f, "draw", "", "layout"));
    assert!(calls(&f, "draw", "Painter", "paint"));
    assert!(calls(&f, "main", "", "View"));
}

#[test]
fn unknown_languages_stay_plain_files() {
    let f = facts("notes/readme.md", "# Title\n\ntext\n");
    assert!(!f.outlined);
    assert_eq!(f.lines, 3);
    assert!(f.syms.is_empty());
}
