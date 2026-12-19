//! What git knows: the file list, the head, per-file history counts and change sets. All through the git
//! command line, which every developer machine has, so no library is linked for it.
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    Some(
        String::from_utf8_lossy(&git(root, args)?)
            .trim()
            .to_string(),
    )
}

pub fn is_repo(root: &Path) -> bool {
    git_text(root, &["rev-parse", "--is-inside-work-tree"]).as_deref() == Some("true")
}

/// Tracked files plus untracked ones that are not ignored, repository relative.
pub fn files(root: &Path) -> Option<Vec<String>> {
    let out = git(
        root,
        &[
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut list: Vec<String> = out
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .filter_map(|p| std::str::from_utf8(p).ok().map(str::to_string))
        .collect();
    list.sort_unstable();
    list.dedup();
    Some(list)
}

/// "branch @ abc1234", or just the short commit when detached; empty outside a repository.
pub fn head(root: &Path) -> String {
    let commit = git_text(root, &["rev-parse", "--short", "HEAD"]).unwrap_or_default();
    let branch = git_text(root, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    match (branch.is_empty(), commit.is_empty()) {
        (false, false) => format!("{branch} @ {commit}"),
        (true, false) => commit,
        _ => branch,
    }
}

/// The window that counts as recent work, as the prototype has it.
pub const RECENT_DAYS: u64 = 90;

/// Per path: (commits that touched it, of those within the recent window, time of the last one).
pub fn history(root: &Path, now: u64) -> HashMap<String, (u32, u32, u64)> {
    let mut map: HashMap<String, (u32, u32, u64)> = HashMap::new();
    let Some(out) = git(
        root,
        &[
            "log",
            "--no-renames",
            "--no-merges",
            "--name-only",
            "--format=%x01%ct",
            "-n",
            "20000",
        ],
    ) else {
        return map;
    };
    parse_history(&String::from_utf8_lossy(&out), now, &mut map);
    map
}

pub fn parse_history(log: &str, now: u64, map: &mut HashMap<String, (u32, u32, u64)>) {
    let mut time = 0u64;
    for line in log.lines() {
        if let Some(t) = line.strip_prefix('\u{1}') {
            time = t.trim().parse().unwrap_or(0);
        } else if !line.is_empty() {
            let e = map.entry(line.to_string()).or_insert((0, 0, 0));
            e.0 += 1;
            if now.saturating_sub(time) <= RECENT_DAYS * 86400 {
                e.1 += 1;
            }
            e.2 = e.2.max(time);
        }
    }
}

/// A change set to review.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    /// Uncommitted work: the working tree against HEAD, untracked files included.
    Working,
    /// The last n commits.
    Commits(u32),
}

/// One commit of a change set, newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub subject: String,
    pub author: String,
    pub time: u64,
}

pub struct Diff {
    /// Unified diff with no context lines.
    pub text: String,
    pub commits: Vec<Commit>,
    /// Untracked files (working tree only): they are wholly new.
    pub untracked: Vec<String>,
}

pub fn commit_count(root: &Path) -> u32 {
    git_text(root, &["rev-list", "--count", "HEAD"])
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

pub fn diff(root: &Path, change: Change) -> Option<Diff> {
    let base = [
        "-c",
        "core.quotepath=off",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-renames",
        "--unified=0",
    ];
    match change {
        Change::Working => {
            let text =
                String::from_utf8_lossy(&git(root, &[&base[..], &["HEAD"]].concat())?).into_owned();
            let untracked = git(root, &["ls-files", "-z", "--others", "--exclude-standard"])
                .unwrap_or_default();
            let untracked = untracked
                .split(|b| *b == 0)
                .filter(|p| !p.is_empty())
                .filter_map(|p| std::str::from_utf8(p).ok().map(str::to_string))
                .collect();
            Some(Diff {
                text,
                commits: Vec::new(),
                untracked,
            })
        }
        Change::Commits(n) => {
            let n = n.clamp(1, commit_count(root).max(1));
            // the tree before the oldest of the n commits; the empty tree when that is the first commit
            let from = git_text(root, &["rev-parse", "--verify", "-q", &format!("HEAD~{n}")])
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "4b825dc642cb6eb9a060e54bf8d69288fbee4904".to_string());
            let text = String::from_utf8_lossy(&git(
                root,
                &[&base[..], &[from.as_str(), "HEAD"]].concat(),
            )?)
            .into_owned();
            let log = git_text(
                root,
                &[
                    "log",
                    "-n",
                    &n.to_string(),
                    "--format=%h%x01%s%x01%an%x01%ct",
                ],
            )
            .unwrap_or_default();
            let commits = log
                .lines()
                .filter_map(|l| {
                    let mut p = l.split('\u{1}');
                    Some(Commit {
                        hash: p.next()?.to_string(),
                        subject: p.next()?.to_string(),
                        author: p.next()?.to_string(),
                        time: p.next()?.parse().ok()?,
                    })
                })
                .collect();
            Some(Diff {
                text,
                commits,
                untracked: Vec::new(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_counts_commits_per_path() {
        let now = 1_000_000_000;
        let log = format!(
            "\u{1}{}\n\na.go\nb.go\n\u{1}{}\n\na.go\n",
            now - 86400,
            now - 200 * 86400
        );
        let mut map = HashMap::new();
        parse_history(&log, now, &mut map);
        assert_eq!(map["a.go"], (2, 1, now - 86400));
        assert_eq!(map["b.go"], (1, 1, now - 86400));
    }
}
