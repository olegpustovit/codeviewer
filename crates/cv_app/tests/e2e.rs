//! End to end: build a small repository, open it with the real binary in a hidden window, and assert on the
//! pixels it draws. Catches what unit tests cannot: that the window, the worker, the canvases and the fonts
//! work together.
use std::path::{Path, PathBuf};
use std::process::Command;

struct Image {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

/// Reads the PNGs the app writes: 8-bit RGBA, stored (uncompressed) deflate blocks, filter 0 on every row.
fn read_png(path: &Path) -> Image {
    let bytes = std::fs::read(path).expect("screenshot exists");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let (mut at, mut w, mut h, mut data) = (8usize, 0usize, 0usize, Vec::new());
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let kind = &bytes[at + 4..at + 8];
        let body = &bytes[at + 8..at + 8 + len];
        match kind {
            b"IHDR" => {
                w = u32::from_be_bytes(body[0..4].try_into().unwrap()) as usize;
                h = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
            }
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += 12 + len;
    }
    let mut raw = Vec::with_capacity(h * (w * 4 + 1));
    let mut i = 2;
    loop {
        let last = data[i] & 1 == 1;
        let len = u16::from_le_bytes([data[i + 1], data[i + 2]]) as usize;
        raw.extend_from_slice(&data[i + 5..i + 5 + len]);
        i += 5 + len;
        if last {
            break;
        }
    }
    let mut px = Vec::with_capacity(w * h * 4);
    for row in raw.chunks_exact(w * 4 + 1) {
        assert_eq!(row[0], 0, "filter");
        px.extend_from_slice(&row[1..]);
    }
    Image { w, h, px }
}

type Rgb = (u8, u8, u8);
type Area = (f32, f32, f32, f32);

impl Image {
    /// Pixels within 'tolerance' of a colour inside a rectangle given in window points (the image may be 2x).
    fn count(&self, rect: Area, rgb: Rgb, tolerance: i32) -> usize {
        let s = self.w as f32 / 1000.0;
        let (x0, y0) = ((rect.0 * s) as usize, (rect.1 * s) as usize);
        let (x1, y1) = (
            (((rect.0 + rect.2) * s) as usize).min(self.w),
            (((rect.1 + rect.3) * s) as usize).min(self.h),
        );
        let near = |a: u8, b: u8| (a as i32 - b as i32).abs() <= tolerance;
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = &self.px[(y * self.w + x) * 4..];
                if near(p[0], rgb.0) && near(p[1], rgb.1) && near(p[2], rgb.2) {
                    n += 1;
                }
            }
        }
        n
    }
    fn at(&self, x: f32, y: f32) -> Rgb {
        let s = self.w as f32 / 1000.0;
        let p = &self.px[((y * s) as usize * self.w + (x * s) as usize) * 4..];
        (p[0], p[1], p[2])
    }
}

fn git(dir: &Path, args: &[&str]) {
    let run = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git runs");
    assert!(run.status.success(), "git {args:?}");
}

