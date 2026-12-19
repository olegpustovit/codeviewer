//! Syntax classes for drawing source: a small hand-written lexer per language family, run once per file when
//! its text is loaded. It only has to colour, so it knows comments, strings, numbers, keywords, and guesses
//! types (capitalised names) and calls (a name before an opening parenthesis).
use crate::model::Lang;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Class {
    Plain = 0,
    Keyword = 1,
    Str = 2,
    Num = 3,
    Type = 4,
    Func = 5,
    Comment = 6,
}

/// A run of one class: byte offsets into the file's text. Runs never cross a line end.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Tok {
    pub start: u32,
    pub end: u32,
    pub class: Class,
}

/// A file's text cut into lines, with the coloured runs of each line.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub text: String,
    /// Byte offset where each line starts, plus one final entry at the end of the text.
    pub starts: Vec<u32>,
    pub toks: Vec<Tok>,
    /// For each line, the index of its first run; one extra entry at the end.
    pub first: Vec<u32>,
}

impl Source {
    pub fn lines(&self) -> u32 {
        self.starts.len().saturating_sub(1) as u32
    }
    /// The text of a 1-based line, without its line end.
    pub fn line(&self, n: u32) -> &str {
        let i = n as usize;
        if i == 0 || i >= self.starts.len() {
            return "";
        }
        let s = &self.text[self.starts[i - 1] as usize..self.starts[i] as usize];
        s.trim_end_matches(['\n', '\r'])
    }
    /// The coloured runs of a 1-based line.
    pub fn toks(&self, n: u32) -> &[Tok] {
        let i = n as usize;
        if i == 0 || i >= self.first.len() {
            return &[];
        }
        &self.toks[self.first[i - 1] as usize..self.first[i] as usize]
    }
    pub fn line_start(&self, n: u32) -> u32 {
        self.starts
            .get(n.saturating_sub(1) as usize)
            .copied()
            .unwrap_or(0)
    }
    /// The identifier under a byte offset of a line, as (start, end) byte offsets in the text.
    pub fn word_at(&self, n: u32, column_byte: u32) -> Option<(u32, u32)> {
        let line = self.line(n);
        let base = self.line_start(n);
        let b = line.as_bytes();
        let at = column_byte as usize;
        if at >= b.len() || !is_ident(b[at]) {
            return None;
        }
        let (mut s, mut e) = (at, at);
        while s > 0 && is_ident(b[s - 1]) {
            s -= 1;
        }
        while e < b.len() && is_ident(b[e]) {
            e += 1;
        }
        (!b[s].is_ascii_digit()).then_some((base + s as u32, base + e as u32))
    }
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

const RUST: &[&str] = &[
    "Self", "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
    "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
    "mut", "pub", "ref", "return", "self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];
const GO: &[&str] = &[
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "false",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "iota",
    "map",
    "nil",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "true",
    "type",
    "var",
];
const C: &[&str] = &[
    "NULL",
    "auto",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "constexpr",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "explicit",
    "extern",
    "false",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "noexcept",
    "nullptr",
    "operator",
    "override",
    "private",
    "protected",
    "public",
    "register",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "template",
    "this",
    "throw",
    "true",
    "try",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];
const PYTHON: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "self", "try",
    "while", "with", "yield",
];
const JS: &[&str] = &[
    "abstract",
    "as",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "declare",
    "default",
    "delete",
    "do",
    "else",
    "enum",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "implements",
    "import",
    "in",
    "instanceof",
    "interface",
    "keyof",
    "let",
    "namespace",
    "new",
    "null",
    "of",
    "private",
    "protected",
    "public",
    "readonly",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "type",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "yield",
];
const JAVA: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "false",
    "final",
    "finally",
    "float",
    "for",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "null",
    "package",
    "private",
    "protected",
    "public",
    "record",
    "return",
    "short",
    "static",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "true",
    "try",
    "var",
    "void",
    "volatile",
    "while",
];
const SWIFT: &[&str] = &[
    "Self",
    "actor",
    "as",
    "associatedtype",
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "continue",
    "default",
    "defer",
    "deinit",
    "do",
    "else",
    "enum",
    "extension",
    "fallthrough",
    "false",
    "fileprivate",
    "for",
    "func",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "inout",
    "internal",
    "is",
    "let",
    "nil",
    "open",
    "operator",
    "private",
    "protocol",
    "public",
    "repeat",
    "return",
    "self",
    "static",
    "struct",
    "subscript",
    "super",
    "switch",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "var",
    "where",
    "while",
];
/// For files without a grammar (shell, YAML, TOML, Makefiles): the words that read as structure in most of them.
const OTHER: &[&str] = &[
    "case", "do", "done", "elif", "else", "esac", "export", "false", "fi", "for", "function", "if",
    "in", "local", "null", "return", "then", "true", "while",
];

