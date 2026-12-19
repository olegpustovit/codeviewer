//! The on-disk cache of per-file facts: one flat little-endian file per repository, rewritten whole.
//! A file's entry is reused when its path, size and modification time are unchanged.
use cv_core::facts::{FileFacts, HOW_OPAQUE, RawField, RawImport, RawRef, RawSym};
use cv_core::model::{Lang, Shape, SymKind};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"cvfacts\x0a";

/// Where caches and notes live: the platform's per-user directory, never inside the repository being read.
pub fn data_dir(kind: &str) -> PathBuf {
    if let Some(dir) = std::env::var_os("CODEVIEWER_DATA") {
        return PathBuf::from(dir).join(kind);
    }
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join(if kind == "cache" {
            "Library/Caches/codeviewer"
        } else {
            "Library/Application Support/codeviewer"
        })
    } else if kind == "cache" {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"))
            .join("codeviewer")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share"))
            .join("codeviewer")
    }
}

/// A stable name for a repository's files in the data directory: its folder name plus a hash of the full path.
pub fn repo_key(root: &Path) -> String {
    let full = root.to_string_lossy();
    let mut h: u64 = 0xcbf29ce484222325;
    for b in full.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    let name: String = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    format!("{name}-{h:016x}")
}

pub fn cache_path(root: &Path) -> PathBuf {
    data_dir("cache").join(format!("{}.facts", repo_key(root)))
}

struct W(Vec<u8>);
impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.0.extend_from_slice(s.as_bytes());
    }
}

struct R<'a>(&'a [u8]);
impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn str(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        Some(std::str::from_utf8(self.take(n)?).ok()?.to_string())
    }
    /// A count that the remaining bytes could actually hold, so a corrupt file cannot ask for a huge allocation.
    fn count(&mut self, min_item: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n.checked_mul(min_item)? <= self.0.len()).then_some(n)
    }
}

pub fn encode(facts: &[FileFacts]) -> Vec<u8> {
    let mut w = W(Vec::with_capacity(
        facts
            .iter()
            .map(|f| {
                200 + f.shapes.len() * 2
                    + f.syms.len() * 120
                    + f.refs.len() * 22
                    + f.fields.len() * 12
                    + f.names.len() * 14
            })
            .sum(),
    ));
    w.0.extend_from_slice(MAGIC);
    w.u32(facts.len() as u32);
    for f in facts {
        w.str(&f.path);
        w.u64(f.size);
        w.u64(f.mtime);
        w.u8(f.lang as u8);
        w.u32(f.lines);
        w.u8(f.test as u8 | (f.generated as u8) << 1 | (f.outlined as u8) << 2);
        w.str(&f.package);
        w.u32(f.shapes.len() as u32);
        for s in &f.shapes {
            w.u8(s.indent);
            w.u8(s.len);
        }
        w.u32(f.syms.len() as u32);
        for s in &f.syms {
            w.str(&s.name);
            w.u8(s.kind as u8);
            w.u32(s.a);
            w.u32(s.b);
            w.u32(s.parent);
            w.str(&s.sig);
            w.str(&s.doc);
            w.u8(s.public as u8 | (s.test as u8) << 1);
            w.u32(s.cx as u32);
        }
        w.u32(f.names.len() as u32);
        for n in &f.names {
            w.str(n);
        }
        w.u32(f.refs.len() as u32);
        for r in &f.refs {
            w.u32(r.sym);
            w.u32(r.name);
            w.u32(r.qual);
            w.u8(r.call as u8);
            w.u32(r.count);
            w.u8(r.how);
            w.u32(r.owner);
        }
        w.u32(f.fields.len() as u32);
        for d in &f.fields {
            w.u32(d.owner);
            w.u32(d.name);
            w.u32(d.ty);
        }
        w.u32(f.imports.len() as u32);
        for i in &f.imports {
            w.str(&i.path);
            w.str(&i.names);
        }
    }
    w.0
}

