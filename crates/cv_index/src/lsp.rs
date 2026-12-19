//! Optional language-server enrichment: finds servers on PATH, starts one on demand, and asks it for a
//! definition. The browser is complete without any of this; what is reported here is only what happened.
use crate::json::Json;
use cv_core::model::Lang;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// No such program on PATH.
    NotFound,
    /// On PATH; not started yet (servers start on first use, or from the project panel).
    Found,
    /// Started and answered the initialize request, in this many milliseconds.
    Answered(u32),
    /// Started but did not answer, or exited.
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    pub name: &'static str,
    pub languages: &'static str,
    pub path: Option<PathBuf>,
    pub state: State,
    /// Requests sent and answered with a location.
    pub asked: u32,
    pub answered: u32,
    pub langs: &'static [Lang],
}

impl Server {
    /// Whether the server is running and speaks this language.
    pub fn serves(&self, lang: Lang) -> bool {
        matches!(self.state, State::Answered(_)) && self.langs.contains(&lang)
    }
}

struct Conn {
    child: Child,
    stdin: ChildStdin,
    replies: Receiver<String>,
    next_id: u32,
    opened: Vec<PathBuf>,
}

impl Drop for Conn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Slot {
    server: Server,
    args: &'static [&'static str],
    langs: &'static [Lang],
    conn: Option<Conn>,
}

pub struct Servers {
    root: PathBuf,
    slots: Vec<Slot>,
}

