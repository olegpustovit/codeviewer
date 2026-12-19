//! Opening a directory: list its files, reuse cached facts for unchanged ones, parse the rest in parallel.
use crate::{cache, extract, git};
use cv_core::facts::{FileFacts, Manifest, ManifestKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, UNIX_EPOCH};

/// Files above this size are listed but not read: they are data, not code to browse.
pub const MAX_FILE_BYTES: u64 = 4_000_000;

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub files: usize,
    pub reused: usize,
    pub parsed: usize,
    /// Binary, unreadable or oversized files, left out of the map.
    pub skipped: usize,
    pub bytes_read: u64,
    pub threads: usize,
    pub git: bool,
    pub cache_loaded: bool,
    pub list_ms: f64,
    pub cache_ms: f64,
    pub extract_ms: f64,
    pub save_ms: f64,
}

pub struct Scan {
    pub root: PathBuf,
    pub name: String,
    pub head: String,
    pub facts: Vec<FileFacts>,
    pub manifests: Vec<Manifest>,
    pub stats: Stats,
}

const BINARY_EXT: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "bmp", "tiff", "psd", "pdf", "zip", "gz",
    "tgz", "xz", "bz2", "zst", "7z", "tar", "jar", "war", "class", "o", "a", "so", "dylib", "dll",
    "exe", "bin", "dat", "db", "sqlite", "wasm", "ttf", "otf", "woff", "woff2", "eot", "mp3",
    "mp4", "mov", "wav", "ogg", "webm", "avi", "pyc", "node", "lib", "pdb", "dmg", "iso", "blend",
    "glb", "ktx", "ktx2", "spv", "car", "nib", "keystore", "p12",
];

fn binary_by_name(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, ext)) => BINARY_EXT.iter().any(|b| ext.eq_ignore_ascii_case(b)),
        None => false,
    }
}