fn fixture(case: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("codeviewer-e2e-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("demo");
    let filler = "\n// filler\nfunc pad() int { return 1 }\n".repeat(30);
    for (path, text) in [
        ("go.mod", "module example.com/demo\n\ngo 1.22\n".to_string()),
        ("cmd/demo/main.go", "package main\n\nimport \"example.com/demo/internal/store\"\n\nfunc main() {\n\ts := store.Open(\"x\")\n\ts.Close()\n}\n".to_string()),
        (
            "internal/store/store.go",
            format!("package store\n\n// Store keeps rows.\ntype Store struct{{ n int }}\n\n// Open opens the store.\nfunc Open(path string) *Store {{\n\treturn &Store{{n: len(path)}}\n}}\n\nfunc (s *Store) Close() {{ s.n = 0 }}\n{filler}"),
        ),
        ("web/view.ts", "export function render(id: string): string {\n  return '<p>' + id + '</p>';\n}\n".to_string()),
        ("README.md", "# demo\n\nA fixture.\n".to_string()),
    ] {
        let full = repo.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    // an uncommitted change, for the review
    let store = repo.join("internal/store/store.go");
    let text = std::fs::read_to_string(&store).unwrap().replace(
        "return &Store{n: len(path)}",
        "s := &Store{n: len(path)}\n\treturn s",
    );
    std::fs::write(store, text).unwrap();
    dir
}

fn shot(dir: &Path, name: &str, theme: &str, script: &str) -> (Image, String) {
    shot_with(dir, name, theme, script, &[])
}

fn shot_with(dir: &Path, name: &str, theme: &str, script: &str, more: &[&str]) -> (Image, String) {
    let out = dir.join(name);
    let run = Command::new(env!("CARGO_BIN_EXE_codeviewer"))
        .arg(dir.join("demo"))
        .args(more)
        .args([theme, "--size", "1000x700", "--shot"])
        .arg(&out)
        .args(["--script", script])
        .env("CODEVIEWER_DATA", dir.join("data"))
        .output()
        .expect("codeviewer runs");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    (
        read_png(&out),
        String::from_utf8_lossy(&run.stdout).into_owned(),
    )
}

const LIGHT_BG: Rgb = (248, 247, 244);
const DARK_BG: Rgb = (12, 13, 17);
const ACCENT: Rgb = (229, 72, 46);
const KEYWORD: Rgb = (150, 43, 92);
const DARK_ADDED: Rgb = (67, 196, 125);
/// The panels of a 1000x700 window, below the 60 point top bar and above the 34 point status bar.
const BODY: Area = (0.0, 60.0, 1000.0, 606.0);
const TREE: Area = (0.0, 60.0, 250.0, 606.0);
const RIGHT: Area = (440.0, 60.0, 560.0, 606.0);

/// Named window_* so pxui's test runner serialises them: each opens a (hidden) window.
#[test]
fn window_selection_is_drawn_in_every_panel() {
    let dir = fixture("select");
    let (img, stdout) = shot(&dir, "select.png", "--light", "select:Open");
    assert_eq!(img.at(500.0, 2.0), LIGHT_BG);
    assert!(img.count(BODY, ACCENT, 6) > 40, "the selection is marked");
    assert!(
        img.count(RIGHT, KEYWORD, 40) > 30,
        "keywords are coloured in the source panel"
    );
    assert!(img.count(TREE, (17, 18, 22), 40) > 200, "the tree has text");
    if cfg!(feature = "counting") {
        assert!(
            stdout.contains(", 0 allocations"),
            "a settled frame allocates nothing: {stdout}"
        );
    } else {
        assert!(stdout.contains("allocations not counted"), "{stdout}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn window_map_alone_shows_tiles_and_no_selection() {
    let dir = fixture("map");
    let (img, _) = shot(&dir, "map.png", "--light", "panels:map");
    assert_eq!(img.count(BODY, ACCENT, 6), 0, "no selection, no accent");
    let (all, paper) = (img.w * img.h * 606 / 700, img.count(BODY, LIGHT_BG, 3));
    assert!(
        paper > all / 20 && paper < all * 19 / 20,
        "tiles cover part of the map: {paper} of {all}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn window_review_of_the_working_tree_in_dark() {
    let dir = fixture("review");
    let (img, _) = shot(&dir, "review.png", "--dark", "review:working; stop:0");
    assert_eq!(img.at(500.0, 2.0), DARK_BG);
    assert!(
        img.count(BODY, DARK_ADDED, 12) > 20,
        "what was added is marked in green"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn window_note_written_by_one_run_is_drawn_by_the_next() {
    let dir = fixture("note");
    let before = shot(&dir, "note0.png", "--light", "select:Open").0;
    let _ = shot(
        &dir,
        "note1.png",
        "--light",
        "select:Open; note:check the empty path; savenote",
    );
    let saved = std::fs::read_dir(dir.join("data/notes"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert!(
        std::fs::read_to_string(saved)
            .unwrap()
            .contains("check the empty path")
    );
    let after = shot(&dir, "note2.png", "--light", "select:Open").0;
    assert!(
        before.px != after.px,
        "the saved note is drawn on the next run"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn number_after(stdout: &str, word: &str) -> usize {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(word))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or_else(|| panic!("no '{word}' line in: {stdout}"))
}

#[test]
fn window_file_changed_on_disk_is_read_again_and_the_selection_stays() {
    let dir = fixture("watch");
    // the fixture holds 35 symbols; each test opens as few windows as it can: the runner allows 5 s
    let before = 35;
    let (_, stdout) = shot_with(
        &dir,
        "w1.png",
        "--light",
        "select:Open; append:web/view.ts:export function fresh(): number { return 1; }",
        &["--watch"],
    );
    assert_eq!(
        number_after(&stdout, "symbols "),
        before + 1,
        "the function added while the window was open is in the index: {stdout}"
    );
    assert!(
        stdout.contains("selected s\tinternal/store/store.go\tOpen\t"),
        "the selection survives the re-read: {stdout}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn window_view_left_by_one_run_is_restored_by_the_next() {
    let dir = fixture("state");
    let _ = shot_with(
        &dir,
        "s0.png",
        "--light",
        "panels:map,source; select:Close",
        &["--keep"],
    );
    let (img, stdout) = shot_with(&dir, "s1.png", "--light", "", &["--keep"]);
    assert!(
        stdout.contains("selected s\tinternal/store/store.go\tStore.Close\t"),
        "the selection is restored: {stdout}"
    );
    assert!(img.count(BODY, ACCENT, 6) > 40, "and it is marked");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn window_review_tells_staged_from_unstaged() {
    let dir = fixture("staged");
    // the fixture's change is not staged: a staged review is empty until it is
    let staged = shot(&dir, "g0.png", "--dark", "review:staged; stop:0").0;
    assert_eq!(
        staged.count(RIGHT, DARK_ADDED, 12),
        0,
        "nothing is staged, nothing is green"
    );
    git(&dir.join("demo"), &["add", "-A"]);
    let staged = shot(&dir, "g2.png", "--dark", "review:staged; stop:0").0;
    assert!(
        staged.count(RIGHT, DARK_ADDED, 12) > 20,
        "once staged, the staged review shows it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn zoom_of(stdout: &str) -> f64 {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix("zoom "))
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or_else(|| panic!("no zoom line in: {stdout}"))
}

#[test]
fn window_smart_zoom_frames_what_is_under_the_point_and_goes_back() {
    let dir = fixture("smart");
    let once = "panels:map; smartzoom:@web/view.ts";
    let near = zoom_of(&shot(&dir, "z1.png", "--light", once).1);
    let twice = format!("{once}; smartzoom:@web/view.ts");
    let (_, stdout) = shot(&dir, "z2.png", "--light", &twice);
    let back = zoom_of(&stdout);
    assert!(
        near > back * 1.15,
        "framing a small file zooms in: {back} to {near}"
    );
    let whole = zoom_of(&shot(&dir, "z0.png", "--light", "panels:map").1);
    assert!(
        (back - whole).abs() < whole * 0.01,
        "again returns: {whole} then {back}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
