//! Live agent sessions, read from a local agentpack gateway when one runs on this machine.
//!
//! The gateway writes its loopback address and a bearer secret to network/node.json under its data directory;
//! its own command line reads the same file. Two requests are made: the sessions whose working directory is the
//! open repository, and for a session with new events the tail of its conversation, from which the file paths
//! its tool calls reported are taken. Nothing here is guessed: with no gateway there are no sessions, and a
//! session whose tools report no paths has none.
use crate::json::Json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Link {
    /// No gateway record on this machine.
    #[default]
    Absent,
    /// A record exists but the gateway did not answer; why.
    Unreachable(String),
    Connected,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub harness: String,
    /// The gateway's own word for what the agent is doing: working, idle, needs_you.
    pub state: String,
    pub last_event: String,
    /// Repository-relative paths its tool calls reported, newest last.
    pub files: Vec<String>,
    /// Empty when the session works in the repository itself; otherwise the directory above it that it works in.
    pub above: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Agents {
    pub link: Link,
    pub sessions: Vec<Session>,
}

pub struct Client {
    addr: SocketAddr,
    secret: String,
    /// Per session: the last_event stamp its files were read at, and the files.
    seen: HashMap<String, (String, Vec<String>)>,
}

fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("AGENTPACK_HOME") {
        return PathBuf::from(dir);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    match std::env::var_os("XDG_DATA_HOME") {
        Some(x) => PathBuf::from(x).join("agentpack"),
        None => home.join(".local/share/agentpack"),
    }
}

fn percent(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The body of an HTTP/1.1 response read to its end: (status, body).
pub fn split_response(raw: &[u8]) -> Option<(u16, Vec<u8>)> {
    let cut = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..cut]).ok()?;
    let status: u16 = head.split(' ').nth(1)?.parse().ok()?;
    let body = &raw[cut + 4..];
    let chunked = head.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    if !chunked {
        return Some((status, body.to_vec()));
    }
    let mut out = Vec::with_capacity(body.len());
    let mut at = 0;
    loop {
        let line_end = at + body[at..].windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&body[at..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        at = line_end + 2;
        if size == 0 {
            return Some((status, out));
        }
        out.extend_from_slice(body.get(at..at + size)?);
        at += size + 2;
    }
}

/// The paths a conversation's tool calls reported: one JSON event per line, each tool call carrying
/// "locations": [{"path": ..}]. Paths outside 'root' are left out; the rest are made relative to it.
pub fn reported_files(conversation: &str, root: &Path, into: &mut Vec<String>) {
    for line in conversation.lines() {
        if !line.contains("\"locations\"") {
            continue;
        }
        let Some(event) = Json::parse(line) else {
            continue;
        };
        let Some(locations) = event.get("payload").and_then(|p| p.get("locations")) else {
            continue;
        };
        for loc in locations.as_list() {
            let path = Path::new(loc.text("path"));
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if rel.is_empty() {
                continue;
            }
            into.retain(|p| *p != rel);
            into.push(rel);
        }
    }
    let extra = into.len().saturating_sub(200);
    into.drain(..extra);
}

impl Client {
    /// The gateway this machine's record points at, if there is a record.
    pub fn discover() -> Option<Client> {
        let text = std::fs::read_to_string(home().join("network/node.json")).ok()?;
        let record = Json::parse(&text)?;
        let addr: SocketAddr = record.text("address").parse().ok()?;
        let secret = record.text("secret").to_string();
        // the record is only ever a loopback address and a 64-character secret: anything else is not followed
        if !addr.ip().is_loopback()
            || secret.len() != 64
            || !secret.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return None;
        }
        Some(Client {
            addr,
            secret,
            seen: HashMap::new(),
        })
    }

    fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let e = |e: std::io::Error| e.to_string();
        let mut stream =
            TcpStream::connect_timeout(&self.addr, Duration::from_millis(400)).map_err(e)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .map_err(e)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(e)?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
            self.addr, self.secret
        )
        .map_err(e)?;
        let mut raw = Vec::new();
        stream.take(16 << 20).read_to_end(&mut raw).map_err(e)?;
        match split_response(&raw) {
            Some((200, body)) => Ok(body),
            Some((status, _)) => Err(format!("the gateway answered {status}")),
            None => Err("the gateway's answer could not be read".into()),
        }
    }

    /// The sessions running in 'root' right now.
    pub fn poll(&mut self, root: &Path) -> Agents {
        let mut sessions = Vec::new();
        // the repository itself, then the directories above it (an agent started one level up works here too)
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for (depth, at) in root.ancestors().take(4).enumerate() {
            if depth > 0 && (home.as_deref() == Some(at) || at.parent().is_none()) {
                break;
            }
            if let Err(why) = self.poll_dir(root, at, depth > 0, &mut sessions) {
                return Agents {
                    link: Link::Unreachable(why),
                    sessions: Vec::new(),
                };
            }
        }
        self.seen
            .retain(|id, _| sessions.iter().any(|s| s.id == *id));
        Agents {
            link: Link::Connected,
            sessions,
        }
    }

    fn poll_dir(
        &mut self,
        root: &Path,
        at: &Path,
        above: bool,
        sessions: &mut Vec<Session>,
    ) -> Result<(), String> {
        let dir = at.to_string_lossy();
        let body = self.get(&format!("/api/sessions?directory={}", percent(&dir)))?;
        let list = std::str::from_utf8(&body)
            .ok()
            .and_then(Json::parse)
            .ok_or("the session list could not be read")?;
        for s in list.as_list() {
            let running = s.get("state").is_some_and(|st| st.truth("running"));
            if !running || s.get("ended_at").is_some() || s.text("directory") != dir {
                continue;
            }
            let id = s.text("id").to_string();
            if id.is_empty()
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                continue;
            }
            let last_event = s.text("last_event_at").to_string();
            let fresh = self.seen.get(&id).is_none_or(|(at, _)| *at != last_event);
            if fresh {
                let mut files = self.seen.remove(&id).map(|(_, f)| f).unwrap_or_default();
                if let Ok(conv) = self.get(&format!("/api/sessions/{id}/conversation")) {
                    reported_files(&String::from_utf8_lossy(&conv), root, &mut files);
                }
                self.seen.insert(id.clone(), (last_event.clone(), files));
            }
            let name = match (s.text("name"), s.text("title")) {
                ("", title) => title,
                (name, _) => name,
            };
            sessions.push(Session {
                files: self
                    .seen
                    .get(&id)
                    .map(|(_, f)| f.clone())
                    .unwrap_or_default(),
                id,
                name: name.to_string(),
                harness: s.text("harness").to_string(),
                state: s.text("conversation_state").to_string(),
                last_event,
                above: if above {
                    dir.to_string()
                } else {
                    String::new()
                },
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_and_plain_bodies_are_read() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]";
        assert_eq!(split_response(plain), Some((200, b"[]".to_vec())));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n[1,\r\n2\r\n2]\r\n0\r\n\r\n";
        assert_eq!(split_response(chunked), Some((200, b"[1,2]".to_vec())));
        let refused = b"HTTP/1.1 401 Unauthorized\r\n\r\nno";
        assert_eq!(split_response(refused).map(|r| r.0), Some(401));
        assert_eq!(split_response(b"garbage"), None);
    }

    #[test]
    fn only_reported_paths_inside_the_repository_count() {
        let conversation = concat!(
            "{\"seq\":1,\"kind\":\"tool_call\",\"payload\":{\"locations\":[{\"path\":\"/repo/src/a.rs\",\"line\":3}]}}\n",
            "{\"seq\":2,\"kind\":\"agent_message_chunk\",\"payload\":{\"text\":\"no \\\"locations\\\" here\"}}\n",
            "{\"seq\":3,\"kind\":\"tool_call_update\",\"payload\":{\"locations\":[{\"path\":\"/elsewhere/b.rs\"},{\"path\":\"/repo/src/c.rs\"}]}}\n",
            "{\"seq\":4,\"kind\":\"tool_call\",\"payload\":{\"locations\":[{\"path\":\"/repo/src/a.rs\"}]}}\n",
        );
        let mut files = Vec::new();
        reported_files(conversation, Path::new("/repo"), &mut files);
        assert_eq!(files, ["src/c.rs", "src/a.rs"]);
    }

    #[test]
    fn directories_are_escaped_for_the_query() {
        assert_eq!(percent("/Users/a b/c&d"), "/Users/a%20b/c%26d");
    }
}