fn keywords(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Rust => RUST,
        Lang::Go => GO,
        Lang::C | Lang::Cpp => C,
        Lang::Python => PYTHON,
        Lang::TypeScript | Lang::Tsx | Lang::JavaScript => JS,
        Lang::Java => JAVA,
        Lang::Swift => SWIFT,
        Lang::Other => OTHER,
    }
}

/// What a line starts inside of, carried from the line before.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carry {
    None,
    BlockComment,
    /// A string that runs over lines, with the byte that closes it (a backtick, or a quote tripled in Python).
    Str(u8, bool),
}

/// Lexes a whole file. Markup-like files (Other with no '#' meaning) still get strings and numbers.
pub fn highlight(lang: Lang, text: String) -> Source {
    let mut src = Source {
        starts: Vec::with_capacity(text.len() / 28 + 2),
        toks: Vec::with_capacity(text.len() / 9),
        first: Vec::new(),
        text,
    };
    let bytes = src.text.as_bytes();
    let kws = keywords(lang);
    let hash = lang.hash_comments();
    let slashes = !matches!(lang, Lang::Python);
    let prose = lang == Lang::Other && {
        let head = &bytes[..bytes.len().min(400)];
        head.first() == Some(&b'#') && head.get(1) == Some(&b' ')
    };
    let mut carry = Carry::None;
    let mut pos = 0usize;
    src.first.reserve(src.starts.capacity());
    while pos < bytes.len() {
        let end = bytes[pos..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |n| pos + n);
        src.starts.push(pos as u32);
        src.first.push(src.toks.len() as u32);
        let mut i = pos;
        let push = |toks: &mut Vec<Tok>, s: usize, e: usize, class: Class| {
            if e > s {
                toks.push(Tok {
                    start: s as u32,
                    end: e as u32,
                    class,
                });
            }
        };
        if prose {
            // Markdown and plain text: headings read as structure, the rest as text
            if bytes[pos] == b'#' {
                push(&mut src.toks, pos, end, Class::Keyword);
            }
            pos = end + 1;
            continue;
        }
        while i < end {
            match carry {
                Carry::BlockComment => {
                    let close = find(bytes, i, end, b"*/");
                    push(
                        &mut src.toks,
                        i,
                        close.map_or(end, |c| c + 2),
                        Class::Comment,
                    );
                    i = close.map_or(end, |c| c + 2);
                    if close.is_some() {
                        carry = Carry::None;
                    }
                    continue;
                }
                Carry::Str(q, triple) => {
                    let close = if triple {
                        find(bytes, i, end, &[q, q, q]).map(|c| c + 3)
                    } else {
                        bytes[i..end]
                            .iter()
                            .position(|b| *b == q)
                            .map(|c| i + c + 1)
                    };
                    push(&mut src.toks, i, close.unwrap_or(end), Class::Str);
                    i = close.unwrap_or(end);
                    if close.is_some() {
                        carry = Carry::None;
                    }
                    continue;
                }
                Carry::None => {}
            }
            let b = bytes[i];
            if slashes && b == b'/' && bytes.get(i + 1) == Some(&b'/') && lang != Lang::Other {
                push(&mut src.toks, i, end, Class::Comment);
                break;
            }
            if hash && b == b'#' && (i == pos || bytes[i - 1].is_ascii_whitespace()) {
                push(&mut src.toks, i, end, Class::Comment);
                break;
            }
            if slashes && b == b'/' && bytes.get(i + 1) == Some(&b'*') && lang != Lang::Other {
                carry = Carry::BlockComment;
                let close = find(bytes, i + 2, end, b"*/");
                push(
                    &mut src.toks,
                    i,
                    close.map_or(end, |c| c + 2),
                    Class::Comment,
                );
                if close.is_some() {
                    carry = Carry::None;
                }
                i = close.map_or(end, |c| c + 2);
                continue;
            }
            if b == b'"' || b == b'\'' || b == b'`' {
                // a Rust lifetime or a char: 'a is not a string
                if b == b'\'' && lang == Lang::Rust {
                    let closes = bytes.get(i + 2) == Some(&b'\'')
                        || (bytes.get(i + 1) == Some(&b'\\')
                            && bytes[i + 2..end.min(i + 8)].contains(&b'\''));
                    if !closes {
                        i += 1;
                        continue;
                    }
                }
                let triple = lang == Lang::Python
                    && b != b'`'
                    && bytes.get(i + 1) == Some(&b)
                    && bytes.get(i + 2) == Some(&b);
                let multiline = triple || b == b'`';
                let mut j = i + if triple { 3 } else { 1 };
                let mut closed = false;
                while j < end {
                    if bytes[j] == b'\\' && !(b == b'`' && lang == Lang::Go) {
                        j += 2;
                        continue;
                    }
                    if bytes[j] == b
                        && (!triple
                            || (bytes.get(j + 1) == Some(&b) && bytes.get(j + 2) == Some(&b)))
                    {
                        j += if triple { 3 } else { 1 };
                        closed = true;
                        break;
                    }
                    j += 1;
                }
                let j = j.min(end);
                push(&mut src.toks, i, j, Class::Str);
                if !closed && multiline {
                    carry = Carry::Str(b, triple);
                }
                i = j;
                continue;
            }
            if b.is_ascii_digit() && (i == pos || !is_ident(bytes[i - 1])) {
                let mut j = i + 1;
                while j < end
                    && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'.' || bytes[j] == b'_')
                {
                    j += 1;
                }
                push(&mut src.toks, i, j, Class::Num);
                i = j;
                continue;
            }
            if is_ident(b) {
                let mut j = i + 1;
                while j < end && is_ident(bytes[j]) {
                    j += 1;
                }
                let word = &src.text[i..j];
                let class = if kws.binary_search(&word).is_ok() {
                    Class::Keyword
                } else if bytes.get(j) == Some(&b'(')
                    || (bytes.get(j) == Some(&b'!')
                        && lang == Lang::Rust
                        && bytes.get(j + 1) != Some(&b'='))
                {
                    Class::Func
                } else if b.is_ascii_uppercase()
                    && lang != Lang::Other
                    && word.bytes().any(|c| c.is_ascii_lowercase())
                {
                    Class::Type
                } else {
                    Class::Plain
                };
                if class != Class::Plain {
                    push(&mut src.toks, i, j, class);
                }
                i = j;
                continue;
            }
            i += 1;
        }
        pos = end + 1;
    }
    if src.starts.is_empty() {
        src.starts.push(0);
        src.first.push(0);
    }
    src.starts.push(bytes.len() as u32);
    src.first.push(src.toks.len() as u32);
    src
}

