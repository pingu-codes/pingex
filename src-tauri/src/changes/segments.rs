//! One repository's Change segments, for each scope.
//!
//! - This thread: the working tree now against the Start snapshot, as one
//!   segment.
//! - Status: the index against `HEAD` (Staged), and the working tree against
//!   the index (Unstaged).
//! - Unpushed: the checked-out branch against its upstream.
//! - Branch: the checked-out branch against its base, the way its pull request
//!   would pick it: the PR below in a stack, else its PR's base, else the
//!   remote's default branch.

use std::path::{Path, PathBuf};

use super::listing::{committed_listing, staged_listing, unstaged_listing, Listing};
use super::refs::{current_branch, empty_tree, head_sha, in_progress, merge_base, read_refs, Refs};
use super::start_tree::{capture, tree_of};
use super::{ChangeSegment, SegmentKind};
use crate::git::remotes::read_remotes;
use crate::review::worktree_purpose::WorktreePurpose;
use crate::util::host::Host;

/// What git says about a repository right now.
#[derive(Clone, Debug)]
pub(super) struct RepoState {
    pub(super) root: PathBuf,
    pub(super) branch: Option<String>,
    pub(super) head_sha: Option<String>,
    pub(super) in_progress: Option<String>,
    pub(super) refs: Refs,
    /// `(remote, owner/name)` for each remote on GitHub.
    pub(super) slugs: Vec<(String, String)>,
}

/// The PR a git branch belongs to, as the inbox last read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PrHint {
    pub(super) number: i64,
    pub(super) base_ref: String,
    /// The remote the PR's repository is.
    pub(super) remote: Option<String>,
}

/// Where a thread started in one repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ThreadStart {
    /// A commit whose tree is the start.
    pub(super) commit: String,
    /// Files the snapshot left out for their size.
    pub(super) skipped_large: Vec<String>,
    /// The snapshot left out files past its cap.
    pub(super) truncated: bool,
    /// Not a snapshot, only the commit an older thread started on, so
    /// changes already in the working tree then show too.
    pub(super) approximate: bool,
}

/// What Pingex knows about the repository, from its own database.
#[derive(Clone, Debug, Default)]
pub(super) struct RepoFacts {
    pub(super) purpose: Option<WorktreePurpose>,
    pub(super) pr: Option<PrHint>,
    pub(super) start: Option<ThreadStart>,
}

pub(super) fn inspect(host: &Host, root: &str) -> Result<RepoState, String> {
    let path = PathBuf::from(root);
    let refs = read_refs(host, &path)?;
    let slugs = read_remotes(host, &path)
        .map(|remotes| {
            remotes
                .into_iter()
                .filter_map(|remote| remote.slug.map(|slug| (remote.name, slug)))
                .collect()
        })
        .unwrap_or_default();
    Ok(RepoState {
        branch: current_branch(host, &path),
        head_sha: head_sha(host, &path),
        in_progress: in_progress(host, &path),
        refs,
        slugs,
        root: path,
    })
}

fn segment(
    id: &str,
    kind: SegmentKind,
    label: String,
    base_label: String,
    base_sha: String,
    head_sha: Option<String>,
) -> ChangeSegment {
    ChangeSegment {
        id: id.to_string(),
        kind,
        label,
        branch: None,
        pr_number: None,
        base_label,
        base_sha,
        head_sha,
        note: None,
        files: Vec::new(),
        total_files: 0,
        truncated: false,
        additions: 0,
        deletions: 0,
    }
}

fn fill(mut segment: ChangeSegment, listing: Result<Listing, String>) -> ChangeSegment {
    match listing {
        Ok(listing) => {
            segment.files = listing.files;
            segment.total_files = listing.total_files;
            segment.truncated = listing.truncated;
            segment.additions = listing.additions;
            segment.deletions = listing.deletions;
        }
        Err(error) => segment.note = Some(error),
    }
    segment
}

fn committed(host: &Host, root: &Path, segment: ChangeSegment) -> ChangeSegment {
    let Some(head) = segment.head_sha.clone() else {
        return segment;
    };
    let listing = committed_listing(host, root, &segment.base_sha, &head);
    fill(segment, listing)
}

fn has_files(segment: &ChangeSegment) -> bool {
    segment.total_files > 0 || segment.note.is_some()
}

