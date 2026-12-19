//! A small JSON reader: enough for language-server replies and the agent gateway's lists.
/// A JSON value, read just far enough to answer two questions about a server's message: is it the reply to a request,
/// and where does it point. Servers order keys as they please (clangd sorts them, so "range" comes before "uri" and
/// "end" before "start") and their capabilities contain every protocol word, so the text cannot be searched instead.
#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> &[Json] {
        match self {
            Json::List(v) => v,
            _ => &[],
        }
    }

    /// The text under 'key', or "".
    pub fn text(&self, key: &str) -> &str {
        self.get(key).and_then(Json::as_str).unwrap_or("")
    }

    pub fn truth(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Json::Bool(true)))
    }

    pub fn parse(text: &str) -> Option<Json> {
        let mut at = 0;
        let value = Json::value(text.as_bytes(), &mut at, 0)?;
        Some(value)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn space(b: &[u8], at: &mut usize) {
        while *at < b.len() && b[*at].is_ascii_whitespace() {
            *at += 1;
        }
    }

    fn value(b: &[u8], at: &mut usize, depth: u32) -> Option<Json> {
        if depth > 200 {
            return None;
        }
        Json::space(b, at);
        match *b.get(*at)? {
            b'{' => {
                *at += 1;
                let mut pairs = Vec::new();
                loop {
                    Json::space(b, at);
                    match *b.get(*at)? {
                        b'}' => {
                            *at += 1;
                            return Some(Json::Object(pairs));
                        }
                        b',' => *at += 1,
                        _ => {
                            let key = Json::string(b, at)?;
                            Json::space(b, at);
                            if *b.get(*at)? != b':' {
                                return None;
                            }
                            *at += 1;
                            pairs.push((key, Json::value(b, at, depth + 1)?));
                        }
                    }
                }
            }
            b'[' => {
                *at += 1;
                let mut items = Vec::new();
                loop {
                    Json::space(b, at);
                    match *b.get(*at)? {
                        b']' => {
                            *at += 1;
                            return Some(Json::List(items));
                        }
                        b',' => *at += 1,
                        _ => items.push(Json::value(b, at, depth + 1)?),
                    }
                }
            }
            b'"' => Json::string(b, at).map(Json::Text),
            b't' if b[*at..].starts_with(b"true") => {
                *at += 4;
                Some(Json::Bool(true))
            }
            b'f' if b[*at..].starts_with(b"false") => {
                *at += 5;
                Some(Json::Bool(false))
            }
            b'n' if b[*at..].starts_with(b"null") => {
                *at += 4;
                Some(Json::Null)
            }
            _ => {
                let start = *at;
                while *at < b.len()
                    && matches!(b[*at], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                {
                    *at += 1;
                }
                std::str::from_utf8(&b[start..*at])
                    .ok()?
                    .parse()
                    .ok()
                    .map(Json::Number)
            }
        }
    }

    fn string(b: &[u8], at: &mut usize) -> Option<String> {
        if *b.get(*at)? != b'"' {
            return None;
        }
        *at += 1;
        let mut out = Vec::new();
        loop {
            match *b.get(*at)? {
                b'"' => {
                    *at += 1;
                    return String::from_utf8(out).ok();
                }
                b'\\' => {
                    let escaped = *b.get(*at + 1)?;
                    *at += 2;
                    let ch = match escaped {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let hex = std::str::from_utf8(b.get(*at..*at + 4)?).ok()?;
                            *at += 4;
                            // a lone surrogate half has no character; paths and names here do not need the pair
                            char::from_u32(u32::from_str_radix(hex, 16).ok()?).unwrap_or('\u{fffd}')
                        }
                        other => other as char,
                    };
                    out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                byte => {
                    out.push(byte);
                    *at += 1;
                }
            }
        }
    }
}
