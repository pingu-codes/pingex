//! The frontend database: everything Pingex persists itself, as opposed to what
//! it reads back from the Codex app-server.
//!
//! One SQLite file per Codex home (`<codex_home>/pingex.db`), so
//! switching homes switches the whole local dataset. Submodules are split by
//! table group; each owns its stored types and the queries over them, and all
//! of them are re-exported here so callers keep saying `storage::read_store(..)`
//! without caring which file it lives in.

use crate::util::host::Host;
use std::fs;
use std::path::{Path, PathBuf};
use turso::{Builder, Database};

pub(crate) mod db;

mod account;
mod branches;
mod harness;
pub(crate) use harness::set_harness_permission_mode;
mod goals;
mod items;
mod profile_import;
pub(crate) mod profiles;
mod project_expansion;
mod projects;
pub(crate) use profile_import::{open_profile_root, open_profile_root_at, profile_root_path_in};
pub(crate) mod native_side_questions;
mod questions;
mod repository_settings;
mod review;
mod review_agent;
mod review_checkouts;
mod review_repositories;
mod review_restacks;
mod review_seen;
mod review_viewed;
mod schema;
mod search;
mod sections;
mod server_projects;
mod sidebar_layout;
mod sources;
mod stack_worktrees;
mod thread_snapshots;
mod thread_start_trees;
mod threads;
mod turn_settings;
mod turn_usage;
mod workspaces;

pub(crate) use account::{read_account_cache, write_account_cache};
pub use branches::{
    add_thread_branch, delete_thread_branch, read_thread_branches, set_branch_edit_turn,
    ThreadBranch,
};
pub(crate) use branches::{branch_descendants, branch_group_for_turn};
pub(crate) use goals::{read_goal_events, record_goal_change, GoalEvent, GoalPlacement};
pub(crate) use harness::{
    delete_harness_thread, read_harness_threads, record_harness_thread, rename_harness_thread,
    set_harness_thread_archived, set_native_session_id, thread_harness, touch_harness_thread,
    HarnessThread,
};
pub(crate) use items::{
    copy_thread_items, delete_thread_items, has_thread_items, mark_turn_complete,
    read_complete_turns, read_running_turns, read_thread_items, record_thread_item,
    record_turn_start, retain_thread_turns, JournaledItem,
};
pub(crate) use project_expansion::{read_project_expansion, set_project_expanded};
pub(crate) use projects::{read_store, update_store, Store, StoredProject};
// Callers go through `update_store`, which holds the lock across the read.
#[cfg(test)]
pub(crate) use projects::write_store;
pub use projects::{read_temp_worktrees, record_temp_worktree, remove_temp_worktree};
pub(crate) use questions::{
    add_pending_user_input, add_user_input_answer, list_threads_with_unanswered_user_inputs,
    read_user_input_answers, UserInputAnswer,
};
pub use questions::{
    add_side_question, delete_side_question, read_side_questions, SideQuestion, SideQuestionKind,
};
pub(crate) use repository_settings::{
    read_repository_account, read_repository_settings, write_repository_account,
    write_repository_settings, PrSource, RepositorySettings,
};
pub(crate) use review::{
    delete_review_draft, read_inbox_snapshot, read_inbox_snapshot_any_case, read_review_draft,
    write_inbox_snapshot, write_review_draft,
};
pub(crate) use review_agent::{
    active_agent_reviews, claim_agent_reviews, delete_review_rule, finish_agent_review,
    insert_agent_review, insert_review_rule, list_agent_reviews, read_agent_review, read_finding,
    read_findings, read_review_rules, read_run_findings, set_agent_review_thread,
    set_finding_state, update_review_rule, write_findings,
};
pub(crate) use review_checkouts::{
    adopt_checkout, delete_checkout, delete_checkouts_at, delete_pr_link, mark_checkout_closed,
    mark_checkout_open, mark_checkout_setup_done, mark_pr_links_closed, move_pr_link,
    read_checkout, read_checkout_at_path, read_checkouts, read_pr_link, read_pr_links,
    set_pr_link_mine, update_checkout_head, write_checkout, write_pr_link, PrLink, StoredCheckout,
};
pub(crate) use review_repositories::{
    add_prs_only_repository, prs_only_repositories, remove_prs_only_repository,
};
pub(crate) use review_restacks::{delete_restack, read_restack, write_restack};
pub(crate) use review_seen::{
    append_feed, mark_prs_seen, mute_pr, read_feed, read_seen_prs, SeenPr,
};
pub(crate) use review_viewed::{mark_viewed_files, read_viewed_files, unmark_viewed_files};
pub(crate) use search::{
    delete_thread_search, rename_thread_search, search_thread_index, set_thread_search_archived,
    thread_ids_with_message_match, upsert_thread_search, MessageScope, StoredThreadSearch,
};
pub(crate) use sections::{
    read_thread_sections, replace_thread_sections, set_thread_section, thread_sections_supported,
    StoredThreadSection,
};
pub(crate) use server_projects::{
    read_project_recency, read_server_projects, remove_server_project, replace_server_projects,
    write_project_recency,
};
pub(crate) use sidebar_layout::{
    create_sidebar_folder, delete_sidebar_folder, forget_sidebar_scope, is_folder_or_descendant,
    place_sidebar_item, read_sidebar_layout, rename_sidebar_folder, reset_sidebar_order,
    set_sidebar_folder_expanded, SiblingRef, SidebarLayout,
};
pub(crate) use sources::{
    delete_project_source, insert_project_source, read_all_project_instructions,
    read_all_project_sources, read_instructions_for_cwd, read_project_sources, read_source,
    replace_source_lines, search_index_lines, set_source_status, write_project_instructions,
    IndexedLine, StoredProjectSource,
};
pub(crate) use stack_worktrees::{
    delete_stack_worktree, prune_stack_worktrees, read_worktree_purpose, read_worktree_purposes,
    write_stack_worktree,
};
pub(crate) use thread_snapshots::{delete_tip_snapshots, read_tip_snapshot};
pub(crate) use thread_start_trees::{
    delete_start_trees, read_start_tree, read_start_trees, write_start_tree, StartTree,
};
pub(crate) use threads::{
    delete_thread_summary, invalidate_thread_detail, read_hidden_thread_ids,
    read_legacy_agent_threads, read_thread_cwd, read_thread_detail, read_thread_name_source,
    read_thread_summaries, rename_thread_summary, replace_thread_summaries,
    search_thread_summaries, thread_updated_at, write_thread_detail, write_thread_name_source,
    StoredThreadSummary,
};
pub(crate) use turn_settings::{
    copy_turn_settings, delete_turn_settings, read_turn_settings, record_turn_settings,
    retain_turn_settings, TurnSettings,
};
pub(crate) use turn_usage::{
    read_latest_turn_usage, read_turn_usage, read_usage_breakdown, read_usage_totals,
    record_turn_usage, CategoryTokens, TurnUsageRow, UsageScope, UsageTokens, OPENING_TURN_ID,
};
pub(crate) use workspaces::{
    assign_thread_workspace, create_workspace, read_all_workspace_members, read_workspace_members,
    read_workspaces, unassign_thread_workspace, update_workspace, workspace_for_thread,
    workspace_thread_map, StoredWorkspace, StoredWorkspaceMember,
};