/// `HEAD`, or the empty tree before the first commit, with its label.
fn head_or_empty(host: &Host, state: &RepoState) -> Option<(String, String)> {
    match &state.head_sha {
        Some(sha) => Some((sha.clone(), "HEAD".to_string())),
        None => Some((
            empty_tree(host, &state.root).ok()?,
            "nothing yet".to_string(),
        )),
    }
}

// --- This thread -------------------------------------------------------------

/// The working tree now against where the thread started, and a note on
/// what that comparison leaves out. No segment when nothing changed.
pub(super) fn thread_segment(
    host: &Host,
    state: &RepoState,
    start: &ThreadStart,
) -> (Option<ChangeSegment>, Option<String>) {
    let root = &state.root;
    let Some(start_tree) = tree_of(host, root, &start.commit) else {
        return (
            None,
            Some("The snapshot this thread started from is gone from the repository".to_string()),
        );
    };
    let now = match capture(host, root, &start.skipped_large) {
        Ok(now) => now,
        Err(error) => return (None, Some(error)),
    };
    let mut notes = Vec::new();
    if start.approximate {
        notes.push(
            "This thread started before snapshots were kept, so this compares with the commit it \
             started on: changes already there then show too."
                .to_string(),
        );
    }
    if !now.skipped_large.is_empty() {
        notes.push(format!(
            "Left out for their size: {}.",
            name_list(&now.skipped_large)
        ));
    }
    if start.truncated || now.truncated {
        notes.push(format!(
            "Over {} files changed, so only the first {} are compared.",
            super::start_tree::MAX_FILES,
            super::start_tree::MAX_FILES
        ));
    }
    let note = (!notes.is_empty()).then(|| notes.join(" "));
    if now.tree == start_tree {
        return (None, note);
    }
    let mut built = segment(
        "thread",
        SegmentKind::Thread,
        "This thread".into(),
        "when this thread started".into(),
        start_tree,
        Some(now.tree),
    );
    built.branch = state.branch.clone();
    let built = committed(host, root, built);
    (has_files(&built).then_some(built), note)
}

/// Up to five names, then how many more.
fn name_list(names: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut list = names
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        list.push_str(&format!(" and {} more", names.len() - SHOWN));
    }
    list
}

// --- Status ------------------------------------------------------------------

/// `git status`: what is staged, then what is not (untracked files
/// included). A side with nothing on it is left out.
pub(super) fn status_segments(host: &Host, state: &RepoState) -> Vec<ChangeSegment> {
    let Some((base, base_label)) = head_or_empty(host, state) else {
        return Vec::new();
    };
    let mut staged = segment(
        "staged",
        SegmentKind::Staged,
        "Staged".into(),
        base_label,
        base.clone(),
        None,
    );
    staged.branch = state.branch.clone();
    let staged = fill(staged, staged_listing(host, &state.root, &base));
    let mut unstaged = segment(
        "unstaged",
        SegmentKind::Unstaged,
        "Unstaged".into(),
        "the index".into(),
        base,
        None,
    );
    unstaged.branch = state.branch.clone();
    let unstaged = fill(unstaged, unstaged_listing(host, &state.root));
    [staged, unstaged].into_iter().filter(has_files).collect()
}

// --- Unpushed ----------------------------------------------------------------

/// The checked-out branch's commits that its upstream lacks. With no
/// upstream, what it has that the remote's default branch lacks. A note
/// instead when it cannot be told.
pub(super) fn unpushed_segment(
    host: &Host,
    state: &RepoState,
) -> (Option<ChangeSegment>, Option<String>) {
    let refs = &state.refs;
    let Some(head) = state.head_sha.clone() else {
        return (None, Some("Nothing is committed yet".to_string()));
    };
    let Some(branch) = state.branch.clone() else {
        return (
            None,
            Some("HEAD is detached, so there is no branch to push".to_string()),
        );
    };
    let upstream = refs
        .upstream
        .get(&branch)
        .and_then(|upstream| Some((upstream.clone(), refs.remotes.get(upstream)?.clone())));
    let (base_label, base_tip, note) = match upstream {
        Some((label, sha)) => (label, sha, None),
        None => {
            let remote = refs.preferred_remote(Some(&branch));
            match refs.default_branch(remote.as_deref()) {
                Some((_, label, sha)) => (
                    label.clone(),
                    sha,
                    Some(format!(
                        "{branch} is not on any remote, so this is what it has that {label} lacks"
                    )),
                ),
                None => {
                    return (
                        None,
                        Some(format!("{branch} has no upstream to compare with")),
                    )
                }
            }
        }
    };
    let Some(base_sha) = merge_base(host, &state.root, &base_tip, &head) else {
        return (
            None,
            Some(format!("{branch} shares no history with {base_label}")),
        );
    };
    let mut built = segment(
        "unpushed",
        SegmentKind::Unpushed,
        format!("Unpushed on {branch}"),
        base_label,
        base_sha,
        Some(head),
    );
    built.branch = Some(branch);
    let built = committed(host, &state.root, built);
    (has_files(&built).then_some(built), note)
}