/// Without git: every file under the root, skipping hidden entries and the usual build and dependency folders.
fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(root.join(&rel)) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules"
                        | "target"
                        | "build"
                        | "dist"
                        | "__pycache__"
                        | "vendor"
                        | "Pods"
                        | "DerivedData"
                )
            {
                continue;
            }
            let Ok(kind) = e.file_type() else { continue };
            let path = if rel.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel.join(&name)
            };
            if kind.is_dir() {
                stack.push(path);
            } else if kind.is_file() {
                out.push(path.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort_unstable();
    out
}

fn manifest_of(path: &str, text: &str) -> Option<Manifest> {
    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (kind, value) = match name {
        "go.mod" => (
            ManifestKind::Go,
            text.lines()
                .find_map(|l| l.trim().strip_prefix("module "))?
                .trim()
                .trim_matches('"')
                .to_string(),
        ),
        "Cargo.toml" => {
            let mut in_package = false;
            let mut found = None;
            for l in text.lines() {
                let l = l.trim();
                if l.starts_with('[') {
                    in_package = l == "[package]";
                } else if in_package
                    && let Some(rest) = l.strip_prefix("name")
                    && let Some(v) = rest.trim_start().strip_prefix('=')
                {
                    found = Some(v.trim().trim_matches('"').to_string());
                    break;
                }
            }
            (ManifestKind::Cargo, found?)
        }
        "package.json" => {
            // the first top-level "name": enough without a JSON parser, and nested names come later in practice
            let at = text.find("\"name\"")?;
            let rest = text[at + 6..]
                .trim_start()
                .strip_prefix(':')?
                .trim_start()
                .strip_prefix('"')?;
            (ManifestKind::Npm, rest[..rest.find('"')?].to_string())
        }
        _ => return None,
    };
    Some(Manifest {
        dir: dir.to_string(),
        kind,
        name: value,
    })
}

enum Job {
    Reuse(usize),
    Read,
}

/// Lists and reads the repository. With a cache path, unchanged files cost one stat each.
pub fn scan(root: &Path, cache_file: Option<&Path>) -> std::io::Result<Scan> {
    let root = root.canonicalize()?;
    let mut stats = Stats::default();
    let t = Instant::now();
    let listed = git::files(&root);
    stats.git = listed.is_some();
    let paths: Vec<String> = listed
        .unwrap_or_else(|| walk(&root))
        .into_iter()
        .filter(|p| !binary_by_name(p))
        .collect();
    stats.list_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    let cached = cache_file.and_then(cache::load);
    stats.cache_loaded = cached.is_some();
    let mut cached: Vec<Option<FileFacts>> =
        cached.unwrap_or_default().into_iter().map(Some).collect();
    let by_path: HashMap<String, usize> = cached
        .iter()
        .enumerate()
        .filter_map(|(i, f)| f.as_ref().map(|f| (f.path.clone(), i)))
        .collect();
    stats.cache_ms = t.elapsed().as_secs_f64() * 1e3;

    // stat, read and parse on every core; each worker takes the next path until none are left
    let t = Instant::now();
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(paths.len().max(1));
    stats.threads = threads;
    let next = AtomicUsize::new(0);
    type Out = (
        usize,
        Option<(Job, Option<FileFacts>, u64)>,
        Option<Manifest>,
    );
    let work = |_: usize| -> Vec<Out> {
        let mut parser = tree_sitter::Parser::new();
        let mut out = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(path) = paths.get(i) else { break };
            let full = root.join(path);
            let Ok(meta) = std::fs::metadata(&full) else {
                out.push((i, None, None));
                continue;
            };
            if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
                out.push((i, None, None));
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos() as u64);
            let name = path.rsplit('/').next().unwrap_or(path);
            let is_manifest = matches!(name, "go.mod" | "Cargo.toml" | "package.json");
            if !is_manifest && let Some(&c) = by_path.get(path) {
                // the entry is only borrowed here; the main thread moves it out afterwards
                if cached[c]
                    .as_ref()
                    .is_some_and(|f| f.size == meta.len() && f.mtime == mtime)
                {
                    out.push((i, Some((Job::Reuse(c), None, 0)), None));
                    continue;
                }
            }
            let Ok(bytes) = std::fs::read(&full) else {
                out.push((i, None, None));
                continue;
            };
            if bytes.iter().take(8000).any(|b| *b == 0) {
                out.push((i, None, None));
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            let manifest = if is_manifest {
                manifest_of(path, &text)
            } else {
                None
            };
            let facts = extract::extract(&mut parser, path, &text, meta.len(), mtime);
            out.push((
                i,
                Some((Job::Read, Some(facts), bytes.len() as u64)),
                manifest,
            ));
        }
        out
    };
    let mut results: Vec<Out> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads).map(|t| s.spawn(move || work(t))).collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap_or_default())
            .collect()
    });
    results.sort_unstable_by_key(|r| r.0);
    let mut facts = Vec::with_capacity(results.len());
    let mut manifests = Vec::new();
    for (_, job, manifest) in results {
        manifests.extend(manifest);
        match job {
            None => stats.skipped += 1,
            Some((Job::Reuse(c), _, _)) => {
                stats.reused += 1;
                facts.extend(cached[c].take());
            }
            Some((Job::Read, f, bytes)) => {
                stats.parsed += 1;
                stats.bytes_read += bytes;
                facts.extend(f);
            }
        }
    }
    stats.files = facts.len();
    stats.extract_ms = t.elapsed().as_secs_f64() * 1e3;

    let t = Instant::now();
    if let Some(path) = cache_file
        && (stats.parsed > 0 || stats.reused != by_path.len() || !stats.cache_loaded)
    {
        // a cache that cannot be written only costs time on the next open
        let _ = cache::save(path, &facts);
    }
    stats.save_ms = t.elapsed().as_secs_f64() * 1e3;
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repository".to_string());
    let head = if stats.git {
        git::head(&root)
    } else {
        String::new()
    };
    Ok(Scan {
        root,
        name,
        head,
        facts,
        manifests,
        stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_name_their_module() {
        assert_eq!(
            manifest_of("go.mod", "module example.com/app\n\ngo 1.22\n")
                .unwrap()
                .name,
            "example.com/app"
        );
        let m = manifest_of(
            "crates/x/Cargo.toml",
            "[package]\nname = \"x_core\"\n[dependencies]\nname = \"no\"\n",
        )
        .unwrap();
        assert_eq!(
            (m.dir.as_str(), m.name.as_str(), m.kind),
            ("crates/x", "x_core", ManifestKind::Cargo)
        );
        assert_eq!(
            manifest_of(
                "web/package.json",
                "{\n  \"name\": \"@x/web\",\n  \"version\": \"1\"\n}"
            )
            .unwrap()
            .name,
            "@x/web"
        );
        assert!(manifest_of("Cargo.toml", "[workspace]\nmembers = []\n").is_none());
    }

    #[test]
    fn binary_files_are_recognised_by_name() {
        assert!(binary_by_name("assets/logo.PNG"));
        assert!(!binary_by_name("src/main.rs"));
        assert!(!binary_by_name("Makefile"));
    }
}