const KNOWN: [(&str, &[&str], &str, &[Lang]); 7] = [
    ("gopls", &[], "Go", &[Lang::Go]),
    ("rust-analyzer", &[], "Rust", &[Lang::Rust]),
    ("clangd", &[], "C, C++", &[Lang::C, Lang::Cpp]),
    (
        "pyright-langserver",
        &["--stdio"],
        "Python",
        &[Lang::Python],
    ),
    (
        "typescript-language-server",
        &["--stdio"],
        "TypeScript, JavaScript",
        &[Lang::TypeScript, Lang::Tsx, Lang::JavaScript],
    ),
    ("jdtls", &[], "Java", &[Lang::Java]),
    ("sourcekit-lsp", &[], "Swift", &[Lang::Swift]),
];

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    // GUI launches get a short PATH: also look where toolchains usually install
    let extra = home
        .iter()
        .flat_map(|h| [h.join("go/bin"), h.join(".cargo/bin"), h.join(".local/bin")])
        .chain([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
    std::env::split_paths(&path)
        .chain(extra)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn send(stdin: &mut ChildStdin, body: &str) -> std::io::Result<()> {
    write!(stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    stdin.flush()
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'-' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn from_uri(u: &str) -> Option<PathBuf> {
    let rest = u.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(rest.len());
    let raw = rest.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && i + 2 < raw.len()
            && let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16)
        {
            bytes.push(v);
            i += 3;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8(bytes).ok()?))
}

/// The id of a JSON-RPC response, if the message is one: it has an id and no method.
fn response_id(msg: &str) -> Option<u32> {
    let json = Json::parse(msg)?;
    if json.get("method").is_some() {
        return None;
    }
    match json.get("id")? {
        Json::Number(n) if *n >= 0.0 => Some(*n as u32),
        _ => None,
    }
}

/// The first place a definition reply points at: (file, zero-based line). The result is a Location, a list of them,
/// or a list of LocationLinks.
pub fn first_location(msg: &str) -> Option<(PathBuf, u32)> {
    let json = Json::parse(msg)?;
    let result = json.get("result")?;
    let place = match result {
        Json::List(items) => items.first()?,
        other => other,
    };
    let (uri, range) = match place.get("targetUri") {
        Some(uri) => (
            uri,
            place
                .get("targetSelectionRange")
                .or_else(|| place.get("targetRange"))?,
        ),
        None => (place.get("uri")?, place.get("range")?),
    };
    let Json::Text(uri) = uri else { return None };
    let Json::Number(line) = range.get("start")?.get("line")? else {
        return None;
    };
    Some((from_uri(uri)?, *line as u32))
}

/// Every place a references reply lists: (file, zero-based line), in the server's order.
pub fn all_locations(msg: &str) -> Vec<(PathBuf, u32)> {
    let Some(json) = Json::parse(msg) else {
        return Vec::new();
    };
    let Some(result) = json.get("result") else {
        return Vec::new();
    };
    result
        .as_list()
        .iter()
        .filter_map(|place| {
            let uri = place.get("uri")?.as_str()?;
            let Json::Number(line) = place.get("range")?.get("start")?.get("line")? else {
                return None;
            };
            Some((from_uri(uri)?, *line as u32))
        })
        .collect()
}

impl Conn {
    fn start(program: &Path, args: &[&str], root: &Path) -> Result<(Conn, u32), String> {
        let t = Instant::now();
        let mut child = Command::new(program)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not start: {e}"))?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stdout = child.stdout.take().ok_or("no stdout")?;
        // what the program says on its error stream: kept (the first line that reads like an error, else the
        // first line) to explain a server that exits instead of answering, and drained so it never blocks
        let complaint = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        if let Some(stderr) = child.stderr.take() {
            let complaint = complaint.clone();
            std::thread::spawn(move || {
                let mut decided = false;
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line = line.trim();
                    if decided || line.is_empty() {
                        continue;
                    }
                    if let Ok(mut kept) = complaint.lock() {
                        let is_error = line.to_ascii_lowercase().starts_with("error");
                        if kept.is_empty() || is_error {
                            kept.clear();
                            kept.extend(line.chars().take(160));
                        }
                        decided = is_error;
                    }
                }
            });
        }
        let (tx, replies) = channel();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut length = 0usize;
                loop {
                    let mut line = String::new();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                    let line = line.trim();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                if length == 0 || length > 64 << 20 {
                    return;
                }
                let mut body = vec![0u8; length];
                if reader.read_exact(&mut body).is_err()
                    || tx
                        .send(String::from_utf8_lossy(&body).into_owned())
                        .is_err()
                {
                    return;
                }
            }
        });
        let mut conn = Conn {
            child,
            stdin,
            replies,
            next_id: 1,
            opened: Vec::new(),
        };
        let root_uri = json_str(&uri(root));
        let init = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{{\"processId\":{},\"rootUri\":{root_uri},\"capabilities\":{{\"textDocument\":{{\"definition\":{{\"linkSupport\":true}}}}}},\"workspaceFolders\":[{{\"uri\":{root_uri},\"name\":\"root\"}}]}}}}",
            std::process::id()
        );
        send(&mut conn.stdin, &init).map_err(|e| format!("could not write: {e}"))?;
        if conn.wait(1, Duration::from_secs(20)).is_none() {
            // gone without answering (a version manager's stand-in with nothing behind it does this), or silent
            std::thread::sleep(Duration::from_millis(50));
            let said = complaint.lock().map(|c| c.clone()).unwrap_or_default();
            return Err(match conn.child.try_wait() {
                Ok(Some(status)) if said.is_empty() => {
                    format!("exited without answering ({status})")
                }
                Ok(Some(_)) => format!("exited without answering: {said}"),
                _ => "no answer to initialize within 20 s".to_string(),
            });
        }
        send(
            &mut conn.stdin,
            "{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}",
        )
        .map_err(|e| e.to_string())?;
        Ok((conn, t.elapsed().as_millis() as u32))
    }

    fn wait(&mut self, id: u32, limit: Duration) -> Option<String> {
        let end = Instant::now() + limit;
        loop {
            let left = end.checked_duration_since(Instant::now())?;
            let msg = self.replies.recv_timeout(left).ok()?;
            if response_id(&msg) == Some(id) {
                return Some(msg);
            }
        }
    }

    fn definition(
        &mut self,
        file: &Path,
        language_id: &str,
        line: u32,
        character: u32,
    ) -> Option<(PathBuf, u32)> {
        let reply = self.ask(file, language_id, "definition", line, character, "")?;
        first_location(&reply)
    }

    /// Opens the file with the server if it has not been, sends one position request and waits for its reply.
    fn ask(
        &mut self,
        file: &Path,
        language_id: &str,
        method: &str,
        line: u32,
        character: u32,
        extra: &str,
    ) -> Option<String> {
        let u = json_str(&uri(file));
        if !self.opened.iter().any(|p| p == file) {
            let text = std::fs::read_to_string(file).ok()?;
            let open = format!(
                "{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":{u},\"languageId\":\"{language_id}\",\"version\":1,\"text\":{}}}}}}}",
                json_str(&text)
            );
            send(&mut self.stdin, &open).ok()?;
            self.opened.push(file.to_path_buf());
        }
        self.next_id += 1;
        let id = self.next_id;
        let ask = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"textDocument/{method}\",\"params\":{{\"textDocument\":{{\"uri\":{u}}},\"position\":{{\"line\":{line},\"character\":{character}}}{extra}}}}}"
        );
        send(&mut self.stdin, &ask).ok()?;
        self.wait(id, Duration::from_secs(8))
    }

    fn references(
        &mut self,
        file: &Path,
        language_id: &str,
        line: u32,
        character: u32,
    ) -> Option<Vec<(PathBuf, u32)>> {
        let reply = self.ask(
            file,
            language_id,
            "references",
            line,
            character,
            ",\"context\":{\"includeDeclaration\":false}",
        )?;
        Some(all_locations(&reply))
    }
}