// --- Branch vs base ----------------------------------------------------------

/// The checked-out git branch against its base: in a stack, the PR below
/// (the bottom PR against the stack's base); else its PR's base; else the
/// remote's default branch. On the default branch itself, what it has that
/// its upstream lacks.
pub(super) fn branch_segment(
    host: &Host,
    state: &RepoState,
    facts: &RepoFacts,
) -> Option<ChangeSegment> {
    let refs = &state.refs;
    let head = state.head_sha.clone()?;
    let branch = state.branch.clone();
    let remote = facts
        .pr
        .as_ref()
        .and_then(|pr| pr.remote.clone())
        .or_else(|| refs.preferred_remote(branch.as_deref()));
    let stacked = stack_base(state, facts, remote.as_deref());
    let (base_label, base_tip, unpushed, pr_number) = match (&stacked, &facts.pr) {
        (Some((label, tip, number)), _) => (label.clone(), tip.clone(), false, Some(*number)),
        (None, Some(pr)) => {
            let (label, sha) = refs.base_tip(remote.as_deref(), &pr.base_ref)?;
            (label, sha, false, Some(pr.number))
        }
        (None, None) => {
            let (short, label, sha) = refs.default_branch(remote.as_deref())?;
            if branch.as_deref() == Some(short.as_str()) {
                let upstream = refs.upstream.get(&short)?;
                let sha = refs.remotes.get(upstream)?.clone();
                (upstream.clone(), sha, true, None)
            } else {
                (label, sha, false, None)
            }
        }
    };
    let base_sha = merge_base(host, &state.root, &base_tip, &head)?;
    let name = branch
        .clone()
        .unwrap_or_else(|| "Detached HEAD".to_string());
    let label = match (pr_number, unpushed) {
        (Some(number), _) => format!("{name} · #{number}"),
        (None, true) => format!("Unpushed on {name}"),
        (None, false) => name.clone(),
    };
    let mut built = segment(
        "branch",
        SegmentKind::Branch,
        label,
        base_label,
        base_sha,
        Some(head),
    );
    built.branch = branch;
    built.pr_number = pr_number;
    let built = committed(host, &state.root, built);
    (built.total_files > 0 || pr_number.is_some() || built.note.is_some()).then_some(built)
}

