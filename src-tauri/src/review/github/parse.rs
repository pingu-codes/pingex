//! Mapping `gh` JSON onto the provider-neutral wire types.
//!
//! Nothing here touches the network or the filesystem, so all of it is unit
//! tested against fixture JSON. Diff bodies are handed to `review::diff`.

use serde_json::Value;

use crate::review::diff::parse_patch;
use crate::review::types::{ChecksSummary, PrComment, PrCommit, PrFile, PrReview, PrSummary};

/// Upper bound on changed files fetched for one PR so a huge diff cannot stall
/// the UI; the frontend shows a "truncated" note when this bites.
pub(crate) const MAX_FILES: usize = 300;

/// A string field as an owned `String`, empty when absent — the shape most of
/// the `gh` mappings below want.
pub(crate) fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Author login for a `gh` object shaped `{ "author": { "login": "x" } }` or a
/// flat `{ "login": "x" }` / `{ "user": { "login": "x" } }`.
fn author_login(value: &Value) -> String {
    for key in ["author", "user"] {
        if let Some(login) = value
            .get(key)
            .and_then(|nested| nested.get("login"))
            .and_then(Value::as_str)
        {
            return login.to_string();
        }
    }
    value
        .get("login")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// Map `gh pr list --json ...` output to summaries.
pub(crate) fn parse_pr_list(json: &Value) -> Vec<PrSummary> {
    json.as_array()
        .map(|items| items.iter().map(parse_pr_summary).collect())
        .unwrap_or_default()
}

/// `owner/name` from `gh pr view`'s head repository fields, which it reports
/// separately. `None` when the list read lacks them or the fork was deleted.
fn head_repo(value: &Value) -> Option<String> {
    let name = value.pointer("/headRepository/name")?.as_str()?;
    let owner = value.pointer("/headRepositoryOwner/login")?.as_str()?;
    (!name.is_empty() && !owner.is_empty()).then(|| format!("{owner}/{name}"))
}

fn parse_pr_summary(value: &Value) -> PrSummary {
    PrSummary {
        number: value.get("number").and_then(Value::as_i64).unwrap_or(0),
        title: str_field(value, "title"),
        author: author_login(value),
        state: str_field(value, "state"),
        is_draft: value
            .get("isDraft")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        base_ref: str_field(value, "baseRefName"),
        head_ref: str_field(value, "headRefName"),
        updated_at: str_field(value, "updatedAt"),
        url: str_field(value, "url"),
        head_repo: head_repo(value),
        maintainer_can_modify: value
            .get("maintainerCanModify")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

/// Roll up `statusCheckRollup` nodes into passing/failing/pending counts.
fn parse_checks(value: &Value) -> Option<ChecksSummary> {
    let nodes = value.get("statusCheckRollup").and_then(Value::as_array)?;
    let mut summary = ChecksSummary {
        total: nodes.len() as i64,
        ..ChecksSummary::default()
    };
    for node in nodes {
        // CheckRun uses `status`/`conclusion`; StatusContext uses `state`.
        let status = str_field(node, "status").to_uppercase();
        let conclusion = str_field(node, "conclusion").to_uppercase();
        let state = str_field(node, "state").to_uppercase();
        let outcome = if !conclusion.is_empty() {
            conclusion
        } else if !state.is_empty() {
            state
        } else {
            status.clone()
        };
        match outcome.as_str() {
            "SUCCESS" | "NEUTRAL" | "SKIPPED" => summary.passing += 1,
            "FAILURE" | "ERROR" | "CANCELLED" | "TIMED_OUT" | "ACTION_REQUIRED" => {
                summary.failing += 1
            }
            _ => summary.pending += 1,
        }
    }
    Some(summary)
}

/// Map `gh pr view --json ...` output to the metadata half of a `PrDetail`.
/// Returns the summary, body, head sha, commits, checks, conversation
/// comments and submitted reviews (inline comments come from a separate
/// GraphQL call).
pub(crate) struct PrView {
    pub(crate) summary: PrSummary,
    pub(crate) body: String,
    pub(crate) head_sha: String,
    pub(crate) base_sha: String,
    pub(crate) commits: Vec<PrCommit>,
    pub(crate) checks: Option<ChecksSummary>,
    pub(crate) conversation: Vec<PrComment>,
    pub(crate) reviews: Vec<PrReview>,
    pub(crate) review_decision: Option<String>,
    pub(crate) review_requests: Vec<String>,
}

/// `gh pr view`'s `reviewRequests`: a user by login, a team by slug. gh may
/// name a team `org/slug`; the inbox names it by the slug alone, and so does
/// this.
fn review_requests(json: &Value) -> Vec<String> {
    json.get("reviewRequests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|request| {
            let login = request.get("login").and_then(Value::as_str);
            let slug = request
                .get("slug")
                .and_then(Value::as_str)
                .map(|slug| slug.rsplit('/').next().unwrap_or(slug));
            login.or(slug).filter(|name| !name.is_empty())
        })
        .map(str::to_string)
        .collect()
}

/// A conversation comment's REST id. `gh` gives the GraphQL node id, so the
/// number comes from the comment's URL (`...#issuecomment-<id>`).
fn conversation_comment_id(comment: &Value) -> i64 {
    comment
        .get("id")
        .and_then(Value::as_i64)
        .or_else(|| {
            let url = comment.get("url").and_then(Value::as_str)?;
            url.rsplit_once("#issuecomment-")?.1.parse().ok()
        })
        .unwrap_or(0)
}

pub(crate) fn parse_pr_view(json: &Value) -> PrView {
    let commits = json
        .get("commits")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|commit| {
                    let oid = str_field(commit, "oid");
                    let author = commit
                        .get("authors")
                        .and_then(Value::as_array)
                        .and_then(|authors| authors.first())
                        .map(|a| {
                            let login = a.get("login").and_then(Value::as_str).unwrap_or("");
                            if login.is_empty() {
                                a.get("name").and_then(Value::as_str).unwrap_or("")
                            } else {
                                login
                            }
                        })
                        .unwrap_or("")
                        .to_string();
                    PrCommit {
                        short_oid: oid.chars().take(7).collect(),
                        oid,
                        headline: str_field(commit, "messageHeadline"),
                        author,
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let conversation = json
        .get("comments")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|comment| PrComment {
                    id: conversation_comment_id(comment),
                    author: author_login(comment),
                    body: str_field(comment, "body"),
                    created_at: str_field(comment, "createdAt"),
                    ..PrComment::default()
                })
                .collect()
        })
        .unwrap_or_default();

    let reviews = json
        .get("reviews")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|review| PrReview {
                    id: str_field(review, "id"),
                    author: author_login(review),
                    state: str_field(review, "state"),
                    body: str_field(review, "body"),
                    submitted_at: str_field(review, "submittedAt"),
                })
                // The viewer's draft review has its own flow and no submit time.
                .filter(|review| review.state != "PENDING")
                .collect()
        })
        .unwrap_or_default();

    PrView {
        summary: parse_pr_summary(json),
        body: str_field(json, "body"),
        head_sha: str_field(json, "headRefOid"),
        base_sha: str_field(json, "baseRefOid"),
        commits,
        checks: parse_checks(json),
        conversation,
        reviews,
        // gh prints an empty string when there is no decision.
        review_decision: Some(str_field(json, "reviewDecision")).filter(|value| !value.is_empty()),
        review_requests: review_requests(json),
    }
}