fn language_id(lang: Lang) -> &'static str {
    match lang {
        Lang::Rust => "rust",
        Lang::Go => "go",
        Lang::C => "c",
        Lang::Cpp => "cpp",
        Lang::Python => "python",
        Lang::TypeScript => "typescript",
        Lang::Tsx => "typescriptreact",
        Lang::JavaScript => "javascript",
        Lang::Java => "java",
        Lang::Swift => "swift",
        Lang::Other => "plaintext",
    }
}

impl Servers {
    pub fn detect(root: &Path) -> Servers {
        let slots = KNOWN
            .iter()
            .map(|&(name, args, languages, langs)| {
                let path = on_path(name);
                let state = if path.is_some() {
                    State::Found
                } else {
                    State::NotFound
                };
                Slot {
                    server: Server {
                        name,
                        languages,
                        path,
                        state,
                        asked: 0,
                        answered: 0,
                        langs,
                    },
                    args,
                    langs,
                    conn: None,
                }
            })
            .collect();
        Servers {
            root: root.to_path_buf(),
            slots,
        }
    }

    pub fn status(&self) -> Vec<Server> {
        self.slots.iter().map(|s| s.server.clone()).collect()
    }

    /// Starts the server of a language if it is on PATH and not running. Returns whether it answered.
    pub fn start(&mut self, lang: Lang) -> bool {
        let root = self.root.clone();
        let Some(slot) = self.slots.iter_mut().find(|s| s.langs.contains(&lang)) else {
            return false;
        };
        if slot.conn.is_some() {
            return true;
        }
        let Some(path) = slot.server.path.clone() else {
            return false;
        };
        if matches!(slot.server.state, State::Failed(_)) {
            return false;
        }
        match Conn::start(&path, slot.args, &root) {
            Ok((conn, ms)) => {
                slot.conn = Some(conn);
                slot.server.state = State::Answered(ms);
                true
            }
            Err(e) => {
                slot.server.state = State::Failed(e);
                false
            }
        }
    }

    /// Asks the language's server where the name at a zero-based position is defined: (file, zero-based line).
    pub fn definition(
        &mut self,
        file: &Path,
        lang: Lang,
        line: u32,
        character: u32,
    ) -> Option<(PathBuf, u32)> {
        if !self.start(lang) {
            return None;
        }
        let slot = self.slots.iter_mut().find(|s| s.langs.contains(&lang))?;
        slot.server.asked += 1;
        let found = slot
            .conn
            .as_mut()?
            .definition(file, language_id(lang), line, character);
        if found.is_some() {
            slot.server.answered += 1;
        }
        found
    }

