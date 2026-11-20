//! Schema creation, back-compat migrations, and the one-time import of the
//! pre-SQLite JSON store.
//!
//! Every table is created with `IF NOT EXISTS` and every later column addition
//! is an `ALTER TABLE` whose failure is ignored, so this runs unconditionally on
//! every open regardless of how old the database on disk is.

use serde_json::Error as JsonError;
use std::fs;
use std::path::Path;
use turso::Database;

use super::db;
use super::projects::{write_store, Store, StoredProject};

const LEGACY_MIGRATION_KEY: &str = "legacy_json_migrated";

const DDL: &str = "CREATE TABLE IF NOT EXISTS metadata (
     key TEXT PRIMARY KEY,
     value TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS projects (
     path TEXT PRIMARY KEY,
     name TEXT,
     pinned INTEGER NOT NULL DEFAULT 0,
     archived INTEGER NOT NULL DEFAULT 0,
     worktree INTEGER NOT NULL DEFAULT 0
 );
 CREATE TABLE IF NOT EXISTS project_expansion (
     project_path TEXT PRIMARY KEY,
     expanded INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS pinned_threads (
     thread_id TEXT PRIMARY KEY
 );
 CREATE TABLE IF NOT EXISTS hidden_threads (
     thread_id TEXT PRIMARY KEY
 );
 CREATE TABLE IF NOT EXISTS thread_summaries (
     thread_id TEXT PRIMARY KEY,
     cwd TEXT NOT NULL,
     title TEXT NOT NULL,
     updated_at INTEGER NOT NULL,
     status TEXT NOT NULL,
     parent_thread_id TEXT,
     agent_nickname TEXT,
     agent_role TEXT
 );
 CREATE INDEX IF NOT EXISTS thread_summaries_cwd_updated
     ON thread_summaries(cwd, updated_at DESC);
 CREATE TABLE IF NOT EXISTS thread_name_sources (
     thread_id TEXT PRIMARY KEY,
     source TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS thread_details (
     thread_id TEXT PRIMARY KEY,
     source_updated_at INTEGER NOT NULL,
     payload TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS side_questions (
     side_thread_id TEXT PRIMARY KEY,
     parent_thread_id TEXT NOT NULL,
     title TEXT NOT NULL,
     created_at INTEGER NOT NULL,
     inherited_turns INTEGER
 );
 CREATE INDEX IF NOT EXISTS side_questions_parent
     ON side_questions(parent_thread_id, created_at DESC);
 CREATE TABLE IF NOT EXISTS native_side_conversations (
     id TEXT PRIMARY KEY,
     parent_thread_id TEXT NOT NULL,
     title TEXT NOT NULL,
     created_at INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS native_side_exchanges (
     id TEXT PRIMARY KEY,
     conversation_id TEXT NOT NULL,
     question TEXT NOT NULL,
     response TEXT,
     outcome TEXT NOT NULL,
     synthetic INTEGER NOT NULL DEFAULT 0,
     refusal TEXT,
     created_at INTEGER NOT NULL
 );
 CREATE INDEX IF NOT EXISTS native_side_parent ON native_side_conversations(parent_thread_id);
 CREATE INDEX IF NOT EXISTS native_side_history ON native_side_exchanges(conversation_id, created_at);
 CREATE UNIQUE INDEX IF NOT EXISTS native_side_pending ON native_side_exchanges(conversation_id) WHERE outcome = 'pending';
 CREATE TABLE IF NOT EXISTS thread_branches (
     thread_id TEXT PRIMARY KEY,
     parent_thread_id TEXT NOT NULL,
     group_turn_id TEXT NOT NULL,
     replaced_turn_id TEXT NOT NULL,
     inherited_turns INTEGER NOT NULL,
     edit_turn_id TEXT,
     created_at INTEGER NOT NULL
 );
 CREATE INDEX IF NOT EXISTS thread_branches_group
     ON thread_branches(group_turn_id, created_at);
 CREATE INDEX IF NOT EXISTS thread_branches_parent
     ON thread_branches(parent_thread_id);
 CREATE TABLE IF NOT EXISTS user_input_answers (
     item_id TEXT PRIMARY KEY,
     thread_id TEXT NOT NULL,
     turn_id TEXT NOT NULL,
     payload TEXT NOT NULL,
     created_at INTEGER NOT NULL,
     answered_at INTEGER,
     after_item_id TEXT
 );
 CREATE INDEX IF NOT EXISTS user_input_answers_thread
     ON user_input_answers(thread_id, created_at);
 CREATE TABLE IF NOT EXISTS thread_items (
     item_id TEXT NOT NULL,
     thread_id TEXT NOT NULL,
     turn_id TEXT NOT NULL,
     payload TEXT NOT NULL,
     recorded_at INTEGER NOT NULL,
     after_item_id TEXT,
     PRIMARY KEY (thread_id, item_id)
 );
 CREATE INDEX IF NOT EXISTS thread_items_thread
     ON thread_items(thread_id, recorded_at);
 CREATE TABLE IF NOT EXISTS journaled_turns (
     thread_id TEXT NOT NULL,
     turn_id TEXT NOT NULL,
     complete INTEGER NOT NULL DEFAULT 0,
     PRIMARY KEY (thread_id, turn_id)
 );
 CREATE TABLE IF NOT EXISTS thread_goal_events (
     thread_id TEXT NOT NULL,
     seq INTEGER NOT NULL,
     turn_id TEXT,
     after_item_id TEXT,
     after_turn_id TEXT,
     change TEXT NOT NULL,
     goal TEXT NOT NULL,
     recorded_at INTEGER NOT NULL,
     PRIMARY KEY (thread_id, seq)
 );
 CREATE TABLE IF NOT EXISTS turn_settings (
     thread_id TEXT NOT NULL,
     turn_id TEXT NOT NULL,
     model TEXT,
     reasoning_effort TEXT,
     PRIMARY KEY (thread_id, turn_id)
 );
 CREATE TABLE IF NOT EXISTS turn_usage (
     thread_id TEXT NOT NULL,
     turn_id TEXT NOT NULL,
     harness TEXT NOT NULL,
     model TEXT,
     input_tokens INTEGER NOT NULL DEFAULT 0,
     cached_input_tokens INTEGER NOT NULL DEFAULT 0,
     cache_write_input_tokens INTEGER NOT NULL DEFAULT 0,
     output_tokens INTEGER NOT NULL DEFAULT 0,
     reasoning_output_tokens INTEGER NOT NULL DEFAULT 0,
     cost_usd REAL,
     context_tokens INTEGER,
     context_window INTEGER,
     attr_system INTEGER NOT NULL DEFAULT 0,
     attr_skills INTEGER NOT NULL DEFAULT 0,
     attr_user INTEGER NOT NULL DEFAULT 0,
     attr_tool INTEGER NOT NULL DEFAULT 0,
     attr_output INTEGER NOT NULL DEFAULT 0,
     attr_reasoning INTEGER NOT NULL DEFAULT 0,
     attr_unattributed INTEGER NOT NULL DEFAULT 0,
     recorded_at INTEGER NOT NULL,
     PRIMARY KEY (thread_id, turn_id)
 );
 CREATE INDEX IF NOT EXISTS turn_usage_thread
     ON turn_usage(thread_id, recorded_at);
 CREATE INDEX IF NOT EXISTS turn_usage_recorded
     ON turn_usage(recorded_at);
 -- Written by the app-owned subagents, since removed. Kept so the threads
 -- they ran in stay hidden from the sidebar.
 CREATE TABLE IF NOT EXISTS agent_runs (
     run_id TEXT PRIMARY KEY,
     parent_thread_id TEXT NOT NULL,
     parent_turn_id TEXT NOT NULL,
     call_id TEXT,
     child_thread_id TEXT,
     name TEXT NOT NULL,
     prompt TEXT NOT NULL,
     cwd TEXT NOT NULL,
     model TEXT,
     reasoning_effort TEXT,
     status TEXT NOT NULL,
     result TEXT,
     error TEXT,
     created_at INTEGER NOT NULL,
     finished_at INTEGER
 );
 CREATE INDEX IF NOT EXISTS agent_runs_parent
     ON agent_runs(parent_thread_id, created_at DESC);
 CREATE TABLE IF NOT EXISTS review_drafts (
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     head_sha TEXT NOT NULL,
     payload TEXT NOT NULL,
     updated_at INTEGER NOT NULL,
     PRIMARY KEY (provider, repo, pr_number)
 );
 CREATE TABLE IF NOT EXISTS review_viewed_files (
    provider TEXT NOT NULL,
    repo TEXT NOT NULL,
    pr_number INTEGER NOT NULL,
    path TEXT NOT NULL,
    blob_sha TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (provider, repo, pr_number, path)
);
CREATE TABLE IF NOT EXISTS review_inbox_snapshots (
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     payload TEXT NOT NULL,
     updated_at INTEGER NOT NULL,
     PRIMARY KEY (provider, repo)
 );
 CREATE TABLE IF NOT EXISTS review_checkouts (
     repo_key TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     step TEXT NOT NULL,
     path TEXT NOT NULL,
     head_sha TEXT,
     git_branch TEXT,
     setup_done INTEGER NOT NULL DEFAULT 0,
     closed_at INTEGER,
     updated_at INTEGER NOT NULL,
     adopted INTEGER NOT NULL DEFAULT 0,
     stack_number INTEGER,
     PRIMARY KEY (repo_key, pr_number)
 );
 CREATE TABLE IF NOT EXISTS review_pr_links (
     thread_id TEXT PRIMARY KEY,
     repo_key TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     mine INTEGER NOT NULL DEFAULT 0,
     step TEXT NOT NULL,
     checkout_path TEXT,
     git_branch TEXT,
     start_sha TEXT,
     created_at INTEGER NOT NULL,
     closed_at INTEGER
 );
 CREATE TABLE IF NOT EXISTS review_seen (
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     seen_at INTEGER,
     muted_head TEXT,
     PRIMARY KEY (provider, repo, pr_number)
 );
 CREATE TABLE IF NOT EXISTS review_feed (
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     ordinal INTEGER NOT NULL,
     pr_number INTEGER NOT NULL,
     kind TEXT NOT NULL,
     actor TEXT,
     state TEXT,
     at INTEGER NOT NULL,
     PRIMARY KEY (provider, repo, ordinal)
 );
 CREATE TABLE IF NOT EXISTS project_instructions (
     project_path TEXT PRIMARY KEY,
     instructions TEXT NOT NULL,
     updated_at INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS project_sources (
     id TEXT PRIMARY KEY,
     project_path TEXT NOT NULL,
     source_path TEXT NOT NULL,
     kind TEXT NOT NULL,
     added_at INTEGER NOT NULL,
     status TEXT NOT NULL,
     indexed_at INTEGER,
     doc_count INTEGER NOT NULL DEFAULT 0,
     error TEXT
 );
 CREATE INDEX IF NOT EXISTS project_sources_project
     ON project_sources(project_path);
 CREATE TABLE IF NOT EXISTS index_lines (
     source_id TEXT NOT NULL,
     project_path TEXT NOT NULL,
     file_path TEXT NOT NULL,
     file_name TEXT NOT NULL,
     line_number INTEGER NOT NULL,
     content TEXT NOT NULL
 );
 CREATE INDEX IF NOT EXISTS index_lines_source
     ON index_lines(source_id);
 CREATE INDEX IF NOT EXISTS index_lines_project
     ON index_lines(project_path);
 CREATE TABLE IF NOT EXISTS thread_search (
     thread_id TEXT PRIMARY KEY,
     title TEXT NOT NULL,
     preview TEXT NOT NULL,
     project_path TEXT NOT NULL,
     updated_at INTEGER NOT NULL,
     archived INTEGER NOT NULL DEFAULT 0
 );
 CREATE INDEX IF NOT EXISTS thread_search_archived_updated
     ON thread_search(archived, updated_at DESC);
 CREATE TABLE IF NOT EXISTS workspaces (
     id TEXT PRIMARY KEY,
     name TEXT NOT NULL,
     hub_path TEXT NOT NULL UNIQUE,
     archived INTEGER NOT NULL DEFAULT 0
 );
 CREATE TABLE IF NOT EXISTS workspace_members (
     workspace_id TEXT NOT NULL,
     source_path TEXT NOT NULL,
     effective_path TEXT NOT NULL,
     alias TEXT NOT NULL,
     isolated INTEGER NOT NULL DEFAULT 0,
     branch TEXT,
     ordinal INTEGER NOT NULL,
     PRIMARY KEY (workspace_id, source_path),
     UNIQUE (workspace_id, alias)
 );
 CREATE INDEX IF NOT EXISTS workspace_members_effective
     ON workspace_members(effective_path);
 CREATE TABLE IF NOT EXISTS temp_worktrees (
     path TEXT PRIMARY KEY,
     parent_path TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS workspace_threads (
     thread_id TEXT PRIMARY KEY,
     workspace_id TEXT NOT NULL
 );
 CREATE INDEX IF NOT EXISTS workspace_threads_workspace
     ON workspace_threads(workspace_id);
 CREATE TABLE IF NOT EXISTS server_projects (
     project_id TEXT PRIMARY KEY,
     local_key TEXT NOT NULL UNIQUE
 );
 CREATE TABLE IF NOT EXISTS thread_sections (
     id TEXT PRIMARY KEY,
     name TEXT NOT NULL,
     icon TEXT,
     color TEXT,
     ordinal INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS sidebar_folders (
     id TEXT PRIMARY KEY,
     scope TEXT NOT NULL,
     parent_id TEXT,
     name TEXT NOT NULL,
     expanded INTEGER NOT NULL DEFAULT 1,
     ordinal INTEGER NOT NULL DEFAULT 0
 );
 CREATE TABLE IF NOT EXISTS harness_threads (
     thread_id TEXT PRIMARY KEY,
     harness TEXT NOT NULL,
     cwd TEXT NOT NULL,
     title TEXT NOT NULL,
     created_at INTEGER NOT NULL,
     updated_at INTEGER NOT NULL,
     archived INTEGER NOT NULL DEFAULT 0
 );
 CREATE TABLE IF NOT EXISTS sidebar_placements (
     item_key TEXT PRIMARY KEY,
     scope TEXT NOT NULL,
     parent_id TEXT,
     ordinal INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS repository_settings (
     repo_key TEXT PRIMARY KEY,
     setup_command TEXT,
     review_checkout_policy TEXT NOT NULL DEFAULT 'ask',
     skip_checkout_confirm INTEGER NOT NULL DEFAULT 0,
     worktree_dir TEXT,
     pr_source TEXT NOT NULL DEFAULT 'origin',
     updated_at INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS review_prs_only_repos (
     slug TEXT PRIMARY KEY,
     added_at INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS stack_worktrees (
     path TEXT PRIMARY KEY,
     repo_key TEXT NOT NULL,
     stack_number INTEGER NOT NULL,
     stack_name TEXT NOT NULL,
     base_ref TEXT NOT NULL,
     prs TEXT NOT NULL,
     local_stack INTEGER NOT NULL DEFAULT 0,
     updated_at INTEGER NOT NULL
 );
 CREATE TABLE IF NOT EXISTS review_restacks (
     repo_key TEXT NOT NULL,
     stack_number INTEGER NOT NULL,
     payload TEXT NOT NULL,
     updated_at INTEGER NOT NULL,
     PRIMARY KEY (repo_key, stack_number)
 );
 CREATE TABLE IF NOT EXISTS review_agent_reviews (
     id TEXT PRIMARY KEY,
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     repo_key TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     request TEXT NOT NULL,
     status TEXT NOT NULL,
     thread_id TEXT,
     head_sha TEXT NOT NULL,
     since_sha TEXT,
     findings INTEGER NOT NULL DEFAULT 0,
     parse_error TEXT,
     error TEXT,
     created_at INTEGER NOT NULL,
     started_at INTEGER,
     finished_at INTEGER
 );
 CREATE INDEX IF NOT EXISTS review_agent_reviews_by_pr
     ON review_agent_reviews(provider, repo, pr_number);
 CREATE TABLE IF NOT EXISTS review_findings (
     id TEXT PRIMARY KEY,
     agent_review_id TEXT NOT NULL,
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     pr_number INTEGER NOT NULL,
     ordinal INTEGER NOT NULL,
     payload TEXT NOT NULL,
     state TEXT NOT NULL DEFAULT 'draft',
     dismiss_reason TEXT,
     dismiss_note TEXT,
     updated_at INTEGER NOT NULL
 );
 CREATE INDEX IF NOT EXISTS review_findings_by_pr
     ON review_findings(provider, repo, pr_number);
 CREATE TABLE IF NOT EXISTS thread_tip_snapshots (
     thread_id TEXT NOT NULL,
     root TEXT NOT NULL,
     refname TEXT NOT NULL,
     sha TEXT,
     head_branch TEXT,
     dirty_paths TEXT,
     taken_at INTEGER NOT NULL,
     PRIMARY KEY (thread_id, root, refname)
 );
 CREATE TABLE IF NOT EXISTS thread_start_trees (
     thread_id TEXT NOT NULL,
     root TEXT NOT NULL,
     commit_sha TEXT NOT NULL,
     skipped_large TEXT NOT NULL,
     truncated INTEGER NOT NULL,
     taken_at INTEGER NOT NULL,
     PRIMARY KEY (thread_id, root)
 );
 CREATE TABLE IF NOT EXISTS review_rules (
     id TEXT PRIMARY KEY,
     provider TEXT NOT NULL,
     repo TEXT NOT NULL,
     rule TEXT NOT NULL,
     created_at INTEGER NOT NULL
 );";

/// Columns added after their table shipped. Re-running these on an up-to-date
/// database fails harmlessly ("duplicate column"), which is the only expected
/// error, so the result is ignored.
const ADDED_COLUMNS: [&str; 18] = [
    "ALTER TABLE repository_settings ADD COLUMN github_login TEXT",
    "ALTER TABLE harness_threads ADD COLUMN plan_exit_mode TEXT",
    "ALTER TABLE harness_threads ADD COLUMN permission_mode TEXT",
    "ALTER TABLE thread_summaries ADD COLUMN harness TEXT",
    "ALTER TABLE projects ADD COLUMN archived INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE thread_summaries ADD COLUMN project_id TEXT",
    "ALTER TABLE thread_summaries ADD COLUMN section_id TEXT",
    "ALTER TABLE thread_summaries ADD COLUMN parent_thread_id TEXT",
    "ALTER TABLE thread_summaries ADD COLUMN agent_nickname TEXT",
    "ALTER TABLE thread_summaries ADD COLUMN agent_role TEXT",
    "ALTER TABLE user_input_answers ADD COLUMN after_item_id TEXT",
    "ALTER TABLE thread_items ADD COLUMN after_item_id TEXT",
    "ALTER TABLE server_projects ADD COLUMN recency_at INTEGER",
    "ALTER TABLE side_questions ADD COLUMN inherited_turns INTEGER",
    "ALTER TABLE projects ADD COLUMN worktree INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE harness_threads ADD COLUMN native_session_id TEXT",
    "ALTER TABLE stack_worktrees ADD COLUMN local_stack INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE review_checkouts ADD COLUMN stack_number INTEGER",
];

pub(super) async fn initialize(database: &Database, codex_home: &Path) -> Result<(), String> {
    let connection = db::conn(database)?;
    connection
        .execute_batch(DDL)
        .await
        .map_err(|error| format!("Could not initialize Pingex database: {error}"))?;

    for statement in ADDED_COLUMNS {
        let _ = connection.execute(statement, ()).await;
    }

    db::exec(
        &connection,
        "UPDATE native_side_exchanges SET outcome = 'interrupted' WHERE outcome = 'pending'",
        (),
    )
    .await?;

    // The table used to hold answered questions only, so every pre-existing row
    // is an answer. Backfill on the run that adds the column, otherwise they
    // would all come back as still-unanswered.
    if connection
        .execute(
            "ALTER TABLE user_input_answers ADD COLUMN answered_at INTEGER",
            (),
        )
        .await
        .is_ok()
    {
        let _ = connection
            .execute(
                "UPDATE user_input_answers SET answered_at = created_at WHERE answered_at IS NULL",
                (),
            )
            .await;
    }

    // Before PR worktrees were all Pingex's own, only a `pr/<n>` worktree (or
    // a review checkout, which becomes one) was made and removed by Pingex.
    // Every other stored worktree was found on disk: adopted.
    if connection
        .execute(
            "ALTER TABLE review_checkouts ADD COLUMN adopted INTEGER NOT NULL DEFAULT 0",
            (),
        )
        .await
        .is_ok()
    {
        let _ = connection
            .execute(
                "UPDATE review_checkouts SET adopted = 1
                 WHERE step <> 'review_checkout'
                   AND COALESCE(git_branch, '') NOT IN ('pr/' || pr_number, 'pr/' || pr_number || '-local')",
                (),
            )
            .await;
    }

    migrate_legacy_json(database, codex_home).await
}

/// Import `pingu-frontend.json` (the pre-SQLite store) exactly once. The file is
/// left in place as a manual escape hatch; a marker row records that it was
/// consumed so a later edit to it is not re-imported.
async fn migrate_legacy_json(database: &Database, codex_home: &Path) -> Result<(), String> {
    let connection = db::conn(database)?;
    if db::exists(
        &connection,
        "SELECT 1 FROM metadata WHERE key = ?",
        (LEGACY_MIGRATION_KEY,),
    )
    .await?
    {
        return Ok(());
    }

    let legacy_path = codex_home.join("pingu-frontend.json");
    if legacy_path.exists() {
        let text = fs::read_to_string(&legacy_path)
            .map_err(|error| format!("Could not read {}: {error}", legacy_path.display()))?;
        let store = parse_legacy_store(&text)
            .map_err(|error| format!("Could not parse {}: {error}", legacy_path.display()))?;
        write_store(database, &store).await?;
    }

    db::exec(
        &connection,
        "INSERT OR REPLACE INTO metadata(key, value) VALUES (?, ?)",
        (LEGACY_MIGRATION_KEY, "1"),
    )
    .await
}

/// The legacy file went through two shapes: an object with `projects`, and
/// before that a bare array of project paths.
fn parse_legacy_store(text: &str) -> Result<Store, JsonError> {
    if let Ok(store) = serde_json::from_str::<Store>(text) {
        return Ok(store);
    }
    let paths = serde_json::from_str::<Vec<String>>(text)?;
    Ok(Store {
        projects: paths
            .into_iter()
            .map(|path| StoredProject {
                path,
                name: None,
                pinned: false,
                archived: false,
                worktree: false,
            })
            .collect(),
        pinned_threads: Vec::new(),
        hidden_threads: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{open, read_store};

    #[test]
    fn parses_plain_path_array_from_legacy_store() {
        let store = parse_legacy_store(r#"["/tmp/one","/tmp/two"]"#).unwrap();
        assert_eq!(store.projects.len(), 2);
        assert_eq!(store.projects[0].path, "/tmp/one");
        assert!(store.pinned_threads.is_empty());
    }

    #[tokio::test]
    async fn stored_worktrees_pingex_did_not_make_become_adopted() {
        let directory = tempfile::tempdir().unwrap();
        let database = crate::storage::open(directory.path()).await.unwrap();
        let connection = db::conn(&database).unwrap();
        connection
            .execute("ALTER TABLE review_checkouts DROP COLUMN adopted", ())
            .await
            .unwrap();
        for (number, step, branch) in [
            (1, "worktree", "pr/1"),
            (2, "worktree", "feat/mine"),
            (3, "review_checkout", ""),
            (4, "worktree", "pr/4-local"),
        ] {
            connection
                .execute(
                    "INSERT INTO review_checkouts(repo_key, pr_number, step, path, git_branch, updated_at)
                     VALUES ('/repo', ?, ?, '/wt', NULLIF(?, ''), 0)",
                    turso::params![number, step, branch],
                )
                .await
                .unwrap();
        }

        initialize(&database, directory.path()).await.unwrap();

        let adopted: Vec<(i64, bool)> = crate::storage::read_checkouts(&database, "/repo")
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.pr_number, row.adopted))
            .collect();
        assert_eq!(adopted, [(1, false), (2, true), (3, false), (4, false)]);
    }

    #[tokio::test]
    async fn migrates_legacy_json_once_without_removing_it() {
        let directory = tempfile::tempdir().unwrap();
        let legacy_path = directory.path().join("pingu-frontend.json");
        fs::write(
            &legacy_path,
            r#"{
                "projects": [{"path": "/tmp/legacy", "name": "Legacy", "pinned": true}],
                "pinnedThreads": ["thread-legacy"]
            }"#,
        )
        .unwrap();

        let database = open(directory.path()).await.unwrap();
        let store = read_store(&database).await.unwrap();
        assert_eq!(store.projects[0].path, "/tmp/legacy");
        assert_eq!(store.pinned_threads, vec!["thread-legacy"]);
        assert!(legacy_path.exists());

        fs::write(&legacy_path, r#"["/tmp/should-not-import"]"#).unwrap();
        drop(database);
        let reopened = open(directory.path()).await.unwrap();
        assert_eq!(read_store(&reopened).await.unwrap(), store);
    }
}
