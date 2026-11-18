//! The Changes page's commands: the segment overview for a thread, and each
//! segment's patches on demand.

use std::path::Path;

use tauri::State;
use turso::Database;

use super::discover::{resolve_roots, thread_dirs, Repo};
use super::listing::{committed_diff, staged_diff, unstaged_diff};
use super::segments::{
    branch_segment, inspect, status_segments, thread_segment, unpushed_segment, PrHint, RepoFacts,
    RepoState, ThreadStart,
};
use super::{ChangesScope, RepoChanges, ThreadChanges, WorkingSide};
use crate::review::types::{InboxPr, ShaDiff};
use crate::storage::{self, PrLink};
use crate::util::host::Host;
use crate::AppState;

const PROVIDER: &str = "github";

/// A repository read, with what Pingex knows about it, or why it could not be.
type RepoEntry = Result<(RepoState, RepoFacts), String>;

/// What `thread_id` has changed in each repository it works in, split into
/// Change segments. `cwd` is the thread's directory as the caller knows it;
/// a workspace thread reads its members instead.
#[tauri::command]
#[specta::specta]
pub(crate) async fn git_thread_changes(
    thread_id: String,
    cwd: Option<String>,
    scope: ChangesScope,
    window: crate::HomeWindow,
    state: State<'_, AppState>,
) -> Result<ThreadChanges, String> {
    let ctx = state.ctx(&window);
    let database = ctx.database();
    let host = ctx.host();
    let dirs = thread_dirs(&database, &thread_id, cwd).await?;
    let inspect_host = host.clone();
    let inspected = tauri::async_runtime::spawn_blocking(move || {
        resolve_roots(&inspect_host, &dirs)
            .into_iter()
            .map(|repo| {
                let state = inspect(&inspect_host, &repo.root);
                (repo, state)
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| "Could not read the thread's repositories".to_string())?;

    let link = storage::read_pr_link(&database, &thread_id)
        .await
        .ok()
        .flatten();
    let mut work: Vec<(Repo, RepoEntry)> = Vec::new();
    for (repo, state) in inspected {
        let entry = match state {
            Ok(state) => {
                let facts =
                    facts_for(&database, &thread_id, &repo, &state, link.as_ref(), scope).await;
                Ok((state, facts))
            }
            Err(error) => Err(error),
        };
        work.push((repo, entry));
    }
    let snapshot_at = match scope {
        ChangesScope::Thread => storage::read_start_trees(&database, &thread_id)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|start| start.taken_at)
            .filter(|at| *at > 0)
            .min(),
        _ => None,
    };
    let repos = tauri::async_runtime::spawn_blocking(move || {
        work.into_iter()
            .map(|(repo, entry)| build_repo(&host, repo, entry, scope))
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| "Could not read the thread's changes".to_string())?;
    Ok(ThreadChanges {
        scope,
        repos,
        snapshot_at,
        read_at: crate::util::time::unix_millis(),
    })
}

fn build_repo(host: &Host, repo: Repo, entry: RepoEntry, scope: ChangesScope) -> RepoChanges {
    let (state, facts) = match entry {
        Ok(entry) => entry,
        Err(error) => {
            return RepoChanges {
                root: repo.root,
                label: repo.label,
                branch: None,
                head_sha: None,
                in_progress: None,
                purpose: None,
                segments: Vec::new(),
                error: Some(error),
                note: None,
            }
        }
    };
    let (segments, note) = match scope {
        ChangesScope::Thread => match &facts.start {
            Some(start) => {
                let (segment, note) = thread_segment(host, &state, start);
                (segment.into_iter().collect(), note)
            }
            None => (
                Vec::new(),
                Some("This thread's starting point is recorded from its next turn".to_string()),
            ),
        },
        ChangesScope::Status => (status_segments(host, &state), None),
        ChangesScope::Unpushed => {
            let (segment, note) = unpushed_segment(host, &state);
            (segment.into_iter().collect(), note)
        }
        ChangesScope::Branch => (
            branch_segment(host, &state, &facts).into_iter().collect(),
            None,
        ),
    };
    RepoChanges {
        root: repo.root,
        label: repo.label,
        branch: state.branch,
        head_sha: state.head_sha,
        in_progress: state.in_progress,
        purpose: facts.purpose,
        segments,
        error: None,
        note,
    }
}

/// The stack, PR and starting point Pingex knows for one repository. Every
/// read is best effort: a missing fact only makes the answer coarser.
async fn facts_for(
    database: &Database,
    thread_id: &str,
    repo: &Repo,
    state: &RepoState,
    link: Option<&PrLink>,
    scope: ChangesScope,
) -> RepoFacts {
    let purpose = storage::read_worktree_purpose(database, &repo.root)
        .await
        .ok()
        .flatten()
        .filter(|purpose| purpose.holds_on(state.branch.as_deref()));
    let link_here = link.filter(|link| {
        link.checkout_path
            .as_deref()
            .is_some_and(|path| same_path(path, &repo.root))
    });
    let number = match &purpose {
        Some(crate::review::worktree_purpose::WorktreePurpose::ManagedPr { number, .. }) => {
            Some(*number)
        }
        _ => link_here.map(|link| link.pr_number),
    };
    let pr = match scope {
        ChangesScope::Branch => pr_hint(database, state, number).await,
        _ => None,
    };
    let start = match scope {
        ChangesScope::Thread => thread_start(database, thread_id, &repo.root, link_here).await,
        _ => None,
    };
    RepoFacts { purpose, pr, start }
}

/// Where the thread started in `root`: its Start snapshot, else (for a thread
/// from before snapshots) the commit its start tips or PR link name.
async fn thread_start(
    database: &Database,
    thread_id: &str,
    root: &str,
    link: Option<&PrLink>,
) -> Option<ThreadStart> {
    if let Some(start) = storage::read_start_tree(database, thread_id, root)
        .await
        .ok()
        .flatten()
    {
        return Some(ThreadStart {
            commit: start.commit_sha,
            skipped_large: start.skipped_large,
            truncated: start.truncated,
            approximate: false,
        });
    }
    let tips = storage::read_tip_snapshot(database, thread_id, root)
        .await
        .ok()
        .flatten()
        .and_then(|tips| tips.head_sha);
    let commit = tips.or_else(|| link.and_then(|link| link.start_sha.clone()))?;
    Some(ThreadStart {
        commit,
        approximate: true,
        ..ThreadStart::default()
    })
}

fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches(['/', '\\']) == b.trim_end_matches(['/', '\\'])
}

/// The open PR this git branch is, from the last inbox read of any GitHub
/// remote: by number when the thread or worktree names one, else by head.
async fn pr_hint(database: &Database, state: &RepoState, number: Option<i64>) -> Option<PrHint> {
    for (remote, slug) in &state.slugs {
        let Some(payload) = storage::read_inbox_snapshot_any_case(database, PROVIDER, slug)
            .await
            .ok()
            .flatten()
        else {
            continue;
        };
        let Ok(prs) = serde_json::from_str::<Vec<InboxPr>>(&payload) else {
            continue;
        };
        if let Some(pr) = matching_pr(&prs, slug, number, state.branch.as_deref()) {
            return Some(PrHint {
                number: pr.number,
                base_ref: pr.base_ref.clone(),
                remote: Some(remote.clone()),
            });
        }
    }
    None
}

/// The PR among `prs` (an inbox read of `slug`) that a thread or worktree
/// names by `number`, else the one whose head is `branch`.
fn matching_pr<'a>(
    prs: &'a [InboxPr],
    slug: &str,
    number: Option<i64>,
    branch: Option<&str>,
) -> Option<&'a InboxPr> {
    prs.iter().find(|pr| match number {
        Some(number) => pr.number == number,
        // A fork's branch can share this branch's name.
        None => {
            branch == Some(pr.head_ref.as_str())
                && pr
                    .head_repo
                    .as_deref()
                    .is_some_and(|repo| repo.eq_ignore_ascii_case(slug))
        }
    })
}

