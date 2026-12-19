//! Indexes a directory and prints what was found and how long each stage took: cargo run --release -p cv_index --example index -- <dir> [--no-cache]
use cv_core::{flow::Calls, graph::Graph, layout::View, resolve};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::PathBuf::from(args.first().map(String::as_str).unwrap_or("."));
    let cache = (!args.iter().any(|a| a == "--no-cache"))
        .then(|| cv_index::cache::cache_path(&root.canonicalize().unwrap()));
    let t0 = Instant::now();
    let scan = cv_index::repo::scan(&root, cache.as_deref()).unwrap();
    let t_scan = t0.elapsed();
    let t = Instant::now();
    let index = resolve::resolve(&resolve::Input {
        root: &scan.root.to_string_lossy(),
        name: &scan.name,
        head: &scan.head,
        facts: &scan.facts,
        manifests: &scan.manifests,
    });
    let t_resolve = t.elapsed();
    let t = Instant::now();
    let graph = Graph::build(&index);
    let view = View::build(&index, &graph);
    let t_layout = t.elapsed();
    let t = Instant::now();
    let calls = Calls::build(&index, &graph);
    let entries = calls.entries(&index, &view);
    let t_flow = t.elapsed();
    let t = Instant::now();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let history = cv_index::git::history(&scan.root, now);
    let t_hist = t.elapsed();
    let s = &scan.stats;
    println!(
        "{} [{}]  {} files ({} reused, {} parsed, {} skipped), {} lines, {} symbols",
        scan.name,
        scan.head,
        s.files,
        s.reused,
        s.parsed,
        s.skipped,
        index.total_lines,
        index.syms.len()
    );
    println!(
        "refs {} (file-level {}), imports {}, names seen {}, unresolved {}, manifests {}",
        index.refs.len(),
        index.file_refs.len(),
        index.imports.len(),
        index.seen_refs,
        index.unresolved,
        scan.manifests.len()
    );
    println!(
        "calls {} (gated {}, dropped {}), hubs {}",
        calls.edges, calls.gated, calls.dropped, calls.hub_count
    );
    for (g, list) in &entries {
        println!(
            "  {:<22} {:>5}   e.g. {}",
            g.title(),
            list.len(),
            list.iter()
                .take(4)
                .map(|e| index.syms[e.sym as usize].name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    for (lang, st) in &index.langs {
        println!("  {:<12} {:?}", lang.name(), st);
    }
    println!("history: {} paths", history.len());
    println!(
        "list {:.0} ms, cache load {:.0} ms, stat+parse {:.0} ms ({} threads, {:.1} MB), cache save {:.0} ms | scan {:.0} ms, resolve {:.0} ms, graph+layout {:.0} ms, flow {:.0} ms, history {:.0} ms | total without history {:.0} ms",
        s.list_ms,
        s.cache_ms,
        s.extract_ms,
        s.threads,
        s.bytes_read as f64 / 1e6,
        s.save_ms,
        t_scan.as_secs_f64() * 1e3,
        t_resolve.as_secs_f64() * 1e3,
        t_layout.as_secs_f64() * 1e3,
        t_flow.as_secs_f64() * 1e3,
        t_hist.as_secs_f64() * 1e3,
        (t_scan + t_resolve + t_layout + t_flow).as_secs_f64() * 1e3
    );
}