fn find(bytes: &[u8], from: usize, end: usize, pat: &[u8]) -> Option<usize> {
    if from >= end {
        return None;
    }
    bytes[from..end]
        .windows(pat.len())
        .position(|w| w == pat)
        .map(|p| from + p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classes(lang: Lang, text: &str) -> Vec<(String, Class)> {
        let s = highlight(lang, text.to_string());
        s.toks
            .iter()
            .map(|t| {
                (
                    s.text[t.start as usize..t.end as usize].to_string(),
                    t.class,
                )
            })
            .collect()
    }

    #[test]
    fn keyword_lists_are_sorted_for_binary_search() {
        for list in [RUST, GO, C, PYTHON, JS, JAVA, SWIFT, OTHER] {
            assert!(
                list.windows(2).all(|w| w[0] < w[1]),
                "{:?}",
                list.windows(2).find(|w| w[0] >= w[1])
            );
        }
    }

    #[test]
    fn rust_line_gets_keywords_calls_types_strings_numbers_and_comments() {
        let got = classes(
            Lang::Rust,
            "pub fn open(p: &Path) -> Store { log!(\"x {}\", 42); helper(p) } // done\n",
        );
        let has = |s: &str, c: Class| got.iter().any(|(t, k)| t == s && *k == c);
        assert!(has("pub", Class::Keyword) && has("fn", Class::Keyword));
        assert!(has("open", Class::Func) && has("helper", Class::Func) && has("log", Class::Func));
        assert!(has("Path", Class::Type) && has("Store", Class::Type));
        assert!(
            has("\"x {}\"", Class::Str) && has("42", Class::Num) && has("// done", Class::Comment)
        );
        assert!(!got.iter().any(|(t, _)| t == "p"));
    }

    #[test]
    fn block_comments_and_long_strings_carry_over_lines() {
        let s = highlight(
            Lang::Go,
            "a := 1 /* one\ntwo */ b := \u{60}raw\nstill\u{60} + c\n".to_string(),
        );
        assert_eq!(s.lines(), 3);
        assert_eq!(s.toks(1).last().unwrap().class, Class::Comment);
        assert_eq!(s.toks(2)[0].class, Class::Comment);
        assert_eq!(
            s.text[s.toks(2)[0].start as usize..s.toks(2)[0].end as usize],
            *"two */"
        );
        assert_eq!(s.toks(2).last().unwrap().class, Class::Str);
        assert_eq!(s.toks(3)[0].class, Class::Str);
        assert_eq!(s.toks(3).len(), 1);
        let py = highlight(
            Lang::Python,
            "def f():\n    \"\"\"Doc\n    more\"\"\"\n    return 1  # why\n".to_string(),
        );
        assert_eq!(py.toks(3)[0].class, Class::Str);
        assert_eq!(
            py.toks(4).iter().map(|t| t.class).collect::<Vec<_>>(),
            [Class::Keyword, Class::Num, Class::Comment]
        );
    }

    #[test]
    fn lifetimes_are_not_strings_and_lines_are_addressable() {
        let s = highlight(
            Lang::Rust,
            "fn f<'a>(x: &'a str) -> char { 'x' }\nlet y = 2;".to_string(),
        );
        assert_eq!(
            s.toks(1).iter().filter(|t| t.class == Class::Str).count(),
            1
        );
        assert_eq!(s.lines(), 2);
        assert_eq!(s.line(2), "let y = 2;");
        assert_eq!(s.line(3), "");
        let (a, b) = s.word_at(1, 3).unwrap();
        assert_eq!(&s.text[a as usize..b as usize], "f");
        assert!(s.word_at(1, 2).is_none());
        assert_eq!(highlight(Lang::Other, String::new()).lines(), 1);
    }

    #[test]
    fn markdown_headings_stand_out_and_config_gets_comments() {
        let md = classes(
            Lang::Other,
            "# Title\n\nSome text with a 'quote and more.\n## Next\n",
        );
        assert_eq!(
            md,
            [
                ("# Title".to_string(), Class::Keyword),
                ("## Next".to_string(), Class::Keyword)
            ]
        );
        let toml = classes(
            Lang::Other,
            "[package]\nname = \"x\" # the name\nedition = 2024\n",
        );
        assert!(
            toml.contains(&("\"x\"".to_string(), Class::Str))
                && toml.contains(&("# the name".to_string(), Class::Comment))
                && toml.contains(&("2024".to_string(), Class::Num))
        );
    }
}