/// A committed segment's patches: `head` against `base`, straight (two-dot),
/// by SHA.
#[tauri::command]
#[specta::specta]
pub(crate) async fn git_segment_diff(
    repo_dir: String,
    base_sha: String,
    head_sha: String,
    window: crate::HomeWindow,
    state: State<'_, AppState>,
) -> Result<ShaDiff, String> {
    let host = state.ctx(&window).host();
    tauri::async_runtime::spawn_blocking(move || {
        committed_diff(&host, Path::new(&repo_dir), &base_sha, &head_sha)
    })
    .await
    .map_err(|_| "Diff failed".to_string())?
}

/// One side of `git status` as patches: the index against `base_sha`
/// (staged), or the working tree against the index, untracked files
/// included (unstaged).
#[tauri::command]
#[specta::specta]
pub(crate) async fn git_working_diff(
    repo_dir: String,
    base_sha: String,
    side: WorkingSide,
    window: crate::HomeWindow,
    state: State<'_, AppState>,
) -> Result<ShaDiff, String> {
    let host = state.ctx(&window).host();
    tauri::async_runtime::spawn_blocking(move || match side {
        WorkingSide::Staged => staged_diff(&host, Path::new(&repo_dir), &base_sha),
        WorkingSide::Unstaged => unstaged_diff(&host, Path::new(&repo_dir)),
    })
    .await
    .map_err(|_| "Diff failed".to_string())?
}

#[cfg(test)]
mod tests {
    use super::matching_pr;
    use crate::review::types::InboxPr;

    fn pr(number: i64, head_ref: &str, head_repo: &str) -> InboxPr {
        InboxPr {
            number,
            head_ref: head_ref.into(),
            head_repo: Some(head_repo.into()),
            ..InboxPr::default()
        }
    }

    #[test]
    fn a_forks_branch_of_the_same_name_is_not_this_branchs_pr() {
        let prs = [pr(3, "main", "jo-r/desk"), pr(4, "feature", "pingex/desk")];

        assert_eq!(matching_pr(&prs, "pingex/desk", None, Some("main")), None);
        assert_eq!(
            matching_pr(&prs, "Pingex/Desk", None, Some("feature")).map(|pr| pr.number),
            Some(4)
        );
        assert_eq!(
            matching_pr(&prs, "pingex/desk", Some(3), Some("main")).map(|pr| pr.number),
            Some(3),
            "a thread that names its PR keeps it"
        );
    }
}
