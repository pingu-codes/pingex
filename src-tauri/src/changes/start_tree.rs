//! A repository's working tree as one git tree, for a thread's Start
//! snapshot and for comparing with it later.
//!
//! The tree is built in a throwaway index: it starts as `HEAD`, then only the
//! files that differ from `HEAD` (untracked ones included, ignored ones never)
//! are hashed into it. The repository's own index is never read for writing
//! or locked, so the agent's git commands are never in the way.
//!
//! Two limits keep it cheap. A file over `MAX_FILE_BYTES` is left out (it
//! stays at its `HEAD` contents in the tree) and named in `skipped_large`;
//! past `MAX_FILES` changed files, the rest are left out the same way and
//! `truncated` says so.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use super::listing::changed_paths;
use super::refs::{empty_tree, head_sha};
use crate::git::run::{run_git, run_git_with_env, READ_TIMEOUT};
use crate::util::host::Host;

/// Files bigger than this are not compared.
pub(super) const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Changed files past this many are not compared.
pub(super) const MAX_FILES: usize = 2000;

/// Who the pinning commit is by; it is never pushed or shown.
const IDENTITY: [(&str, &str); 4] = [
    ("GIT_AUTHOR_NAME", "Pingex"),
    ("GIT_AUTHOR_EMAIL", "pingex@localhost"),
    ("GIT_COMMITTER_NAME", "Pingex"),
    ("GIT_COMMITTER_EMAIL", "pingex@localhost"),
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TreeCapture {
    pub(crate) tree: String,
    /// Changed files left out for their size, root-relative.
    pub(crate) skipped_large: Vec<String>,
    /// More files changed than `MAX_FILES`; the rest were left out.
    pub(crate) truncated: bool,
}

/// The working tree at `root` as a tree id. `also_skip` names files to leave
/// out whatever their size now (the ones the start snapshot left out), so
/// both sides of a comparison leave out the same files.
pub(super) fn capture(
    host: &Host,
    root: &Path,
    also_skip: &[String],
) -> Result<TreeCapture, String> {
    capture_at_most(host, root, also_skip, MAX_FILES)
}

fn capture_at_most(
    host: &Host,
    root: &Path,
    also_skip: &[String],
    max_files: usize,
) -> Result<TreeCapture, String> {
    let head = head_sha(host, root);
    let base = match &head {
        Some(sha) => sha.clone(),
        None => empty_tree(host, root)?,
    };
    let root_str = host.path_string(root);
    let mut skipped_large = Vec::new();
    let mut paths = Vec::new();
    for path in changed_paths(host, root, &base)? {
        if also_skip.contains(&path) {
            skipped_large.push(path);
            continue;
        }
        let local = host.to_local(&host.join_str(&root_str, &path));
        match std::fs::symlink_metadata(&local) {
            Ok(meta) if meta.is_file() && meta.len() > MAX_FILE_BYTES => skipped_large.push(path),
            // A directory here is a nested repository git lists as untracked.
            Ok(meta) if meta.is_dir() => {}
            // Gone files are removed from the tree.
            _ => paths.push(path),
        }
    }
    paths.sort();
    paths.dedup();
    let truncated = paths.len() > max_files;
    paths.truncate(max_files);
    skipped_large.sort();
    skipped_large.dedup();

    let index = TempIndex::new(host, root)?;
    let env = [("GIT_INDEX_FILE", index.path.as_str())];
    let read = match &head {
        Some(sha) => run_git_with_env(host, root, &["read-tree", sha], &env, None)?,
        None => run_git_with_env(host, root, &["read-tree", "--empty"], &env, None)?,
    };
    if !read.ok {
        return Err("Could not snapshot the working tree".to_string());
    }
    if !paths.is_empty() {
        let input: String = paths.iter().map(|path| format!("{path}\0")).collect();
        let update = run_git_with_env(
            host,
            root,
            &["update-index", "--add", "--remove", "-z", "--stdin"],
            &env,
            Some(&input),
        )?;
        if !update.ok {
            return Err("Could not snapshot the working tree".to_string());
        }
    }
    let written = run_git_with_env(host, root, &["write-tree"], &env, None)?;
    let tree = written.stdout.trim().to_string();
    if !written.ok || tree.is_empty() {
        return Err("Could not snapshot the working tree".to_string());
    }
    Ok(TreeCapture {
        tree,
        skipped_large,
        truncated,
    })
}

/// Keep `tree` from being collected: a commit of it under `refname`.
/// Returns the commit id.
pub(super) fn pin(host: &Host, root: &Path, tree: &str, refname: &str) -> Result<String, String> {
    let commit = run_git_with_env(
        host,
        root,
        &["commit-tree", tree, "-m", "Pingex thread start snapshot"],
        &IDENTITY,
        None,
    )?;
    let sha = commit.stdout.trim().to_string();
    if !commit.ok || sha.is_empty() {
        return Err("Could not keep the start snapshot".to_string());
    }
    let update = run_git_with_env(host, root, &["update-ref", refname, &sha], &[], None)?;
    if !update.ok {
        return Err("Could not keep the start snapshot".to_string());
    }
    Ok(sha)
}

/// Drop a pin. Best effort: a repository that is gone has nothing to drop.
pub(super) fn unpin(host: &Host, root: &Path, refname: &str) {
    let _ = run_git_with_env(host, root, &["update-ref", "-d", refname], &[], None);
}

/// Where a thread's start snapshot of `root` is pinned. Refs are shared by
/// every worktree of a repository, so the root is part of the name.
pub(crate) fn pin_ref(thread_id: &str, root: &str) -> String {
    let safe: String = thread_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("refs/pingex/threads/{safe}/{:016x}", fnv1a(root.as_bytes()))
}

/// A stable hash (unlike `DefaultHasher`, it never changes between builds).
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The tree a commit points at.
pub(super) fn tree_of(host: &Host, root: &Path, commit: &str) -> Option<String> {
    let spec = format!("{commit}^{{tree}}");
    let output = run_git(
        host,
        root,
        &["rev-parse", "--verify", "-q", &spec],
        READ_TIMEOUT,
    )
    .ok()?;
    let tree = output.stdout.trim().to_string();
    (output.ok && !tree.is_empty()).then_some(tree)
}

/// An index file in the repository's git dir, removed on drop.
struct TempIndex<'a> {
    host: &'a Host,
    path: String,
}

