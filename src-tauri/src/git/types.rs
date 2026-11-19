//! Structured Git output handed to the frontend.
//!
//! Everything here is a plain projection: no raw stderr, no unbounded lists, and
//! no paths beyond the repository the caller already named.

use serde::{Deserialize, Serialize};

use crate::review::worktree_purpose::WorktreePurpose;

/// Working-tree status counts, shared by the worktree cards and the branch chip.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StatusCounts {
    pub(crate) staged: usize,
    pub(crate) unstaged: usize,
    pub(crate) untracked: usize,
    pub(crate) conflicted: usize,
}

impl StatusCounts {
    pub(crate) fn is_dirty(&self) -> bool {
        self.staged + self.unstaged + self.untracked + self.conflicted > 0
    }
}

/// One changed path from `git status --porcelain=v2`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StatusFile {
    pub(crate) path: String,
    /// `staged`, `unstaged`, `untracked`, `conflicted`, or `ignored`.
    pub(crate) state: String,
    /// Two-letter porcelain-v2 XY code (e.g. `M.`, `.M`, `A.`); empty for `?`/`!`.
    pub(crate) code: String,
}

/// Branch context parsed from the `# branch.*` headers of `status --branch`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BranchInfo {
    pub(crate) branch: Option<String>,
    pub(crate) detached: bool,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
}

/// Full working-tree status for one directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GitStatus {
    pub(crate) branch: Option<String>,
    pub(crate) detached: bool,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
    pub(crate) counts: StatusCounts,
    pub(crate) files: Vec<StatusFile>,
    /// True when the real file list was longer than `MAX_STATUS_FILES`.
    pub(crate) truncated: bool,
    /// Milliseconds since the Unix epoch when this snapshot was taken.
    pub(crate) refreshed_at: i64,
}

/// High-level repository facts for a directory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GitRepoInfo {
    pub(crate) dir: String,
    pub(crate) is_git_repo: bool,
    pub(crate) root: Option<String>,
    pub(crate) common_dir: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) detached: bool,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
    /// `merge`, `rebase`, `cherry-pick`, `revert`, or `bisect` when mid-operation.
    pub(crate) in_progress: Option<String>,
    /// Set only for a hard failure (e.g. git missing); non-git folders instead
    /// report `is_git_repo = false` with no error.
    pub(crate) error: Option<String>,
}

/// One entry from `git worktree list --porcelain`, enriched with identity and
/// a lightweight status summary so the worktree view renders from one call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorktreeEntry {
    pub(crate) path: String,
    pub(crate) head: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) detached: bool,
    pub(crate) bare: bool,
    pub(crate) locked: bool,
    pub(crate) lock_reason: Option<String>,
    pub(crate) prunable: bool,
    pub(crate) prunable_reason: Option<String>,
    pub(crate) is_main: bool,
    /// True only when the canonical path lives under `<codex_home>/worktrees/`
    /// or `<codex_home>/worktrees-tmp/`; never inferred from the display name.
    pub(crate) is_codex_managed: bool,
    /// A temporary worktree under `<codex_home>/worktrees-tmp/`: scaffolding
    /// for one thread rather than a project of its own.
    pub(crate) is_temp: bool,
    /// Someone else's PR or a fork's, in the worktree Pingex made for it
    /// (locked with `checkouts::PR_WORKTREE_LOCK`, on `pr/<n>`): in the
    /// Worktrees list with its PR, but not nested in the sidebar, where its
    /// threads already file under the PR. Pingex makes my PRs' and stacks'
    /// worktrees too, on their real branches; those nest as worktrees do.
    pub(crate) is_managed_pr_worktree: bool,
    /// An agent review's own worktree (locked with
    /// `checkouts::REVIEW_WORKTREE_LOCK`): scaffolding for one run, never a
    /// sidebar row. Its thread files under the PR it reviews.
    pub(crate) is_review_worktree: bool,
    /// What Pingex knows this worktree is for: a managed PR worktree's PR, or
    /// the stack a Stack worktree holds. Filled in by the `git_worktrees`
    /// command from the profile database.
    pub(crate) purpose: Option<WorktreePurpose>,
    /// The registered directory is gone (a stale registration to prune).
    pub(crate) missing_dir: bool,
    /// This worktree's branch is also checked out in another listed worktree.
    pub(crate) branch_checked_out_elsewhere: bool,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
    /// Working-tree counts; `None` when the directory is missing or status failed.
    pub(crate) status: Option<StatusCounts>,
    /// A per-worktree problem to surface instead of dropping the row.
    pub(crate) state: Option<String>,
}

/// A recent commit for the base-revision picker and branch context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "GitCommit")]
pub(crate) struct CommitInfo {
    pub(crate) hash: String,
    pub(crate) short_hash: String,
    pub(crate) subject: String,
    pub(crate) author: String,
    pub(crate) timestamp: i64,
}

/// One branch for the review target picker. Remote-tracking branches keep their
/// remote prefix (`origin/main`), which is also what `git diff` expects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[serde(rename = "GitBranch")]
pub(crate) struct BranchRef {
    pub(crate) name: String,
    pub(crate) is_remote: bool,
    pub(crate) is_current: bool,
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum WorktreeBranchRequest {
    /// Check out an existing local branch.
    Existing { name: String },
    /// Create a new branch, optionally from a base revision.
    New { name: String, base: Option<String> },
    /// Create a local branch that tracks a remote-tracking branch
    /// (`origin/feature` → `feature`).
    Tracking { name: String, remote_ref: String },
}

#[derive(Debug, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WorktreeAddRequest {
    pub(crate) path: String,
    pub(crate) branch: WorktreeBranchRequest,
}

/// The commit `git_commit` produced, with whatever the hooks printed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommitResult {
    pub(crate) hash: String,
    pub(crate) short_hash: String,
    pub(crate) subject: String,
    pub(crate) author_name: String,
    pub(crate) author_email: String,
    /// Combined hook/stdout output of the commit, trimmed; `None` when silent.
    pub(crate) hook_output: Option<String>,
}

/// Outcome of a user-initiated fetch, pull or push.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncResult {
    /// `fetch`, `pull`, or `push`.
    pub(crate) operation: String,
    /// One redacted line, e.g. "Fetched" or "Pushed to origin/main".
    pub(crate) summary: String,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
}

/// What the project details page needs to know before showing git tabs:
/// whether the folder is the main checkout, a linked worktree, or not a
/// repository at all, plus the commit identity that would be used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GitContext {
    pub(crate) dir: String,
    pub(crate) is_git_repo: bool,
    /// `main`, `linked`, or `none`.
    pub(crate) kind: String,
    /// The main working tree, set only for a linked worktree.
    pub(crate) parent_path: Option<String>,
    pub(crate) root: Option<String>,
    pub(crate) common_dir: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) detached: bool,
    pub(crate) upstream: Option<String>,
    pub(crate) ahead: i64,
    pub(crate) behind: i64,
    pub(crate) in_progress: Option<String>,
    pub(crate) identity_name: Option<String>,
    pub(crate) identity_email: Option<String>,
    pub(crate) error: Option<String>,
}
