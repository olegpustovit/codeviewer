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

/// A revision name short enough to copy around: a commit hash or a branch name.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct Rev {
    len: u8,
    bytes: [u8; 63],
}

impl Rev {
    /// None for names git could read as an option, names with characters outside what refs use, and long names.
    pub fn new(name: &str) -> Option<Rev> {
        let ok = |b: u8| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'_' | b'-' | b'~' | b'^')
        };
        if name.is_empty() || name.len() > 63 || name.starts_with('-') || !name.bytes().all(ok) {
            return None;
        }
        let mut bytes = [0u8; 63];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Rev {
            len: name.len() as u8,
            bytes,
        })
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}

/// A change set to review.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    /// Uncommitted work: the working tree against HEAD, untracked files included.
    Working,
    /// What is staged: the index against HEAD.
    Staged,
    /// What is not staged yet: the working tree against the index, untracked files included.
    Unstaged,
    /// The last n commits.
    Commits(u32),
    /// Everything after a commit, up to HEAD.
    Since(Rev),
    /// One commit alone. Its lines are placed on today's files, so they can sit a little off when the file
    /// changed again later.
    Only(Rev),
    /// This branch against another: everything since the two parted.
    Branch(Rev),
}

impl Change {
    /// A line of text that names the change set, and reads back with 'decode'.
    pub fn encode(&self) -> String {
        match self {
            Change::Working => "working".into(),
            Change::Staged => "staged".into(),
            Change::Unstaged => "unstaged".into(),
            Change::Commits(n) => format!("commits {n}"),
            Change::Since(r) => format!("since {}", r.as_str()),
            Change::Only(r) => format!("only {}", r.as_str()),
            Change::Branch(r) => format!("branch {}", r.as_str()),
        }
    }
    pub fn decode(text: &str) -> Option<Change> {
        let (kind, arg) = text.split_once(' ').unwrap_or((text, ""));
        Some(match kind {
            "working" => Change::Working,
            "staged" => Change::Staged,
            "unstaged" => Change::Unstaged,
            "commits" => Change::Commits(arg.parse().ok()?),
            "since" => Change::Since(Rev::new(arg)?),
            "only" => Change::Only(Rev::new(arg)?),
            "branch" => Change::Branch(Rev::new(arg)?),
            _ => return None,
        })
    }
    /// Whether the change set moves when files are edited or staged, so a live view must read it again.
    pub fn live(&self) -> bool {
        matches!(self, Change::Working | Change::Staged | Change::Unstaged)
    }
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

/// What a review can start from: recent commits and the other branches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Refs {
    pub branch: String,
    pub commits: Vec<Commit>,
    /// Other local branches and the remote's default, each with how many commits this branch has that it lacks.
    pub branches: Vec<(String, u32)>,
}

/// The repository's own directory (.git, or where a worktree's .git file points).
pub fn git_dir(root: &Path) -> Option<std::path::PathBuf> {
    let dir = git_text(root, &["rev-parse", "--absolute-git-dir"]).filter(|d| !d.is_empty())?;
    Some(std::path::PathBuf::from(dir))
}