/// Parse a GitHub files-API array into `PrFile`s, parsing each `patch` into
/// hunks with stable line anchors.
pub(crate) fn parse_files(json: &Value) -> (Vec<PrFile>, bool) {
    let Some(items) = json.as_array() else {
        return (Vec::new(), false);
    };
    let truncated = items.len() > MAX_FILES;
    let files = items
        .iter()
        .take(MAX_FILES)
        .map(|file| {
            let patch = file
                .get("patch")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            // GitHub omits `patch` for binary or very large files.
            let patch_truncated = patch.is_empty();
            let status = match str_field(file, "status").as_str() {
                "added" => "added",
                "removed" => "removed",
                "renamed" => "renamed",
                _ => "modified",
            }
            .to_string();
            PrFile {
                path: str_field(file, "filename"),
                old_path: file
                    .get("previous_filename")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                status,
                additions: file.get("additions").and_then(Value::as_i64).unwrap_or(0),
                deletions: file.get("deletions").and_then(Value::as_i64).unwrap_or(0),
                hunks: parse_patch(&patch),
                patch,
                patch_truncated,
                blob_sha: file
                    .get("sha")
                    .and_then(Value::as_str)
                    .filter(|sha| !sha.is_empty())
                    .map(str::to_string),
            }
        })
        .collect();
    (files, truncated)
}