/// In a Stack worktree on one of the stack's branches: the base its PR is
/// compared with (the PR below, or the stack's base for the bottom one), as
/// `(label, tip, this PR's number)`.
fn stack_base(
    state: &RepoState,
    facts: &RepoFacts,
    remote: Option<&str>,
) -> Option<(String, String, i64)> {
    let Some(WorktreePurpose::Stack { base_ref, prs, .. }) = &facts.purpose else {
        return None;
    };
    let branch = state.branch.as_deref()?;
    let at = prs.iter().position(|pr| pr.head_ref == branch)?;
    let number = prs[at].number;
    let refs = &state.refs;
    match at.checked_sub(1).map(|below| &prs[below]) {
        Some(below) => {
            let tip = refs.branch_tip(remote, &below.head_ref)?;
            Some((format!("#{}", below.number), tip, number))
        }
        None => {
            let (label, tip) = refs.base_tip(remote, base_ref)?;
            Some((label, tip, number))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::start_tree::pin;
    use crate::git::test_repo::TestRepo;
    use crate::review::worktree_purpose::StackMarkerPr;

    fn read(fixture: &TestRepo) -> RepoState {
        inspect(&Host::Native, fixture.repo.to_str().unwrap()).unwrap()
    }

    fn ids(segments: &[ChangeSegment]) -> Vec<&str> {
        segments.iter().map(|segment| segment.id.as_str()).collect()
    }

    fn paths(segment: &ChangeSegment) -> Vec<&str> {
        segment
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect()
    }

    /// The Start snapshot, as `snapshot::take` records it.
    fn start_of(fixture: &TestRepo) -> ThreadStart {
        let captured = capture(&Host::Native, &fixture.repo, &[]).unwrap();
        let commit = pin(
            &Host::Native,
            &fixture.repo,
            &captured.tree,
            "refs/pingex/threads/test/start",
        )
        .unwrap();
        ThreadStart {
            commit,
            skipped_large: captured.skipped_large,
            truncated: captured.truncated,
            approximate: false,
        }
    }

    fn thread_files(fixture: &TestRepo, start: &ThreadStart) -> Vec<String> {
        let (built, _) = thread_segment(&Host::Native, &read(fixture), start);
        built
            .map(|segment| paths(&segment).into_iter().map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// What was dirty before the thread stays out; shell edits, new files
    /// and deletions the thread makes come in.
    #[test]
    fn this_thread_shows_only_what_changed_since_its_start() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        fixture.commit("keep.txt", "k\n", "more");
        std::fs::write(fixture.repo.join("README.md"), "dirty before\n").unwrap();
        std::fs::write(fixture.repo.join("scratch.txt"), "already here\n").unwrap();
        let start = start_of(&fixture);
        assert!(thread_files(&fixture, &start).is_empty());

        std::fs::write(fixture.repo.join("edited.txt"), "by a shell\n").unwrap();
        std::fs::remove_file(fixture.repo.join("keep.txt")).unwrap();
        assert_eq!(
            thread_files(&fixture, &start),
            vec!["edited.txt", "keep.txt"]
        );
        let (built, note) = thread_segment(&Host::Native, &read(&fixture), &start);
        let built = built.unwrap();
        assert_eq!(built.kind, SegmentKind::Thread);
        assert_eq!(note, None);
        assert_eq!(
            built
                .files
                .iter()
                .find(|file| file.path == "keep.txt")
                .unwrap()
                .status,
            "deleted"
        );

        // A commit does not change what the thread did.
        fixture.git(&["add", "-A", "--", "edited.txt", "keep.txt"]);
        fixture.git(&["commit", "-q", "-m", "the thread commits"]);
        assert_eq!(
            thread_files(&fixture, &start),
            vec!["edited.txt", "keep.txt"]
        );
    }

    /// Refs are shared by every worktree of a repository: a commit made in
    /// another one is not this thread's.
    #[test]
    fn another_worktrees_commits_are_not_this_threads() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        let start = start_of(&fixture);
        let linked = fixture.repo.parent().unwrap().join("peer");
        fixture.git(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "peer",
            linked.to_str().unwrap(),
            "main",
        ]);
        std::fs::write(linked.join("peer.txt"), "p\n").unwrap();
        fixture.git_in(&linked, &["add", "peer.txt"]);
        fixture.git_in(&linked, &["commit", "-q", "-m", "peer work"]);
        assert!(thread_files(&fixture, &start).is_empty());
    }

    #[test]
    fn a_large_file_is_left_out_and_noted() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        let start = start_of(&fixture);
        let big = vec![b'x'; (super::super::start_tree::MAX_FILE_BYTES + 1) as usize];
        std::fs::write(fixture.repo.join("big.bin"), &big).unwrap();
        std::fs::write(fixture.repo.join("small.txt"), "s\n").unwrap();
        let (built, note) = thread_segment(&Host::Native, &read(&fixture), &start);
        assert_eq!(paths(&built.unwrap()), vec!["small.txt"]);
        assert!(note.unwrap().contains("big.bin"));
    }

    #[test]
    fn an_older_threads_start_is_marked_approximate() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        std::fs::write(fixture.repo.join("README.md"), "dirty\n").unwrap();
        let start = ThreadStart {
            commit: fixture.head(),
            approximate: true,
            ..ThreadStart::default()
        };
        let (built, note) = thread_segment(&Host::Native, &read(&fixture), &start);
        assert_eq!(paths(&built.unwrap()), vec!["README.md"]);
        assert!(note.unwrap().contains("before snapshots"));
    }

    #[test]
    fn status_splits_staged_from_unstaged() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        assert!(status_segments(&Host::Native, &read(&fixture)).is_empty());
        std::fs::write(fixture.repo.join("staged.txt"), "s\n").unwrap();
        fixture.git(&["add", "staged.txt"]);
        std::fs::create_dir_all(fixture.repo.join("sub")).unwrap();
        std::fs::write(fixture.repo.join("README.md"), "changed\n").unwrap();
        std::fs::write(fixture.repo.join("sub/[id].ts"), "x\n").unwrap();
        let segments = status_segments(&Host::Native, &read(&fixture));
        assert_eq!(ids(&segments), vec!["staged", "unstaged"]);
        assert_eq!(paths(&segments[0]), vec!["staged.txt"]);
        let mut unstaged = paths(&segments[1]);
        unstaged.sort();
        assert_eq!(unstaged, vec!["README.md", "sub/[id].ts"]);
        assert!(segments
            .iter()
            .flat_map(|segment| &segment.files)
            .all(|file| file.content_key.is_some()));

        let root = &read(&fixture).root;
        let staged =
            super::super::listing::staged_diff(&Host::Native, root, &fixture.head()).unwrap();
        assert_eq!(staged.files.len(), 1);
        let working = super::super::listing::unstaged_diff(&Host::Native, root).unwrap();
        let mut diffed: Vec<&str> = working
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        diffed.sort();
        assert_eq!(diffed, unstaged);
        assert!(working.files.iter().all(|file| !file.hunks.is_empty()));
    }

    #[test]
    fn unpushed_is_measured_against_the_upstream() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        fixture.git(&["branch", "-q", "--set-upstream-to=origin/main"]);
        let (built, _) = unpushed_segment(&Host::Native, &read(&fixture));
        assert!(built.is_none());
        fixture.commit("local.txt", "1\n", "local");
        let (built, note) = unpushed_segment(&Host::Native, &read(&fixture));
        assert_eq!(paths(&built.unwrap()), vec!["local.txt"]);
        assert_eq!(note, None);

        // A branch on no remote compares with the default branch, and says so.
        fixture.branch("solo");
        fixture.commit("solo.txt", "s\n", "solo");
        let (built, note) = unpushed_segment(&Host::Native, &read(&fixture));
        assert_eq!(paths(&built.unwrap()), vec!["local.txt", "solo.txt"]);
        assert!(note.unwrap().contains("not on any remote"));
    }

    /// The regression the old panel had: once the agent commits, the branch
    /// still shows what it changed.
    #[test]
    fn a_branch_compares_with_the_default_branch() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        fixture.branch("feature");
        fixture.commit("src/a.rs", "fn a() {}\n", "work");
        let built = branch_segment(&Host::Native, &read(&fixture), &RepoFacts::default()).unwrap();
        assert_eq!(built.base_label, "origin/main");
        assert_eq!(paths(&built), vec!["src/a.rs"]);
    }

    fn stack(prs: &[(i64, &str)]) -> RepoFacts {
        RepoFacts {
            purpose: Some(WorktreePurpose::Stack {
                repo_dir: "/repo".into(),
                number: 1,
                name: "billing".into(),
                base_ref: "main".into(),
                prs: prs
                    .iter()
                    .map(|(number, head_ref)| StackMarkerPr {
                        number: *number,
                        title: format!("PR {number}"),
                        head_ref: head_ref.to_string(),
                    })
                    .collect(),
                local_stack: false,
            }),
            ..RepoFacts::default()
        }
    }

    /// In a stack, the checked-out PR is compared with the PR below, not with
    /// the stack's base.
    #[test]
    fn a_stack_pr_compares_with_the_pr_below() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        fixture.branch("a");
        fixture.commit("a.txt", "a\n", "a");
        fixture.branch("b");
        fixture.commit("b.txt", "b\n", "b");
        let facts = stack(&[(1, "a"), (2, "b")]);
        let built = branch_segment(&Host::Native, &read(&fixture), &facts).unwrap();
        assert_eq!(built.base_label, "#1");
        assert_eq!(built.pr_number, Some(2));
        assert_eq!(paths(&built), vec!["b.txt"]);
        fixture.switch("a");
        let built = branch_segment(&Host::Native, &read(&fixture), &facts).unwrap();
        assert_eq!(built.base_label, "origin/main");
        assert_eq!(paths(&built), vec!["a.txt"]);
    }
}