pub fn commit_count(root: &Path) -> u32 {
    git_text(root, &["rev-list", "--count", "HEAD"])
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn commits(root: &Path, range: &[&str]) -> Vec<Commit> {
    let log = git_text(
        root,
        &[&["log", "--format=%h%x01%s%x01%an%x01%ct"], range].concat(),
    )
    .unwrap_or_default();
    log.lines()
        .filter_map(|l| {
            let mut p = l.split('\u{1}');
            Some(Commit {
                hash: p.next()?.to_string(),
                subject: p.next()?.to_string(),
                author: p.next()?.to_string(),
                time: p.next()?.parse().ok()?,
            })
        })
        .collect()
}

fn untracked(root: &Path) -> Vec<String> {
    git(root, &["ls-files", "-z", "--others", "--exclude-standard"])
        .unwrap_or_default()
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .filter_map(|p| std::str::from_utf8(p).ok().map(str::to_string))
        .collect()
}

/// The full hash a name stands for, when it names a commit.
fn commit_of(root: &Path, name: &str) -> Option<String> {
    git_text(
        root,
        &[
            "rev-parse",
            "--verify",
            "-q",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ],
    )
    .filter(|s| !s.is_empty())
}

pub fn refs(root: &Path) -> Refs {
    let branch = git_text(root, &["symbolic-ref", "--short", "-q", "HEAD"]).unwrap_or_default();
    let mut names: Vec<String> = git_text(
        root,
        &[
            "for-each-ref",
            "--format=%(refname:short)",
            "--sort=-committerdate",
            "refs/heads",
        ],
    )
    .unwrap_or_default()
    .lines()
    .filter(|b| *b != branch)
    .take(12)
    .map(str::to_string)
    .collect();
    if let Some(default) = git_text(
        root,
        &["symbolic-ref", "--short", "-q", "refs/remotes/origin/HEAD"],
    )
    .filter(|d| !d.is_empty())
    {
        names.insert(0, default);
    }
    if !branch.is_empty()
        && let Some(up) = git_text(
            root,
            &[
                "rev-parse",
                "--abbrev-ref",
                "-q",
                &format!("{branch}@{{upstream}}"),
            ],
        )
        .filter(|u| !u.is_empty() && !names.contains(u))
    {
        names.insert(0, up);
    }
    let branches = names
        .into_iter()
        .filter(|n| Rev::new(n).is_some())
        .filter_map(|n| {
            let ahead = git_text(
                root,
                &[
                    "rev-list",
                    "--count",
                    "--end-of-options",
                    &format!("{n}..HEAD"),
                ],
            )?
            .parse()
            .ok()?;
            Some((n, ahead))
        })
        .collect();
    Refs {
        branch,
        commits: commits(root, &["-n", "40"]),
        branches,
    }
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
    let run = |more: &[&str]| -> Option<String> {
        Some(String::from_utf8_lossy(&git(root, &[&base[..], more].concat())?).into_owned())
    };
    Some(match change {
        Change::Working => Diff {
            text: run(&["HEAD"])?,
            commits: Vec::new(),
            untracked: untracked(root),
        },
        Change::Staged => Diff {
            text: run(&["--cached", "HEAD"])?,
            commits: Vec::new(),
            untracked: Vec::new(),
        },
        Change::Unstaged => Diff {
            text: run(&[])?,
            commits: Vec::new(),
            untracked: untracked(root),
        },
        Change::Commits(n) => {
            let n = n.clamp(1, commit_count(root).max(1));
            // the tree before the oldest of the n commits; the empty tree when that is the first commit
            let from =
                commit_of(root, &format!("HEAD~{n}")).unwrap_or_else(|| EMPTY_TREE.to_string());
            Diff {
                text: run(&[from.as_str(), "HEAD"])?,
                commits: commits(root, &["-n", &n.to_string()]),
                untracked: Vec::new(),
            }
        }
        Change::Since(rev) => {
            // "abc~1" for the first commit of all has no parent: everything since the empty tree
            let from = match commit_of(root, rev.as_str()) {
                Some(from) => from,
                None => {
                    let child = rev.as_str().strip_suffix("~1")?;
                    commit_of(root, child)?;
                    EMPTY_TREE.to_string()
                }
            };
            Diff {
                text: run(&[from.as_str(), "HEAD"])?,
                commits: if from == EMPTY_TREE {
                    commits(root, &["-n", "200"])
                } else {
                    commits(root, &["-n", "200", &format!("{from}..HEAD")])
                },
                untracked: Vec::new(),
            }
        }
        Change::Only(rev) => {
            let to = commit_of(root, rev.as_str())?;
            let from =
                commit_of(root, &format!("{to}~1")).unwrap_or_else(|| EMPTY_TREE.to_string());
            Diff {
                text: run(&[from.as_str(), to.as_str()])?,
                commits: commits(root, &["-n", "1", to.as_str()]),
                untracked: Vec::new(),
            }
        }
        Change::Branch(rev) => {
            let other = commit_of(root, rev.as_str())?;
            let from = git_text(root, &["merge-base", other.as_str(), "HEAD"])
                .filter(|s| !s.is_empty())?;
            Diff {
                text: run(&[from.as_str(), "HEAD"])?,
                commits: commits(root, &["-n", "200", &format!("{from}..HEAD")]),
                untracked: Vec::new(),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_refuse_what_git_could_misread() {
        assert_eq!(Rev::new("origin/main").unwrap().as_str(), "origin/main");
        assert_eq!(Rev::new("a1b2c3d~2").unwrap().as_str(), "a1b2c3d~2");
        for bad in [
            "",
            "-n",
            "--output=x",
            "a b",
            "a;b",
            "x$(y)",
            &"z".repeat(64),
        ] {
            assert_eq!(Rev::new(bad), None, "{bad}");
        }
    }

    #[test]
    fn change_sets_read_back_from_their_names() {
        let rev = Rev::new("feature/x").unwrap();
        for c in [
            Change::Working,
            Change::Staged,
            Change::Unstaged,
            Change::Commits(3),
            Change::Since(rev),
            Change::Only(rev),
            Change::Branch(rev),
        ] {
            assert_eq!(Change::decode(&c.encode()), Some(c));
        }
        assert_eq!(Change::decode("branch -x"), None);
        assert_eq!(Change::decode("nonsense"), None);
    }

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