impl<'a> TempIndex<'a> {
    fn new(host: &'a Host, root: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let output = run_git(
            host,
            root,
            &["rev-parse", "--absolute-git-dir"],
            READ_TIMEOUT,
        )?;
        let git_dir = output.stdout.trim();
        if !output.ok || git_dir.is_empty() {
            return Err("Could not find the repository's git folder".to_string());
        }
        let name = format!(
            "pingex-index-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Ok(Self {
            host,
            path: host.join_str(git_dir, &name),
        })
    }
}

impl Drop for TempIndex<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.host.to_local(&self.path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_repo::TestRepo;

    fn native() -> Host {
        Host::Native
    }

    fn ls_tree(fixture: &TestRepo, tree: &str) -> String {
        fixture.git(&["ls-tree", "-r", "--name-only", tree])
    }

    #[test]
    fn the_tree_holds_tracked_edits_and_untracked_files_but_not_ignored_ones() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        std::fs::write(fixture.repo.join(".gitignore"), "ignored.txt\n").unwrap();
        std::fs::write(fixture.repo.join("README.md"), "edited\n").unwrap();
        std::fs::write(fixture.repo.join("new.txt"), "n\n").unwrap();
        std::fs::write(fixture.repo.join("ignored.txt"), "i\n").unwrap();
        let index = fixture.repo.join(".git/index");
        let before = std::fs::read(&index).unwrap();

        let captured = capture(&native(), &fixture.repo, &[]).unwrap();
        let names = ls_tree(&fixture, &captured.tree);
        assert!(names.contains("new.txt"));
        assert!(names.contains(".gitignore"));
        assert!(!names.contains("ignored.txt"));
        let readme = fixture.git(&["cat-file", "-p", &format!("{}:README.md", captured.tree)]);
        assert_eq!(readme, "edited");
        // The repository's own index is untouched.
        assert_eq!(std::fs::read(&index).unwrap(), before);
        assert!(!fixture
            .repo
            .join(".git")
            .read_dir()
            .unwrap()
            .any(|entry| entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("pingex-index")));
    }

    #[test]
    fn large_files_are_left_out_and_named() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        let big = vec![b'x'; (MAX_FILE_BYTES + 1) as usize];
        std::fs::write(fixture.repo.join("big.bin"), &big).unwrap();
        std::fs::write(fixture.repo.join("small.txt"), "s\n").unwrap();
        let captured = capture(&native(), &fixture.repo, &[]).unwrap();
        assert_eq!(captured.skipped_large, vec!["big.bin".to_string()]);
        let names = ls_tree(&fixture, &captured.tree);
        assert!(!names.contains("big.bin"));
        assert!(names.contains("small.txt"));

        // Left out again later, whatever its size by then.
        std::fs::write(fixture.repo.join("big.bin"), "small now\n").unwrap();
        let again = capture(&native(), &fixture.repo, &captured.skipped_large).unwrap();
        assert!(!ls_tree(&fixture, &again.tree).contains("big.bin"));
        assert_eq!(again.skipped_large, vec!["big.bin".to_string()]);
    }

    #[test]
    fn past_the_cap_the_rest_stay_at_head() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(fixture.repo.join(name), "x\n").unwrap();
        }
        let captured = capture_at_most(&native(), &fixture.repo, &[], 2).unwrap();
        assert!(captured.truncated);
        let names = ls_tree(&fixture, &captured.tree);
        assert!(names.contains("a.txt") && names.contains("b.txt"));
        assert!(!names.contains("c.txt"));
    }

    #[test]
    fn deleted_files_leave_the_tree_and_a_clean_tree_is_heads() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        let clean = capture(&native(), &fixture.repo, &[]).unwrap();
        assert_eq!(
            Some(clean.tree.clone()),
            tree_of(&native(), &fixture.repo, "HEAD")
        );
        std::fs::remove_file(fixture.repo.join("README.md")).unwrap();
        let captured = capture(&native(), &fixture.repo, &[]).unwrap();
        assert!(!ls_tree(&fixture, &captured.tree).contains("README.md"));
    }

    #[test]
    fn a_pin_keeps_the_tree_under_a_per_root_ref() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        std::fs::write(fixture.repo.join("a.txt"), "a\n").unwrap();
        let captured = capture(&native(), &fixture.repo, &[]).unwrap();
        let refname = pin_ref("thread/1", "/repo");
        assert!(refname.starts_with("refs/pingex/threads/thread_1/"));
        assert_ne!(refname, pin_ref("thread/1", "/other"));
        let commit = pin(&native(), &fixture.repo, &captured.tree, &refname).unwrap();
        assert_eq!(
            tree_of(&native(), &fixture.repo, &commit),
            Some(captured.tree)
        );
        assert_eq!(fixture.git(&["rev-parse", &refname]).trim(), commit);
        unpin(&native(), &fixture.repo, &refname);
        assert!(!crate::git::test_repo::git_ok(
            &fixture.repo,
            &["rev-parse", "--verify", "-q", &refname]
        ));
    }
}
