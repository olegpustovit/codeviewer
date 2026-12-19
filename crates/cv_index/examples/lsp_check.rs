//! Runs every language server found on this machine against a five-line project of its language and reports what
//! each answered: where a call's definition is, and where the definition is used. This is the check behind the
//! README's list of servers that were actually run. `cargo run --release -p cv_index --example lsp_check`
use cv_core::model::Lang;
use cv_index::lsp::Servers;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Case {
    server: &'static str,
    lang: Lang,
    /// Files of the project; the first is the one asked about.
    files: &'static [(&'static str, &'static str)],
    /// Zero-based line and character of the call, and of the definition's name.
    call: (u32, u32),
    def: (u32, u32),
}

const CASES: [Case; 6] = [
    Case {
        server: "clangd",
        lang: Lang::C,
        files: &[(
            "a.c",
            "int add(int a, int b) { return a + b; }\nint main(void) { return add(1, 2); }\n",
        )],
        call: (1, 24),
        def: (0, 4),
    },
    Case {
        server: "gopls",
        lang: Lang::Go,
        files: &[
            (
                "a.go",
                "package main\n\nfunc add(a, b int) int { return a + b }\n\nfunc main() { _ = add(1, 2) }\n",
            ),
            ("go.mod", "module example.com/check\n\ngo 1.21\n"),
        ],
        call: (4, 18),
        def: (2, 5),
    },
    Case {
        server: "rust-analyzer",
        lang: Lang::Rust,
        files: &[
            (
                "src/main.rs",
                "fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\nfn main() {\n    let _ = add(1, 2);\n}\n",
            ),
            (
                "Cargo.toml",
                "[package]\nname = \"check\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
            ),
            // the toolchain this repository pins: rustup's rust-analyzer stand-in runs the active toolchain's
            (
                "rust-toolchain.toml",
                include_str!("../../../rust-toolchain.toml"),
            ),
        ],
        call: (5, 12),
        def: (0, 3),
    },
    Case {
        server: "pyright-langserver",
        lang: Lang::Python,
        files: &[(
            "a.py",
            "def add(a, b):\n    return a + b\n\n\nprint(add(1, 2))\n",
        )],
        call: (4, 6),
        def: (0, 4),
    },
    Case {
        server: "typescript-language-server",
        lang: Lang::TypeScript,
        files: &[
            (
                "a.ts",
                "function add(a: number, b: number): number {\n  return a + b;\n}\n\nconsole.log(add(1, 2));\n",
            ),
            (
                "tsconfig.json",
                "{ \"compilerOptions\": { \"strict\": true } }\n",
            ),
        ],
        call: (4, 12),
        def: (0, 9),
    },
    Case {
        server: "sourcekit-lsp",
        lang: Lang::Swift,
        files: &[
            (
                "Sources/check/main.swift",
                "func add(_ a: Int, _ b: Int) -> Int {\n    return a + b\n}\n\nprint(add(1, 2))\n",
            ),
            (
                "Package.swift",
                "// swift-tools-version:5.5\nimport PackageDescription\nlet package = Package(name: \"check\", targets: [.executableTarget(name: \"check\")])\n",
            ),
        ],
        call: (4, 6),
        def: (0, 5),
    },
];

fn same(a: &Path, b: &Path) -> bool {
    a.canonicalize().ok() == b.canonicalize().ok()
}

fn main() {
    let base = std::env::temp_dir().join(format!("codeviewer-lsp-check-{}", std::process::id()));
    let mut failed = 0;
    for case in &CASES {
        let dir = base.join(case.server);
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in case.files {
            let full = dir.join(path);
            std::fs::create_dir_all(full.parent().unwrap_or(&dir)).expect("temp dir");
            std::fs::write(full, text).expect("temp file");
        }
        let dir = dir.canonicalize().expect("temp dir");
        let file: PathBuf = dir.join(case.files[0].0);
        let mut servers = Servers::detect(&dir);
        let known = servers.status().into_iter().find(|s| s.name == case.server);
        let Some(path) = known.and_then(|s| s.path) else {
            println!("{:28} not installed: not checked", case.server);
            continue;
        };
        let started = Instant::now();
        // a server reads its project after the handshake: ask until it knows, for at most a minute
        let (mut definition, mut uses) = (None, None);
        while started.elapsed() < Duration::from_secs(60) {
            if definition.is_none() {
                definition = servers.definition(&file, case.lang, case.call.0, case.call.1);
            }
            if definition.is_some() {
                uses = servers
                    .references(&file, case.lang, case.def.0, case.def.1)
                    .filter(|u| !u.is_empty());
                if uses.is_some() {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let state = servers
            .status()
            .into_iter()
            .find(|s| s.name == case.server)
            .map(|s| s.state);
        let def_ok = definition
            .as_ref()
            .is_some_and(|(p, line)| same(p, &file) && *line == case.def.0);
        let uses_ok = uses.as_ref().is_some_and(|u| {
            u.iter()
                .any(|(p, line)| same(p, &file) && *line == case.call.0)
        });
        if !(def_ok && uses_ok) {
            failed += 1;
        }
        println!(
            "{:28} {} definition {} uses {} in {:.1} s ({}; {:?})",
            case.server,
            if def_ok && uses_ok { "ok:" } else { "FAILED:" },
            if def_ok {
                "right".to_string()
            } else {
                format!("{definition:?}")
            },
            if uses_ok {
                "right".to_string()
            } else {
                format!("{uses:?}")
            },
            started.elapsed().as_secs_f64(),
            path.display(),
            state,
        );
        drop(servers);
        let _ = std::fs::remove_dir_all(&dir);
    }
    let _ = std::fs::remove_dir_all(&base);
    if failed > 0 {
        std::process::exit(1);
    }
}
