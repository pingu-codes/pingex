//! Recording a thread's Start snapshot before it works in a repository, and
//! dropping it with the thread.
//!
//! Runs at thread start and before every turn: only repositories the thread
//! has no snapshot of yet are read, so after the first turn this costs one
//! `rev-parse` per directory. It never holds a turn up for long: past a short
//! wait the turn goes ahead and the recording finishes behind it.

use std::path::Path;
use std::time::Duration;

use turso::Database;

use super::discover::{resolve_roots, thread_dirs};
use super::start_tree::{capture, pin, pin_ref, unpin};
use crate::storage::{self, StartTree};
use crate::util::host::Host;
use crate::HomeContext;

/// How long a turn waits for its Start snapshot before going ahead.
const WAIT: Duration = Duration::from_secs(2);

/// The working tree at `root`, pinned for `thread_id`.
pub(super) fn take(host: &Host, thread_id: &str, root: &str) -> Result<StartTree, String> {
    let path = Path::new(root);
    let captured = capture(host, path, &[])?;
    let commit_sha = pin(host, path, &captured.tree, &pin_ref(thread_id, root))?;
    Ok(StartTree {
        root: root.to_string(),
        commit_sha,
        skipped_large: captured.skipped_large,
        truncated: captured.truncated,
        taken_at: 0,
    })
}

async fn record(
    database: Database,
    host: Host,
    thread_id: String,
    cwd: Option<String>,
) -> Result<(), String> {
    let dirs = thread_dirs(&database, &thread_id, cwd).await?;
    if dirs.is_empty() {
        return Ok(());
    }
    let recorded: Vec<String> = storage::read_start_trees(&database, &thread_id)
        .await?
        .into_iter()
        .map(|start| start.root)
        .collect();
    let id = thread_id.clone();
    let starts = tauri::async_runtime::spawn_blocking(move || {
        resolve_roots(&host, &dirs)
            .into_iter()
            .filter(|repo| !recorded.contains(&repo.root))
            .filter_map(|repo| match take(&host, &id, &repo.root) {
                Ok(start) => Some(start),
                Err(error) => {
                    eprintln!("[changes] no start snapshot of {}: {error}", repo.root);
                    None
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|_| "Could not read the thread's repositories".to_string())?;
    for start in &starts {
        storage::write_start_tree(&database, &thread_id, start).await?;
    }
    Ok(())
}

/// Record the Start snapshot of every repository `thread_id` works in that
/// has none yet. Best effort: a failure is logged, never returned, and the
/// caller waits at most `WAIT`.
pub(crate) async fn record_start_tips(ctx: &HomeContext, thread_id: &str, cwd: Option<String>) {
    let task = tauri::async_runtime::spawn(record(
        ctx.database(),
        ctx.host(),
        thread_id.to_string(),
        cwd,
    ));
    // Past the wait, or failed to join: the recording carries on (or is lost)
    // without holding the turn.
    if let Ok(Ok(Err(error))) = tokio::time::timeout(WAIT, task).await {
        eprintln!("[changes] start snapshot not recorded: {error}");
    }
}

/// Drop everything recorded about where `thread_id` started: its Start
/// snapshots, their pins, and the start tips older threads have.
pub(crate) async fn forget_start(
    database: &Database,
    host: &Host,
    thread_id: &str,
) -> Result<(), String> {
    let starts = storage::read_start_trees(database, thread_id).await?;
    if !starts.is_empty() {
        let host = host.clone();
        let id = thread_id.to_string();
        let roots: Vec<String> = starts.into_iter().map(|start| start.root).collect();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            for root in roots {
                if host.is_dir(&root) {
                    unpin(&host, Path::new(&root), &pin_ref(&id, &root));
                }
            }
        })
        .await;
    }
    storage::delete_start_trees(database, thread_id).await?;
    storage::delete_tip_snapshots(database, thread_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_repo::{git_ok, TestRepo};

    #[tokio::test]
    async fn the_start_snapshot_is_recorded_once_per_repository_and_forgotten_with_the_thread() {
        let Some(fixture) = TestRepo::new() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let database = crate::storage::open(dir.path()).await.unwrap();
        let cwd = fixture.repo.to_str().unwrap().to_string();
        std::fs::write(fixture.repo.join("README.md"), "dirty\n").unwrap();
        record(
            database.clone(),
            Host::Native,
            "t".into(),
            Some(cwd.clone()),
        )
        .await
        .unwrap();
        let starts = storage::read_start_trees(&database, "t").await.unwrap();
        assert_eq!(starts.len(), 1);
        let first = starts[0].clone();
        let shown = fixture.git(&["show", &format!("{}:README.md", first.commit_sha)]);
        assert_eq!(shown, "dirty");

        std::fs::write(fixture.repo.join("README.md"), "later\n").unwrap();
        record(database.clone(), Host::Native, "t".into(), Some(cwd))
            .await
            .unwrap();
        let again = storage::read_start_trees(&database, "t").await.unwrap();
        assert_eq!(again, vec![first.clone()]);

        let refname = pin_ref("t", &first.root);
        assert!(git_ok(
            &fixture.repo,
            &["rev-parse", "--verify", "-q", &refname]
        ));
        forget_start(&database, &Host::Native, "t").await.unwrap();
        assert!(storage::read_start_trees(&database, "t")
            .await
            .unwrap()
            .is_empty());
        assert!(!git_ok(
            &fixture.repo,
            &["rev-parse", "--verify", "-q", &refname]
        ));
    }
}