pub(crate) fn database_path(codex_home: &Path) -> PathBuf {
    codex_home.join("pingex.db")
}

/// Where the database for a home on `host` lives, as a local path. A native
/// home keeps it inside the home; a WSL home's database stays on this side,
/// because SQLite over the `\\wsl.localhost` share (9P) locks badly and
/// crawls. The path encodes the distribution and the home so two WSL homes
/// never share a file.
pub(crate) fn database_path_on(host: &Host, codex_home: &str) -> PathBuf {
    match host {
        Host::Native => database_path(Path::new(codex_home)),
        Host::Wsl { distro } => dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("pingex")
            .join("hosts")
            .join("wsl")
            .join(distro)
            .join(codex_home.trim_matches('/').replace('/', "%2F"))
            .join("pingex.db"),
    }
}

fn legacy_database_path(codex_home: &Path) -> PathBuf {
    codex_home.join("pingu-frontend.db")
}

/// [`open_on`] for a native home.
pub async fn open(codex_home: &Path) -> Result<Database, String> {
    open_on(&Host::Native, &codex_home.to_string_lossy()).await
}

/// Open (creating if needed) the database for `codex_home` on `host`,
/// bringing its schema up to date and importing the pre-SQLite JSON store on
/// first run. `codex_home` is a host path; the home folder itself is created
/// through the host's local view.
pub async fn open_on(host: &Host, codex_home: &str) -> Result<Database, String> {
    let local_home = host.to_local(codex_home);
    fs::create_dir_all(&local_home)
        .map_err(|error| format!("Could not create CODEX_HOME: {error}"))?;
    let path = database_path_on(host, codex_home);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("Could not create the database directory: {error}"))?;
    }
    // A database copy is intentionally source-preserving. Pingu Codex should
    // be closed for its final changes to be flushed before first opening Pingex.
    crate::util::migration::copy_file_if_missing(&legacy_database_path(&local_home), &path)?;
    let codex_home = local_home.as_path();
    let path = path
        .to_str()
        .ok_or_else(|| format!("Database path is not valid UTF-8: {}", path.display()))?;
    let database = Builder::new_local(path)
        .build()
        .await
        .map_err(|error| format!("Could not open Pingex database: {error}"))?;
    schema::initialize(&database, codex_home).await?;
    Ok(database)
}

/// App-owned storage for an additional Home. Opening the cache does not need
/// a running distribution or a writable harness configuration directory.
pub(crate) async fn open_profile_cache(path: &Path) -> Result<Database, String> {
    let parent = path
        .parent()
        .ok_or("Profile cache has no parent directory")?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Could not create Profile directory: {error}"))?;
    let database = Builder::new_local(path.to_str().ok_or("Invalid Profile cache path")?)
        .build()
        .await
        .map_err(db::db_error)?;
    schema::initialize(&database, parent).await?;
    Ok(database)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn copies_legacy_database_before_opening_pingex_database() {
        let directory = tempfile::tempdir().unwrap();
        let home = directory.path();
        let database = open(home).await.unwrap();
        drop(database);
        let pingex = database_path(home);
        let legacy = legacy_database_path(home);
        fs::rename(&pingex, &legacy).unwrap();

        let migrated = open(home).await.unwrap();
        drop(migrated);
        assert!(legacy.exists());
        assert!(pingex.exists());
    }
}