    /// Asks the language's server for every use of the name at a zero-based position: (file, zero-based line) each.
    /// None when no server answered; an empty list when it answered that there are none.
    pub fn references(
        &mut self,
        file: &Path,
        lang: Lang,
        line: u32,
        character: u32,
    ) -> Option<Vec<(PathBuf, u32)>> {
        if !self.start(lang) {
            return None;
        }
        let slot = self.slots.iter_mut().find(|s| s.langs.contains(&lang))?;
        slot.server.asked += 1;
        let found = slot
            .conn
            .as_mut()?
            .references(file, language_id(lang), line, character);
        if found.as_ref().is_some_and(|f| !f.is_empty()) {
            slot.server.answered += 1;
        }
        found
    }

    /// The name of the server that speaks a language, whether or not it runs.
    pub fn name_of(&self, lang: Lang) -> &'static str {
        self.slots
            .iter()
            .find(|s| s.langs.contains(&lang))
            .map_or("", |s| s.server.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locations_are_read_from_every_result_shape() {
        let single = r#"{"jsonrpc":"2.0","id":2,"result":{"uri":"file:///r/a%20b/x.go","range":{"start":{"line":41,"character":5},"end":{"line":41,"character":9}}}}"#;
        assert_eq!(
            first_location(single),
            Some((PathBuf::from("/r/a b/x.go"), 41))
        );
        let list = r#"{"id":3,"result":[{"uri":"file:///r/y.rs","range":{"start":{"line":7,"character":0},"end":{"line":7,"character":3}}}]}"#;
        assert_eq!(first_location(list), Some((PathBuf::from("/r/y.rs"), 7)));
        let link = r#"{"id":4,"result":[{"originSelectionRange":{"start":{"line":1,"character":0},"end":{"line":1,"character":2}},"targetUri":"file:///r/z.ts","targetRange":{"start":{"line":10,"character":0},"end":{"line":20,"character":1}},"targetSelectionRange":{"start":{"line":12,"character":9},"end":{"line":12,"character":12}}}]}"#;
        assert_eq!(first_location(link), Some((PathBuf::from("/r/z.ts"), 12)));
        assert_eq!(first_location(r#"{"id":5,"result":null}"#), None);
    }

    #[test]
    fn responses_are_told_from_requests_and_paths_survive_uris() {
        assert_eq!(
            response_id(r#"{"jsonrpc":"2.0","id":12,"result":null}"#),
            Some(12)
        );
        // clangd's answer to initialize names "method" as a token type, and nests an "id" of its own
        assert_eq!(
            response_id(
                r#"{"id":1,"jsonrpc":"2.0","result":{"legend":{"tokenTypes":["variable","method"]},"x":{"method":"y","id":7},"s":"a \"method\": b"}}"#
            ),
            Some(1)
        );
        // and it sorts its keys: range before uri, end before start
        let sorted = r#"{"id":2,"jsonrpc":"2.0","result":[{"range":{"end":{"character":7,"line":3},"start":{"character":4,"line":0}},"uri":"file:///r/a.c"}]}"#;
        assert_eq!(first_location(sorted), Some((PathBuf::from("/r/a.c"), 0)));
        assert_eq!(
            Json::parse(r#"{"a":[1,-2.5e1,true,null,"\u00e9\n"]}"#),
            Some(Json::Object(vec![(
                "a".into(),
                Json::List(vec![
                    Json::Number(1.0),
                    Json::Number(-25.0),
                    Json::Bool(true),
                    Json::Null,
                    Json::Text("é\n".into())
                ])
            )]))
        );
        assert_eq!(
            response_id(
                r#"{"jsonrpc":"2.0","id":3,"method":"window/workDoneProgress/create","params":{}}"#
            ),
            None
        );
        assert_eq!(
            response_id(r#"{"jsonrpc":"2.0","method":"$/progress"}"#),
            None
        );
        let p = Path::new("/Users/x/my repo/a+b.go");
        assert_eq!(from_uri(&uri(p)).as_deref(), Some(p));
        assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    }

    #[test]
    fn every_known_server_is_reported_even_when_absent() {
        let servers = Servers::detect(Path::new("/nonexistent"));
        let status = servers.status();
        assert_eq!(status.len(), KNOWN.len());
        assert!(
            status
                .iter()
                .all(|s| (s.path.is_some()) == (s.state == State::Found))
        );
    }
}
