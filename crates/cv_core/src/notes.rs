//! Comments left on lines, symbols, files and districts: kept per repository, and handed to an agent as text.

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u64,
    /// Repository-relative path of the file or directory.
    pub path: String,
    /// 1-based line, or 0 when the note is on the whole file or directory.
    pub line: u32,
    /// Name of the symbol the line was in when the note was written: the anchor that survives edits above it.
    pub symbol: String,
    pub text: String,
    /// Seconds since the epoch.
    pub time: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub list: Vec<Note>,
    next: u64,
}

fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => {}
            c => out.push(c),
        }
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

impl Notes {
    pub fn add(&mut self, path: &str, line: u32, symbol: &str, text: &str, time: u64) -> u64 {
        self.next += 1;
        self.list.push(Note {
            id: self.next,
            path: path.to_string(),
            line,
            symbol: symbol.to_string(),
            text: text.trim().to_string(),
            time,
        });
        self.list
            .sort_by(|a, b| (a.path.as_str(), a.line, a.id).cmp(&(b.path.as_str(), b.line, b.id)));
        self.next
    }
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.list.len();
        self.list.retain(|n| n.id != id);
        self.list.len() != before
    }
    pub fn edit(&mut self, id: u64, text: &str) {
        if let Some(n) = self.list.iter_mut().find(|n| n.id == id) {
            n.text = text.trim().to_string();
        }
    }
    pub fn get(&self, id: u64) -> Option<&Note> {
        self.list.iter().find(|n| n.id == id)
    }
    /// Notes of one file, in line order (the list is kept sorted by path, then line).
    pub fn of_path<'a>(&'a self, path: &'a str) -> &'a [Note] {
        let start = self.list.partition_point(|n| n.path.as_str() < path);
        let len = self.list[start..].partition_point(|n| n.path == path);
        &self.list[start..start + len]
    }
    /// One line per note: tab-separated fields, with newlines and tabs of the text escaped.
    pub fn encode(&self) -> String {
        let mut out = String::from("codeviewer notes 1\n");
        for n in &self.list {
            out.push_str(&format!("{}\t{}\t{}\t", n.id, n.time, n.line));
            escape(&n.path, &mut out);
            out.push('\t');
            escape(&n.symbol, &mut out);
            out.push('\t');
            escape(&n.text, &mut out);
            out.push('\n');
        }
        out
    }
    /// Lines that do not parse are skipped: a damaged file loses those notes, not all of them.
    pub fn decode(text: &str) -> Notes {
        let mut notes = Notes::default();
        for line in text.lines().skip(1) {
            let mut p = line.split('\t');
            let (Some(id), Some(time), Some(ln), Some(path), Some(symbol), Some(body)) =
                (p.next(), p.next(), p.next(), p.next(), p.next(), p.next())
            else {
                continue;
            };
            let (Ok(id), Ok(time), Ok(ln)) =
                (id.parse::<u64>(), time.parse::<u64>(), ln.parse::<u32>())
            else {
                continue;
            };
            notes.next = notes.next.max(id);
            notes.list.push(Note {
                id,
                path: unescape(path),
                line: ln,
                symbol: unescape(symbol),
                text: unescape(body),
                time,
            });
        }
        notes
            .list
            .sort_by(|a, b| (a.path.as_str(), a.line, a.id).cmp(&(b.path.as_str(), b.line, b.id)));
        notes
    }
    /// The notes as text to paste to an agent: where, then what, one block per note.
    pub fn as_text(&self) -> String {
        let mut out = String::new();
        for n in &self.list {
            out.push_str(&n.path);
            if n.line > 0 {
                out.push_str(&format!(":{}", n.line));
            }
            if !n.symbol.is_empty() {
                out.push_str(&format!(" ({})", n.symbol));
            }
            out.push('\n');
            for l in n.text.lines() {
                out.push_str("    ");
                out.push_str(l);
                out.push('\n');
            }
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        if !out.is_empty() {
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_round_trip_with_awkward_text() {
        let mut n = Notes::default();
        n.add(
            "src/b.rs",
            12,
            "impl Store",
            "why\ttwice?\nsecond \\ line",
            100,
        );
        n.add("src/a.rs", 0, "", "whole file", 101);
        let back = Notes::decode(&n.encode());
        assert_eq!(back, n);
        assert_eq!(back.list[0].path, "src/a.rs");
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let n = Notes::decode("codeviewer notes 1\nnot a note\n3\t5\t7\ta.go\tF\tok\n");
        assert_eq!(n.list.len(), 1);
        let mut n = n;
        assert_eq!(n.add("a.go", 1, "", "next", 6), 4);
    }

    #[test]
    fn text_for_an_agent_names_path_line_and_symbol() {
        let mut n = Notes::default();
        n.add(
            "internal/x.go",
            40,
            "Open",
            "handle the nil case\nand log it",
            1,
        );
        n.add("docs", 0, "", "stale", 2);
        assert_eq!(
            n.as_text(),
            "docs\n    stale\n\ninternal/x.go:40 (Open)\n    handle the nil case\n    and log it\n"
        );
    }

    #[test]
    fn notes_of_a_file_come_in_line_order_and_can_be_removed() {
        let mut n = Notes::default();
        let a = n.add("a.go", 30, "", "later", 1);
        n.add("a.go", 4, "", "earlier", 2);
        n.add("b.go", 1, "", "other", 3);
        assert_eq!(
            n.of_path("a.go").iter().map(|x| x.line).collect::<Vec<_>>(),
            [4, 30]
        );
        assert!(n.remove(a));
        assert_eq!(n.of_path("a.go").len(), 1);
        assert!(n.of_path("zz.go").is_empty());
        n.edit(2, " changed ");
        assert_eq!(n.get(2).unwrap().text, "changed");
    }
}
