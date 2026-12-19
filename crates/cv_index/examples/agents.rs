//! Prints the agent sessions a local agentpack gateway reports for a directory: names are left out unless asked.
use cv_index::agents::{Client, Link};

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let root = std::path::Path::new(&root)
        .canonicalize()
        .expect("directory");
    let Some(mut client) = Client::discover() else {
        println!("no gateway record on this machine");
        return;
    };
    let t = std::time::Instant::now();
    let agents = client.poll(&root);
    match &agents.link {
        Link::Connected => println!(
            "connected: {} live session(s) in {} ({:.0} ms)",
            agents.sessions.len(),
            root.display(),
            t.elapsed().as_secs_f64() * 1e3
        ),
        Link::Unreachable(why) => println!("gateway not reachable: {why}"),
        Link::Absent => println!("no gateway"),
    }
    for s in &agents.sessions {
        println!(
            "  {} [{}] {} · {} file(s) reported{}",
            s.harness,
            s.state,
            s.id,
            s.files.len(),
            if s.above.is_empty() {
                ""
            } else {
                " · works in a directory above"
            }
        );
    }
}