/// None when the bytes are not a cache of this version or are damaged in any way: the caller then re-reads everything.
pub fn decode(bytes: &[u8]) -> Option<Vec<FileFacts>> {
    let mut r = R(bytes);
    if r.take(8)? != MAGIC {
        return None;
    }
    let n = r.count(40)?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let path = r.str()?;
        let (size, mtime) = (r.u64()?, r.u64()?);
        let lang = Lang::from_u8(r.u8()?);
        let lines = r.u32()?;
        let flags = r.u8()?;
        let package = r.str()?;
        let shapes = r.count(2)?;
        let shapes: Vec<Shape> = r
            .take(shapes * 2)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| Shape {
                indent: c[0],
                len: c[1],
            })
            .collect();
        let count = r.count(26)?;
        let mut syms = Vec::with_capacity(count);
        for _ in 0..count {
            let name = r.str()?;
            let kind = SymKind::from_u8(r.u8()?);
            let (a, b, parent) = (r.u32()?, r.u32()?, r.u32()?);
            let (sig, doc) = (r.str()?, r.str()?);
            let flags = r.u8()?;
            let cx = r.u32()? as u16;
            syms.push(RawSym {
                name,
                kind,
                a,
                b,
                parent,
                sig,
                doc,
                public: flags & 1 != 0,
                test: flags & 2 != 0,
                cx,
            });
        }
        let count = r.count(4)?;
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            names.push(r.str()?);
        }
        let count = r.count(22)?;
        let mut refs = Vec::with_capacity(count);
        for _ in 0..count {
            let (sym, name, qual) = (r.u32()?, r.u32()?, r.u32()?);
            let call = r.u8()? != 0;
            let count = r.u32()?;
            let how = r.u8()?;
            let owner = r.u32()?;
            let in_range = |i: u32| i == u32::MAX || (i as usize) < names.len();
            if !in_range(name)
                || !in_range(qual)
                || !in_range(owner)
                || how > HOW_OPAQUE
                || (sym != u32::MAX && sym as usize >= syms.len())
            {
                return None;
            }
            refs.push(RawRef {
                sym,
                name,
                qual,
                call,
                count,
                how,
                owner,
            });
        }
        let count = r.count(12)?;
        let mut fields = Vec::with_capacity(count);
        for _ in 0..count {
            let d = RawField {
                owner: r.u32()?,
                name: r.u32()?,
                ty: r.u32()?,
            };
            if [d.owner, d.name, d.ty]
                .iter()
                .any(|&i| i as usize >= names.len())
            {
                return None;
            }
            fields.push(d);
        }
        let count = r.count(8)?;
        let mut imports = Vec::with_capacity(count);
        for _ in 0..count {
            imports.push(RawImport {
                path: r.str()?,
                names: r.str()?,
            });
        }
        if shapes.is_empty()
            || syms
                .iter()
                .any(|s: &RawSym| s.parent != u32::MAX && s.parent as usize >= syms.len())
        {
            return None;
        }
        out.push(FileFacts {
            path,
            size,
            mtime,
            lang,
            lines,
            test: flags & 1 != 0,
            generated: flags & 2 != 0,
            outlined: flags & 4 != 0,
            package,
            shapes,
            syms,
            names,
            refs,
            fields,
            imports,
        });
    }
    r.0.is_empty().then_some(out)
}

pub fn load(path: &Path) -> Option<Vec<FileFacts>> {
    decode(&std::fs::read(path).ok()?)
}

/// Written beside the target and renamed over it, so a reader never sees half a file.
pub fn save(path: &Path, facts: &[FileFacts]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, encode(facts))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<FileFacts> {
        let mut parser = tree_sitter::Parser::new();
        vec![
            crate::extract::extract(
                &mut parser,
                "a/b.go",
                "package b\n\nimport \"fmt\"\n\n// Hello greets.\nfunc Hello() { fmt.Println(\"hi\") }\n",
                60,
                7,
            ),
            FileFacts::plain("README.md", "# hi\n"),
        ]
    }

    #[test]
    fn facts_survive_a_round_trip() {
        let facts = sample();
        assert!(
            !facts[0].syms.is_empty() && !facts[0].refs.is_empty() && !facts[0].imports.is_empty()
        );
        assert_eq!(decode(&encode(&facts)).unwrap(), facts);
    }

    #[test]
    fn damaged_bytes_are_refused_not_trusted() {
        let bytes = encode(&sample());
        assert!(decode(&bytes[..bytes.len() - 3]).is_none());
        assert!(decode(b"not a cache").is_none());
        let mut wrong = bytes.clone();
        wrong[7] ^= 1;
        assert!(decode(&wrong).is_none());
        let mut huge = bytes;
        huge[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&huge).is_none());
    }

    #[test]
    fn repositories_get_distinct_stable_keys() {
        let a = repo_key(Path::new("/x/one/app"));
        assert_eq!(a, repo_key(Path::new("/x/one/app")));
        assert_ne!(a, repo_key(Path::new("/x/two/app")));
        assert!(a.starts_with("app-"));
    }
}
