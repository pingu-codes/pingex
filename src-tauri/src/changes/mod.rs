//! The Changes page's read model: what a thread's repositories have changed,
//! split into Change segments the way the review desk splits a stack.
//!
//! A thread can work in several repositories (its own directory, and each
//! member of a multi-project workspace) and, in a Stack worktree, on several
//! git branches. Every repository is read from its own top level, never from
//! the thread's directory, so paths are always root-relative.
//!
//! The scopes answer different questions:
//! - **This thread**: what the working tree holds now that it did not when
//!   the thread started, from the Start snapshot (`start_tree`). Commits,
//!   checkouts and edits made through a shell all count; changes that were
//!   already there, and other worktrees of the same repository, do not.
//! - **Status**: `git status`, as a Staged and an Unstaged segment.
//! - **Unpushed**: what the checked-out branch has that its upstream lacks.
//! - **Branch**: the checked-out branch against its base, as its pull
//!   request would show it.
//!
//! A segment with a `head_sha` carries a `base_sha` chosen so the straight
//! two-dot diff `base..head` is its answer (both may be trees); the patch read
//! is SHA-keyed and cached. The Staged and Unstaged segments have no head:
//! they read the index and the working tree.

use serde::{Deserialize, Serialize};

use crate::review::worktree_purpose::WorktreePurpose;

pub(crate) mod commands;
mod discover;
mod listing;
mod refs;
mod segments;
pub(crate) mod snapshot;
mod start_tree;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ChangesScope {
    Thread,
    Status,
    Unpushed,
    Branch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SegmentKind {
    /// The working tree now against the thread's Start snapshot.
    Thread,
    /// The index against `HEAD`.
    Staged,
    /// The working tree, untracked files included, against the index.
    Unstaged,
    /// The checked-out git branch against its upstream.
    Unpushed,
    /// The checked-out git branch against its base.
    Branch,
}

/// Which side of `git status` a working-tree diff reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum WorkingSide {
    Staged,
    Unstaged,
}

/// One file in a segment's listing (counts only, no patch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "ChangeSegmentFile")]
pub(crate) struct ChangedFile {
    pub(crate) path: String,
    pub(crate) old_path: Option<String>,
    /// `added`, `modified`, `deleted`, `renamed`, or `untracked`.
    pub(crate) status: String,
    pub(crate) additions: u64,
    pub(crate) deletions: u64,
    pub(crate) binary: bool,
    /// Names the file's new contents (a blob id), so "viewed" resets when the
    /// file changes again. `None` past the hashing cap.
    pub(crate) content_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChangeSegment {
    /// Stable across reads: `thread`, `staged`, `unstaged`, `unpushed`,
    /// `branch`.
    pub(crate) id: String,
    pub(crate) kind: SegmentKind,
    pub(crate) label: String,
    pub(crate) branch: Option<String>,
    pub(crate) pr_number: Option<i64>,
    /// What the segment is compared with, in words ("origin/main", "#101",
    /// "when this thread started").
    pub(crate) base_label: String,
    pub(crate) base_sha: String,
    /// `None` for the Staged and Unstaged segments, which read the index
    /// and the working tree.
    pub(crate) head_sha: Option<String>,
    /// Why the segment has no files when it should, in words.
    pub(crate) note: Option<String>,
    pub(crate) files: Vec<ChangedFile>,
    pub(crate) total_files: usize,
    pub(crate) truncated: bool,
    pub(crate) additions: u64,
    pub(crate) deletions: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RepoChanges {
    /// The worktree's top level, as a host path.
    pub(crate) root: String,
    /// The workspace member alias, else the folder name.
    pub(crate) label: String,
    pub(crate) branch: Option<String>,
    pub(crate) head_sha: Option<String>,
    /// `rebase` or `merge` while one is stopped half way.
    pub(crate) in_progress: Option<String>,
    pub(crate) purpose: Option<WorktreePurpose>,
    pub(crate) segments: Vec<ChangeSegment>,
    /// The repository could not be read; the others still are.
    pub(crate) error: Option<String>,
    /// Something to know about the segments, in words: no Start snapshot
    /// yet, files left out of it, an older thread's approximate start.
    pub(crate) note: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadChanges {
    pub(crate) scope: ChangesScope,
    pub(crate) repos: Vec<RepoChanges>,
    /// When the earliest Start snapshot was taken (Thread scope), in Unix
    /// seconds.
    pub(crate) snapshot_at: Option<i64>,
    /// Unix milliseconds of this read.
    pub(crate) read_at: i64,
}
