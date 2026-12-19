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
    if let Ok(want) = std::env::var("CV_REFS") {
        // every definition with this name, what links to it, and the raw uses of the name per file
        for (i, o) in index.syms.iter().enumerate() {
            if o.short() != want {
                continue;
            }
            let f = &index.files[o.file as usize];
            println!(
                "def {} {}:{} callers {}",
                o.name,
                f.path,
                o.a,
                calls.callers(i as u32).len()
            );
            for r in index.refs.iter().filter(|r| r.to == i as u32) {
                let c = &index.syms[r.from as usize];
                println!(
                    "   <- {} {}:{}",
                    c.name, index.files[c.file as usize].path, c.a
                );
            }
        }
        for f in &scan.facts {
            for r in &f.refs {
                if f.name_of(r.name) == want {
                    let from = if r.sym == u32::MAX {
                        "<file>"
                    } else {
                        &f.syms[r.sym as usize].name
                    };
                    println!(
                        "use {} in {} qual '{}' call {} how {} owner '{}' x{}",
                        f.path,
                        from,
                        f.name_of(r.qual),
                        r.call,
                        r.how,
                        f.name_of(r.owner),
                        r.count
                    );
                }
            }
        }
    }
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
        "refs {} (file-level {}), imports {}, names seen {}, unresolved {}, by receiver type {}, outside types {}, manifests {}",
        index.refs.len(),
        index.file_refs.len(),
        index.imports.len(),
        index.seen_refs,
        index.unresolved,
        index.typed,
        index.external,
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
    // CV_ENTRIES=n lists the first n of every group with where each lives, to judge the groups by eye
    if let Some(n) = std::env::var("CV_ENTRIES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
    {
        for (g, list) in &entries {
            println!("{}:", g.title());
            let step = (list.len() / n.max(1)).max(1);
            for e in list.iter().step_by(step).take(n) {
                let sym = &index.syms[e.sym as usize];
                println!(
                    "    {:<44} {:>5}  {}:{}{}",
                    sym.name,
                    e.reach,
                    index.files[sym.file as usize].path,
                    sym.a,
                    if sym.public { "" } else { "  (private)" }
                );
            }
        }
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
