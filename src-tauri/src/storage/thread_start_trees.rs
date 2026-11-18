//! Thread Start snapshots: for each repository a thread works in, its working
//! tree before the thread's first turn there, as a commit pinned under
//! `refs/pingex/threads/` (`changes::start_tree`). The Changes page's "This
//! thread" compares the working tree with it.
//!
//! One row per `(thread, root)`, written once: a root with a row is never
//! recorded again for that thread.

use turso::{params, Database};

use super::db;
use crate::util::time::unix_secs;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StartTree {
    pub(crate) root: String,
    /// The pinning commit; its tree is the snapshot.
    pub(crate) commit_sha: String,
    /// Files left out for their size, root-relative.
    pub(crate) skipped_large: Vec<String>,
    /// More files had changed than the snapshot takes.
    pub(crate) truncated: bool,
    /// Unix seconds; `0` on write means now.
    pub(crate) taken_at: i64,
}

/// Record `start` unless its root already has one for the thread.
pub(crate) async fn write_start_tree(
    database: &Database,
    thread_id: &str,
    start: &StartTree,
) -> Result<(), String> {
    let connection = db::conn(database)?;
    let skipped = serde_json::to_string(&start.skipped_large).map_err(|error| error.to_string())?;
    let taken_at = if start.taken_at > 0 {
        start.taken_at
    } else {
        unix_secs()
    };
    db::exec(
        &connection,
        "INSERT OR IGNORE INTO thread_start_trees
             (thread_id, root, commit_sha, skipped_large, truncated, taken_at)
         VALUES (?, ?, ?, ?, ?, ?)",
        params![
            thread_id,
            start.root.as_str(),
            start.commit_sha.as_str(),
            skipped,
            i64::from(start.truncated),
            taken_at
        ],
    )
    .await
}

/// Every Start snapshot of `thread_id`.
pub(crate) async fn read_start_trees(
    database: &Database,
    thread_id: &str,
) -> Result<Vec<StartTree>, String> {
    let connection = db::conn(database)?;
    db::rows(
        &connection,
        "SELECT root, commit_sha, skipped_large, truncated, taken_at
         FROM thread_start_trees WHERE thread_id = ? ORDER BY root",
        params![thread_id],
        |row| {
            Ok(StartTree {
                root: db::text(row, 0)?,
                commit_sha: db::text(row, 1)?,
                skipped_large: serde_json::from_str(&db::text(row, 2)?).unwrap_or_default(),
                truncated: db::int(row, 3)? != 0,
                taken_at: db::int(row, 4)?,
            })
        },
    )
    .await
}

/// The Start snapshot of `root` for `thread_id`, if one was taken.
pub(crate) async fn read_start_tree(
    database: &Database,
    thread_id: &str,
    root: &str,
) -> Result<Option<StartTree>, String> {
    Ok(read_start_trees(database, thread_id)
        .await?
        .into_iter()
        .find(|start| start.root == root))
}

pub(crate) async fn delete_start_trees(database: &Database, thread_id: &str) -> Result<(), String> {
    let connection = db::conn(database)?;
    db::exec(
        &connection,
        "DELETE FROM thread_start_trees WHERE thread_id = ?",
        params![thread_id],
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(root: &str, commit: &str) -> StartTree {
        StartTree {
            root: root.into(),
            commit_sha: commit.into(),
            skipped_large: vec!["big.bin".into()],
            truncated: true,
            taken_at: 10,
        }
    }

    #[tokio::test]
    async fn a_root_is_recorded_once_and_read_back_whole() {
        let dir = tempfile::tempdir().unwrap();
        let database = crate::storage::open(dir.path()).await.unwrap();
        write_start_tree(&database, "t1", &start("/r", "a"))
            .await
            .unwrap();
        // A later snapshot of the same root changes nothing.
        write_start_tree(&database, "t1", &start("/r", "b"))
            .await
            .unwrap();
        write_start_tree(&database, "t1", &start("/other", "c"))
            .await
            .unwrap();
        assert_eq!(
            read_start_tree(&database, "t1", "/r").await.unwrap(),
            Some(start("/r", "a"))
        );
        assert_eq!(read_start_trees(&database, "t1").await.unwrap().len(), 2);
        assert_eq!(read_start_tree(&database, "t2", "/r").await.unwrap(), None);

        delete_start_trees(&database, "t1").await.unwrap();
        assert!(read_start_trees(&database, "t1").await.unwrap().is_empty());
    }
}
