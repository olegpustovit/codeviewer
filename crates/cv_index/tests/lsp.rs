//! The language-server client against a real server. clangd answers within a fraction of a second with no project
//! setup, so it stands for the protocol; the test passes without checking anything when clangd is not installed.
use cv_core::model::Lang;
use cv_index::lsp::{Servers, State};

#[test]
fn clangd_starts_and_answers_a_definition() {
    let dir = std::env::temp_dir().join(format!("codeviewer-lsp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let file = dir.join("a.c");
    std::fs::write(
        &file,
        "int add(int a, int b) { return a + b; }\nint main(void) { return add(1, 2); }\n",
    )
    .unwrap();

    let mut servers = Servers::detect(&dir);
    let clangd = servers
        .status()
        .into_iter()
        .find(|s| s.name == "clangd")
        .expect("clangd is a known server");
    if clangd.path.is_none() {
        assert!(matches!(clangd.state, State::NotFound));
        eprintln!("clangd is not on PATH: nothing checked");
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }
    assert!(
        matches!(clangd.state, State::Found),
        "found but not yet started"
    );

    // the call to add on the second line (zero-based line 1, character 24)
    let found = servers.definition(&file, Lang::C, 1, 24);
    let after = servers
        .status()
        .into_iter()
        .find(|s| s.name == "clangd")
        .unwrap();
    assert!(
        matches!(after.state, State::Answered(_)),
        "the server answered the handshake"
    );
    assert_eq!(
        found.map(|(path, line)| (path.canonicalize().unwrap(), line)),
        Some((file.clone(), 0))
    );
    assert_eq!((after.asked, after.answered), (1, 1));
    assert!(after.serves(Lang::C) && !after.serves(Lang::Rust));

    // every use of add, asked at its definition (zero-based line 0, character 4): the call on the second line
    let uses = servers.references(&file, Lang::C, 0, 4);
    assert_eq!(
        uses.map(|u| u
            .into_iter()
            .map(|(path, line)| (path.canonicalize().unwrap(), line))
            .collect::<Vec<_>>()),
        Some(vec![(file.clone(), 1)])
    );
    assert_eq!(servers.name_of(Lang::C), "clangd");
    let _ = std::fs::remove_dir_all(&dir);
}