/// Parse the GraphQL `reviewThreads` response into flattened inline comments,
/// each tagged with its thread node id and resolved state.
pub(crate) fn parse_review_threads(json: &Value) -> Vec<PrComment> {
    let nodes = json
        .pointer("/data/repository/pullRequest/reviewThreads/nodes")
        .and_then(Value::as_array);
    let Some(nodes) = nodes else {
        return Vec::new();
    };
    let mut comments = Vec::new();
    for thread in nodes {
        let thread_id = thread.get("id").and_then(Value::as_str).map(str::to_string);
        let is_resolved = thread
            .get("isResolved")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let side = thread
            .get("diffSide")
            .and_then(Value::as_str)
            .unwrap_or("RIGHT")
            .to_string();
        let outdated = thread
            .get("isOutdated")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let int = |value: &Value, key: &str| value.get(key).and_then(Value::as_i64);
        let start_line = int(thread, "startLine");
        let original_start_line = int(thread, "originalStartLine");
        let Some(thread_comments) = thread
            .get("comments")
            .and_then(|c| c.get("nodes"))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for comment in thread_comments {
            comments.push(PrComment {
                id: comment
                    .get("databaseId")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                author: author_login(comment),
                body: str_field(comment, "body"),
                created_at: str_field(comment, "createdAt"),
                path: comment
                    .get("path")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                line: int(comment, "line").or_else(|| int(comment, "originalLine")),
                start_line,
                original_line: int(comment, "originalLine").or_else(|| int(thread, "originalLine")),
                original_start_line,
                diff_hunk: comment
                    .get("diffHunk")
                    .and_then(Value::as_str)
                    .and_then(|hunk| parse_patch(hunk).pop()),
                outdated,
                side: Some(side.clone()),
                thread_id: thread_id.clone(),
                is_resolved,
                review_id: comment
                    .pointer("/pullRequestReview/id")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            });
        }
    }
    comments
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pr_view_names_its_head_repository_and_a_deleted_fork_has_none() {
        let fork = serde_json::json!({
            "headRepository": {"id": "R_1", "name": "desk"},
            "headRepositoryOwner": {"id": "U_1", "login": "jo-r"},
            "maintainerCanModify": true,
        });
        let summary = parse_pr_summary(&fork);
        assert_eq!(summary.head_repo.as_deref(), Some("jo-r/desk"));
        assert!(summary.maintainer_can_modify);

        let deleted = serde_json::json!({"headRepository": null, "headRepositoryOwner": null});
        let summary = parse_pr_summary(&deleted);
        assert_eq!(summary.head_repo, None);
        assert!(!summary.maintainer_can_modify);
    }

    #[test]
    fn parses_pr_list_summaries() {
        let json = json!([
            {
                "number": 42,
                "title": "Add review view",
                "author": {"login": "octocat"},
                "state": "OPEN",
                "isDraft": false,
                "baseRefName": "main",
                "headRefName": "feature/review",
                "updatedAt": "2026-07-20T10:00:00Z",
                "url": "https://github.com/o/r/pull/42"
            }
        ]);
        let prs = parse_pr_list(&json);
        assert_eq!(prs.len(), 1);
        assert_eq!(prs[0].number, 42);
        assert_eq!(prs[0].author, "octocat");
        assert_eq!(prs[0].base_ref, "main");
        assert_eq!(prs[0].head_ref, "feature/review");
        assert!(!prs[0].is_draft);
    }
    #[test]
    fn parses_pr_view_metadata_commits_and_checks() {
        let json = json!({
            "number": 7,
            "title": "Fix bug",
            "author": {"login": "dev"},
            "state": "OPEN",
            "isDraft": true,
            "baseRefName": "main",
            "headRefName": "fix",
            "updatedAt": "2026-07-21T09:00:00Z",
            "url": "https://github.com/o/r/pull/7",
            "body": "Closes #1",
            "headRefOid": "abcdef1234567890",
            "baseRefOid": "1234567890abcdef",
            "commits": [
                {"oid": "abcdef1234567890", "messageHeadline": "Fix the bug",
                 "authors": [{"login": "dev", "name": "Dev"}]}
            ],
            "comments": [
                {"id": "IC_kwDOAbc123", "author": {"login": "rev"}, "body": "LGTM overall",
                 "createdAt": "2026-07-21T09:30:00Z",
                 "url": "https://github.com/o/r/pull/7#issuecomment-2471"}
            ],
            "statusCheckRollup": [
                {"__typename": "CheckRun", "status": "COMPLETED", "conclusion": "SUCCESS"},
                {"__typename": "CheckRun", "status": "COMPLETED", "conclusion": "FAILURE"},
                {"__typename": "CheckRun", "status": "IN_PROGRESS", "conclusion": ""}
            ]
        });
        let view = parse_pr_view(&json);
        assert_eq!(view.summary.number, 7);
        assert!(view.summary.is_draft);
        assert_eq!(view.head_sha, "abcdef1234567890");
        assert_eq!(view.body, "Closes #1");
        assert_eq!(view.commits.len(), 1);
        assert_eq!(view.commits[0].short_oid, "abcdef1");
        assert_eq!(view.commits[0].author, "dev");
        assert_eq!(view.conversation.len(), 1);
        assert_eq!(view.conversation[0].author, "rev");
        // gh gives a node id; the REST id that edits and deletes need is in the URL.
        assert_eq!(view.conversation[0].id, 2471);
        assert_eq!(view.base_sha, "1234567890abcdef");
        let checks = view.checks.expect("checks");
        assert_eq!(checks.total, 3);
        assert_eq!(checks.passing, 1);
        assert_eq!(checks.failing, 1);
        assert_eq!(checks.pending, 1);
    }
    #[test]
    fn parses_files_with_patch_into_hunks_and_anchors() {
        let json = json!([
            {
                "filename": "src/main.rs",
                "status": "modified",
                "additions": 2,
                "deletions": 1,
                "patch": "@@ -10,3 +10,4 @@ fn main() {\n ctx\n-old line\n+new line\n+added line"
            },
            {
                "filename": "image.png",
                "status": "added",
                "additions": 0,
                "deletions": 0
            }
        ]);
        let (files, truncated) = parse_files(&json);
        assert!(!truncated);
        assert_eq!(files.len(), 2);
        let main = &files[0];
        assert_eq!(main.path, "src/main.rs");
        assert_eq!(main.status, "modified");
        assert_eq!(main.hunks.len(), 1);
        let hunk = &main.hunks[0];
        assert_eq!(hunk.old_start, 10);
        assert_eq!(hunk.new_start, 10);
        // context, del, add, add
        assert_eq!(hunk.lines.len(), 4);
        assert_eq!(hunk.lines[0].kind, "context");
        assert_eq!(hunk.lines[0].old_line, Some(10));
        assert_eq!(hunk.lines[0].new_line, Some(10));
        assert_eq!(hunk.lines[1].kind, "del");
        assert_eq!(hunk.lines[1].old_line, Some(11));
        assert_eq!(hunk.lines[1].new_line, None);
        assert_eq!(hunk.lines[2].kind, "add");
        assert_eq!(hunk.lines[2].new_line, Some(11));
        assert_eq!(hunk.lines[3].kind, "add");
        assert_eq!(hunk.lines[3].new_line, Some(12));
        // Binary/omitted patch is flagged.
        assert!(files[1].patch_truncated);
        assert!(files[1].hunks.is_empty());
    }
    #[test]
    fn parses_review_threads_with_resolution() {
        let json = json!({
            "data": {"repository": {"pullRequest": {"reviewThreads": {"nodes": [
                {
                    "id": "THREAD_1",
                    "isResolved": true,
                    "diffSide": "LEFT",
                    "comments": {"nodes": [
                        {"databaseId": 1, "body": "nit", "createdAt": "t1",
                         "path": "a.rs", "line": 5,
                         "author": {"login": "rev"}, "pullRequestReview": {"id": "PRR_a"}},
                        {"databaseId": 2, "body": "fixed", "createdAt": "t2",
                         "path": "a.rs", "line": 5,
                         "author": {"login": "dev"}}
                    ]}
                }
            ]}}}}
        });
        let comments = parse_review_threads(&json);
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].thread_id.as_deref(), Some("THREAD_1"));
        assert!(comments[0].is_resolved);
        assert_eq!(comments[1].id, 2);
        assert_eq!(comments[1].path.as_deref(), Some("a.rs"));
        assert_eq!(comments[1].line, Some(5));
        // The side is the thread's, which GitHub only gives on the thread.
        assert_eq!(comments[1].side.as_deref(), Some("LEFT"));
        // Each comment names the review it was posted in, so the
        // conversation can nest a thread under its review.
        assert_eq!(comments[0].review_id.as_deref(), Some("PRR_a"));
        assert_eq!(comments[1].review_id, None);
    }
    #[test]
    fn parses_recorded_review_threads_with_their_anchor_context() {
        // Recorded from a public PR with REVIEW_THREADS_QUERY; names, ids and URLs replaced.
        let text = include_str!("../../../../tests/fixtures/github/review_threads.json");
        let json: Value = serde_json::from_str(text).expect("fixture parses");
        let comments = parse_review_threads(&json);
        assert_eq!(comments.len(), 10);

        // Outdated single-line thread: no head line, so `line` falls back to
        // the original, and the hunk ends on the commented line.
        let outdated = &comments[0];
        assert!(outdated.outdated);
        assert_eq!(outdated.line, Some(127));
        assert_eq!(outdated.original_line, Some(127));
        assert_eq!(outdated.start_line, None);
        let hunk = outdated.diff_hunk.as_ref().expect("hunk");
        assert!(hunk.header.starts_with("@@ "));
        let last = hunk.lines.last().expect("lines");
        assert_eq!(last.new_line, Some(127));
        assert!(last.content.ends_with("opt_diag_name(cx) {"));

        // Live multi-line thread: the head range differs from the original
        // one the hunk is numbered against.
        let live = &comments[2];
        assert!(!live.outdated);
        assert_eq!((live.start_line, live.line), (Some(133), Some(137)));
        assert_eq!(
            (live.original_start_line, live.original_line),
            (Some(137), Some(141))
        );
        assert!(live.diff_hunk.is_some());
        // Replies carry the thread's anchor too.
        assert_eq!(comments[3].start_line, Some(133));
        assert!(comments[3].diff_hunk.is_some());
    }
    #[test]
    fn parses_a_recorded_pr_view_with_its_state_decision_and_requests() {
        // Shaped like `gh pr view --json PR_VIEW_FIELDS`; names, ids and URLs made up.
        let text = include_str!("../../../../tests/fixtures/github/pr_view.json");
        let json: Value = serde_json::from_str(text).expect("fixture parses");
        let view = parse_pr_view(&json);
        assert_eq!(view.summary.number, 412);
        assert_eq!(view.summary.state, "OPEN");
        assert_eq!(view.summary.head_repo.as_deref(), Some("pingex/desk"));
        assert_eq!(view.review_decision.as_deref(), Some("CHANGES_REQUESTED"));
        // A team is named by its slug alone, as the inbox names it.
        assert_eq!(view.review_requests, ["pingu-codes", "core"]);
        assert_eq!(view.conversation[0].id, 2519000001);
        assert_eq!(view.reviews[0].state, "CHANGES_REQUESTED");
        let checks = view.checks.expect("checks");
        assert_eq!((checks.passing, checks.failing, checks.pending), (2, 1, 0));

        let merged = parse_pr_view(&json!({"state": "MERGED", "reviewDecision": ""}));
        assert_eq!(merged.summary.state, "MERGED");
        assert_eq!(merged.review_decision, None);
        assert!(merged.review_requests.is_empty());
    }

    #[test]
    fn parses_submitted_reviews_and_leaves_out_the_pending_one() {
        let json = json!({
            "number": 7,
            "reviews": [
                {"id": "PRR_1", "author": {"login": "rev"}, "state": "APPROVED",
                 "body": "", "submittedAt": "2026-07-21T09:30:00Z"},
                {"id": "PRR_2", "author": {"login": "lead"}, "state": "CHANGES_REQUESTED",
                 "body": "Needs a test", "submittedAt": "2026-07-21T10:00:00Z"},
                {"id": "PRR_3", "author": {"login": "me"}, "state": "PENDING",
                 "body": "", "submittedAt": null}
            ]
        });
        let view = parse_pr_view(&json);
        assert_eq!(view.reviews.len(), 2);
        assert_eq!(view.reviews[0].id, "PRR_1");
        assert_eq!(view.reviews[0].author, "rev");
        assert_eq!(view.reviews[0].state, "APPROVED");
        assert_eq!(view.reviews[1].body, "Needs a test");
        assert_eq!(view.reviews[1].submitted_at, "2026-07-21T10:00:00Z");
        // A PR read from an older payload with no `reviews` has none.
        assert!(parse_pr_view(&json!({"number": 8})).reviews.is_empty());
    }
}
