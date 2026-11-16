//! Writes through `gh`: reviews and comments, and changes to the PR itself.
//!
//! Each write names its repository (`slug`, `owner/name`) instead of letting
//! `gh` infer it from the folder, so a PRs-only repository with no clone
//! works the same way. The argument lists are built by pure functions and
//! tested; running them needs a real GitHub, which tests never touch.

use serde_json::json;

use crate::review::types::{
    CommentRef, MergeMethod, MergeRequest, NewPr, PendingComment, PrEdit, ReviewSubmission,
    ReviewVerdict, Reviewer,
};

use crate::review::provider::STALE_HEAD;

use super::run::{redact_gh_error, run_gh, run_gh_with_input, Gh, WRITE_TIMEOUT};

const RESOLVE_THREAD_MUTATION: &str =
    "mutation($threadId:ID!){resolveReviewThread(input:{threadId:$threadId}){thread{id isResolved}}}";
const UNRESOLVE_THREAD_MUTATION: &str =
    "mutation($threadId:ID!){unresolveReviewThread(input:{threadId:$threadId}){thread{id isResolved}}}";
const EDIT_REVIEW_BODY_MUTATION: &str = "mutation($review:ID!,$body:String!){updatePullRequestReview(input:{pullRequestReviewId:$review,body:$body}){pullRequestReview{id}}}";

fn review_event(verdict: ReviewVerdict) -> &'static str {
    match verdict {
        ReviewVerdict::Approve => "APPROVE",
        ReviewVerdict::RequestChanges => "REQUEST_CHANGES",
        ReviewVerdict::Comment => "COMMENT",
    }
}

const REPLY_IN_REVIEW_MUTATION: &str = "mutation($review:ID!,$thread:ID!,$body:String!){addPullRequestReviewThreadReply(input:{pullRequestReviewId:$review,pullRequestReviewThreadId:$thread,body:$body}){comment{id}}}";

/// The JSON body for `POST pulls/<n>/reviews`. `commit_id` pins the review
/// and its inline comments to the head the reviewer actually read; without
/// it GitHub anchors them to whatever the head is at submit time, so a push
/// in between moves comments onto lines the reviewer never saw.
///
/// With `pending`, the body has no `event`, so GitHub keeps the review
/// pending: replies are added to it before it is submitted.
fn review_payload(review: &ReviewSubmission, pending: bool) -> serde_json::Value {
    let mut payload = json!({
        "body": review.body,
        "comments": review.comments
            .iter()
            .map(|comment: &PendingComment| {
                let mut entry = json!({
                    "path": comment.path,
                    "line": comment.line,
                    "side": comment.side.clone().unwrap_or_else(|| "RIGHT".to_string()),
                    "body": comment.body,
                });
                if let Some(start_line) = comment.start_line {
                    entry["start_line"] = json!(start_line);
                    entry["start_side"] = json!(comment
                        .start_side
                        .clone()
                        .or_else(|| comment.side.clone())
                        .unwrap_or_else(|| "RIGHT".to_string()));
                }
                entry
            })
            .collect::<Vec<_>>(),
    });
    if !pending {
        payload["event"] = json!(review_event(review.verdict));
    }
    if let Some(commit_id) = &review.commit_id {
        payload["commit_id"] = json!(commit_id);
    }
    payload
}

/// The body that submits a pending review.
fn submit_event_payload(review: &ReviewSubmission) -> serde_json::Value {
    json!({ "event": review_event(review.verdict), "body": review.body })
}

/// `gh api graphql` arguments adding one reply to pending review `review_node`.
fn reply_in_review_args(review_node: &str, thread_id: &str, body: &str) -> Vec<String> {
    strings(&[
        "api",
        "graphql",
        "-f",
        &format!("query={REPLY_IN_REVIEW_MUTATION}"),
        "-f",
        &format!("review={review_node}"),
        "-f",
        &format!("thread={thread_id}"),
        "-f",
        &format!("body={body}"),
    ])
}

/// Run a write and turn a refusal into a redacted message.
fn write(gh: &Gh<'_>, args: &[String], failed: &str) -> Result<String, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_gh(gh, &args, WRITE_TIMEOUT)?;
    if !output.ok {
        return Err(redact_gh_error(failed, &output));
    }
    Ok(output.stdout)
}

/// A git branch name handed to `gh`. One starting with `-` would read as an
/// option, so it is refused.
fn require_branch(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.starts_with('-') {
        return Err("That is not a git branch name".to_string());
    }
    Ok(name)
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| (*arg).to_string()).collect()
}

pub(crate) fn submit_review(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
    review: &ReviewSubmission,
) -> Result<(), String> {
    if let Some(commit_id) = &review.commit_id {
        crate::git::objects::require_sha(commit_id)?;
    }
    // Always the REST reviews endpoint, even for a bare approval: it is the
    // one path that takes `commit_id`. The JSON goes through stdin
    // (`--input -`) since nested `comments` cannot be `-f` fields.
    let endpoint = format!("repos/{slug}/pulls/{number}/reviews");
    if review.replies.is_empty() {
        let body = review_payload(review, false).to_string();
        let output = run_gh_with_input(gh, &endpoint, &body)?;
        if !output.ok {
            return Err(redact_gh_error("Could not submit the review", &output));
        }
        return Ok(());
    }
    // Replies to existing threads cannot ride in the REST body. Open the
    // review pending, attach each reply to it, then submit it; a failure
    // part way deletes the pending review so nothing half-posts.
    let body = review_payload(review, true).to_string();
    let output = run_gh_with_input(gh, &endpoint, &body)?;
    if !output.ok {
        return Err(redact_gh_error("Could not submit the review", &output));
    }
    let created: serde_json::Value = serde_json::from_str(&output.stdout)
        .map_err(|_| "GitHub did not say which review it opened".to_string())?;
    let (Some(id), Some(node)) = (
        created.get("id").and_then(serde_json::Value::as_i64),
        created.get("node_id").and_then(serde_json::Value::as_str),
    ) else {
        return Err("GitHub did not say which review it opened".to_string());
    };
    let finish = || -> Result<(), String> {
        for reply in &review.replies {
            let args = reply_in_review_args(node, &reply.thread_id, &reply.body);
            write(gh, &args, "Could not add a reply to the review")?;
        }
        let events = format!("{endpoint}/{id}/events");
        let output = run_gh_with_input(gh, &events, &submit_event_payload(review).to_string())?;
        if !output.ok {
            return Err(redact_gh_error("Could not submit the review", &output));
        }
        Ok(())
    };
    finish().inspect_err(|_| {
        let discard = strings(&["api", "--method", "DELETE", &format!("{endpoint}/{id}")]);
        let _ = write(gh, &discard, "Could not discard the pending review");
    })
}

pub(crate) fn reply_to_comment(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
    comment_id: i64,
    body: &str,
) -> Result<(), String> {
    let endpoint = format!("repos/{slug}/pulls/{number}/comments/{comment_id}/replies");
    let args = strings(&[
        "api",
        "--method",
        "POST",
        &endpoint,
        "-f",
        &format!("body={body}"),
    ]);
    write(gh, &args, "Could not post the reply").map(drop)
}

/// `gh api graphql` arguments marking review thread `thread_id` resolved or
/// not.
fn thread_resolution_args(thread_id: &str, resolved: bool) -> Vec<String> {
    let mutation = if resolved {
        RESOLVE_THREAD_MUTATION
    } else {
        UNRESOLVE_THREAD_MUTATION
    };
    strings(&[
        "api",
        "graphql",
        "-f",
        &format!("query={mutation}"),
        "-f",
        &format!("threadId={thread_id}"),
    ])
}

pub(crate) fn resolve_thread(gh: &Gh<'_>, thread_id: &str) -> Result<(), String> {
    let args = thread_resolution_args(thread_id, true);
    write(gh, &args, "Could not resolve the thread").map(drop)
}

pub(crate) fn unresolve_thread(gh: &Gh<'_>, thread_id: &str) -> Result<(), String> {
    let args = thread_resolution_args(thread_id, false);
    write(gh, &args, "Could not unresolve the thread").map(drop)
}

/// `gh api graphql` arguments replacing submitted review `review_id`'s
/// summary.
fn edit_review_body_args(review_id: &str, body: &str) -> Vec<String> {
    strings(&[
        "api",
        "graphql",
        "-f",
        &format!("query={EDIT_REVIEW_BODY_MUTATION}"),
        "-f",
        &format!("review={review_id}"),
        "-f",
        &format!("body={body}"),
    ])
}

pub(crate) fn edit_review_body(gh: &Gh<'_>, review_id: &str, body: &str) -> Result<(), String> {
    let args = edit_review_body_args(review_id, body);
    write(gh, &args, "Could not edit the review").map(drop)
}

fn comment_endpoint(slug: &str, comment: CommentRef) -> String {
    match comment {
        CommentRef::Review(id) => format!("repos/{slug}/pulls/comments/{id}"),
        CommentRef::Conversation(id) => format!("repos/{slug}/issues/comments/{id}"),
    }
}

fn edit_comment_args(slug: &str, comment: CommentRef, body: &str) -> Vec<String> {
    strings(&[
        "api",
        "--method",
        "PATCH",
        &comment_endpoint(slug, comment),
        "-f",
        &format!("body={body}"),
    ])
}

pub(crate) fn edit_comment(
    gh: &Gh<'_>,
    slug: &str,
    comment: CommentRef,
    body: &str,
) -> Result<(), String> {
    let args = edit_comment_args(slug, comment, body);
    write(gh, &args, "Could not edit the comment").map(drop)
}

pub(crate) fn delete_comment(gh: &Gh<'_>, slug: &str, comment: CommentRef) -> Result<(), String> {
    let args = strings(&[
        "api",
        "--method",
        "DELETE",
        &comment_endpoint(slug, comment),
    ]);
    write(gh, &args, "Could not delete the comment").map(drop)
}

fn merge_args(slug: &str, number: i64, request: &MergeRequest) -> Result<Vec<String>, String> {
    let method = match request.method {
        MergeMethod::Merge => "--merge",
        MergeMethod::Squash => "--squash",
        MergeMethod::Rebase => "--rebase",
    };
    let mut args = strings(&["pr", "merge", &number.to_string(), "--repo", slug, method]);
    if let Some(head) = &request.head_sha {
        crate::git::objects::require_sha(head)?;
        args.push(format!("--match-head-commit={head}"));
    }
    Ok(args)
}

pub(crate) fn merge(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
    request: &MergeRequest,
) -> Result<(), String> {
    let args = merge_args(slug, number, request)?;
    write(gh, &args, "Could not merge the pull request").map(drop)
}

/// `gh pr <verb> <n> --repo <slug> <flags>`, for the writes that take
/// nothing but flags.
fn pr_verb_args(slug: &str, verb: &str, number: i64, flags: &[&str]) -> Vec<String> {
    let mut args = strings(&["pr", verb, &number.to_string(), "--repo", slug]);
    args.extend(strings(flags));
    args
}

fn pr_verb(gh: &Gh<'_>, slug: &str, verb: &str, number: i64, failed: &str) -> Result<(), String> {
    write(gh, &pr_verb_args(slug, verb, number, &[]), failed).map(drop)
}

pub(crate) fn reopen(gh: &Gh<'_>, slug: &str, number: i64) -> Result<(), String> {
    pr_verb(
        gh,
        slug,
        "reopen",
        number,
        "Could not reopen the pull request",
    )
}

/// `gh pr ready --undo`: back to draft.
pub(crate) fn convert_to_draft(gh: &Gh<'_>, slug: &str, number: i64) -> Result<(), String> {
    let args = pr_verb_args(slug, "ready", number, &["--undo"]);
    write(gh, &args, "Could not convert the pull request to a draft").map(drop)
}

/// `PUT pulls/<n>/update-branch`: merge the base into the head on GitHub.
/// GitHub refuses it (422) when the head is no longer `head_sha`, so it never
/// updates a head nobody saw. It answers 202 and does the merge later.
fn update_branch_args(slug: &str, number: i64, head_sha: &str) -> Result<Vec<String>, String> {
    crate::git::objects::require_sha(head_sha)?;
    Ok(strings(&[
        "api",
        "--method",
        "PUT",
        &format!("repos/{slug}/pulls/{number}/update-branch"),
        "-f",
        &format!("expected_head_sha={head_sha}"),
    ]))
}

pub(crate) fn update_branch(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
    head_sha: &str,
) -> Result<(), String> {
    let args = update_branch_args(slug, number, head_sha)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = run_gh(gh, &args, WRITE_TIMEOUT)?;
    if output.ok {
        return Ok(());
    }
    // GitHub: "expected head sha didn't match current head ref."
    if output.stderr.to_lowercase().contains("expected head sha") {
        return Err(STALE_HEAD.to_string());
    }
    Err(redact_gh_error("Could not update the git branch", &output))
}

/// `PATCH pulls/<n>` with the fields `edit` sets.
fn edit_pr_args(slug: &str, number: i64, edit: &PrEdit) -> Result<Vec<String>, String> {
    let mut args = strings(&[
        "api",
        "--method",
        "PATCH",
        &format!("repos/{slug}/pulls/{number}"),
    ]);
    if let Some(title) = &edit.title {
        if title.trim().is_empty() {
            return Err("A pull request needs a title".to_string());
        }
        args.extend(["-f".to_string(), format!("title={title}")]);
    }
    if let Some(body) = &edit.body {
        args.extend(["-f".to_string(), format!("body={body}")]);
    }
    if args.len() == 4 {
        return Err("Nothing to change".to_string());
    }
    Ok(args)
}

pub(crate) fn edit_pr(gh: &Gh<'_>, slug: &str, number: i64, edit: &PrEdit) -> Result<(), String> {
    let args = edit_pr_args(slug, number, edit)?;
    write(gh, &args, "Could not edit the pull request").map(drop)
}

/// `POST` (ask) or `DELETE` (stop asking) `pulls/<n>/requested_reviewers`,
/// accounts and teams in one call. `None` when there is no one to send.
fn reviewers_args(
    slug: &str,
    number: i64,
    method: &str,
    reviewers: &[Reviewer],
) -> Result<Option<Vec<String>>, String> {
    if reviewers.is_empty() {
        return Ok(None);
    }
    let mut args = strings(&[
        "api",
        "--method",
        method,
        &format!("repos/{slug}/pulls/{number}/requested_reviewers"),
    ]);
    for reviewer in reviewers {
        let login = reviewer.login.trim();
        if login.is_empty() || login.starts_with('-') || login.contains('/') {
            return Err("That is not a GitHub account or team".to_string());
        }
        let key = if reviewer.is_team {
            "team_reviewers"
        } else {
            "reviewers"
        };
        args.extend(["-f".to_string(), format!("{key}[]={login}")]);
    }
    Ok(Some(args))
}

/// Ask `add` for a review and stop asking `remove`: removals first, so a
/// reviewer in both ends up asked.
pub(crate) fn set_reviewers(
    gh: &Gh<'_>,
    slug: &str,
    number: i64,
    add: &[Reviewer],
    remove: &[Reviewer],
) -> Result<(), String> {
    let removing = reviewers_args(slug, number, "DELETE", remove)?;
    let adding = reviewers_args(slug, number, "POST", add)?;
    if let Some(args) = removing {
        write(gh, &args, "Could not remove the reviewers").map(drop)?;
    }
    if let Some(args) = adding {
        write(gh, &args, "Could not request the reviews").map(drop)?;
    }
    Ok(())
}

pub(crate) fn close(gh: &Gh<'_>, slug: &str, number: i64) -> Result<(), String> {
    pr_verb(
        gh,
        slug,
        "close",
        number,
        "Could not close the pull request",
    )
}

pub(crate) fn mark_ready(gh: &Gh<'_>, slug: &str, number: i64) -> Result<(), String> {
    pr_verb(
        gh,
        slug,
        "ready",
        number,
        "Could not mark the pull request ready",
    )
}

fn retarget_args(slug: &str, number: i64, base: &str) -> Result<Vec<String>, String> {
    let base = require_branch(base)?;
    Ok(strings(&[
        "pr",
        "edit",
        &number.to_string(),
        "--repo",
        slug,
        &format!("--base={base}"),
    ]))
}

pub(crate) fn retarget(gh: &Gh<'_>, slug: &str, number: i64, base: &str) -> Result<(), String> {
    let args = retarget_args(slug, number, base)?;
    write(gh, &args, "Could not retarget the pull request").map(drop)
}

fn create_pr_args(slug: &str, pr: &NewPr) -> Result<Vec<String>, String> {
    let mut args = strings(&[
        "pr",
        "create",
        "--repo",
        slug,
        &format!("--base={}", require_branch(&pr.base)?),
        &format!("--head={}", require_branch(&pr.head)?),
        &format!("--title={}", pr.title),
        &format!("--body={}", pr.body),
    ]);
    if pr.draft {
        args.push("--draft".to_string());
    }
    Ok(args)
}

/// The PR number at the end of the URL `gh pr create` prints.
fn number_from_pr_url(stdout: &str) -> Option<i64> {
    let url = stdout.lines().rev().find(|line| line.contains("/pull/"))?;
    url.trim().rsplit('/').next()?.parse().ok()
}

pub(crate) fn create_pr(gh: &Gh<'_>, slug: &str, pr: &NewPr) -> Result<i64, String> {
    let args = create_pr_args(slug, pr)?;
    let stdout = write(gh, &args, "Could not open the pull request")?;
    number_from_pr_url(&stdout)
        .ok_or_else(|| "GitHub did not say which pull request it opened".to_string())
}

fn rename_branch_args(slug: &str, from: &str, to: &str) -> Result<Vec<String>, String> {
    let (from, to) = (require_branch(from)?, require_branch(to)?);
    Ok(strings(&[
        "api",
        "--method",
        "POST",
        &format!("repos/{slug}/branches/{from}/rename"),
        "-f",
        &format!("new_name={to}"),
    ]))
}

/// Rename a git branch on GitHub (`POST /repos/{o}/{r}/branches/{b}/rename`):
/// open PRs from or onto it follow the new name.
pub(crate) fn rename_branch(gh: &Gh<'_>, slug: &str, from: &str, to: &str) -> Result<(), String> {
    let args = rename_branch_args(slug, from, to)?;
    write(gh, &args, "Could not rename the git branch on GitHub").map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renaming_a_git_branch_posts_to_the_rename_endpoint() {
        assert_eq!(
            rename_branch_args("pingex/desk", "feat/old", "feat/new").unwrap(),
            vec![
                "api",
                "--method",
                "POST",
                "repos/pingex/desk/branches/feat/old/rename",
                "-f",
                "new_name=feat/new"
            ]
        );
        assert!(rename_branch_args("pingex/desk", "feat/old", "--force").is_err());
    }

    #[test]
    fn a_review_is_pinned_to_the_head_it_was_written_against() {
        let sha = "a".repeat(40);
        let review = ReviewSubmission {
            verdict: ReviewVerdict::Approve,
            body: String::new(),
            commit_id: Some(sha.clone()),
            comments: vec![PendingComment {
                path: "src/lib.rs".into(),
                line: 3,
                side: None,
                start_line: None,
                start_side: None,
                body: "nit".into(),
            }],
            replies: vec![],
        };
        let payload = review_payload(&review, false);
        assert_eq!(payload["commit_id"], sha);
        assert_eq!(payload["event"], "APPROVE");
        assert_eq!(payload["comments"][0]["side"], "RIGHT");
        assert!(payload["comments"][0].get("start_line").is_none());
        assert!(review_payload(&ReviewSubmission::default(), false)
            .get("commit_id")
            .is_none());
    }

    #[test]
    fn a_review_with_replies_opens_pending_and_ranges_carry_their_first_line() {
        let review = ReviewSubmission {
            verdict: ReviewVerdict::RequestChanges,
            body: "See inline".into(),
            commit_id: None,
            comments: vec![PendingComment {
                path: "a.rs".into(),
                line: 9,
                side: Some("LEFT".into()),
                start_line: Some(7),
                start_side: None,
                body: "range".into(),
            }],
            replies: vec![crate::review::types::ReviewReply {
                thread_id: "PRRT_1".into(),
                body: "Agreed".into(),
            }],
        };
        let pending = review_payload(&review, true);
        assert!(pending.get("event").is_none());
        assert_eq!(pending["comments"][0]["start_line"], 7);
        assert_eq!(pending["comments"][0]["start_side"], "LEFT");
        assert_eq!(
            submit_event_payload(&review),
            json!({"event": "REQUEST_CHANGES", "body": "See inline"})
        );
        let args = reply_in_review_args("PRR_9", "PRRT_1", "Agreed");
        assert!(args.contains(&"review=PRR_9".to_string()));
        assert!(args.contains(&"thread=PRRT_1".to_string()));
        assert!(args.contains(&"body=Agreed".to_string()));
    }

    #[test]
    fn inline_and_conversation_comments_live_at_different_endpoints() {
        assert_eq!(
            edit_comment_args("o/r", CommentRef::Review(5), "@file")[3],
            "repos/o/r/pulls/comments/5"
        );
        assert_eq!(
            comment_endpoint("o/r", CommentRef::Conversation(9)),
            "repos/o/r/issues/comments/9"
        );
    }

    #[test]
    fn a_merge_names_its_method_and_the_head_it_expects() {
        let sha = "b".repeat(40);
        let args = merge_args(
            "o/r",
            7,
            &MergeRequest {
                method: MergeMethod::Squash,
                head_sha: Some(sha.clone()),
            },
        )
        .unwrap();
        assert_eq!(
            args,
            [
                "pr",
                "merge",
                "7",
                "--repo",
                "o/r",
                "--squash",
                &format!("--match-head-commit={sha}")
            ]
        );
        let bad_head = MergeRequest {
            method: MergeMethod::Merge,
            head_sha: Some("HEAD".into()),
        };
        assert!(merge_args("o/r", 7, &bad_head).is_err());
    }

    #[test]
    fn option_like_git_branch_names_are_refused() {
        assert_eq!(
            retarget_args("o/r", 3, "main").unwrap().last().unwrap(),
            "--base=main"
        );
        assert!(retarget_args("o/r", 3, "--help").is_err());
        assert!(retarget_args("o/r", 3, " ").is_err());
        let pr = NewPr {
            base: "main".into(),
            head: "-x".into(),
            ..NewPr::default()
        };
        assert!(create_pr_args("o/r", &pr).is_err());
    }

    #[test]
    fn a_new_pr_is_read_back_from_the_url_gh_prints() {
        let pr = NewPr {
            base: "feat/a".into(),
            head: "feat/b".into(),
            title: "-Title".into(),
            body: String::new(),
            draft: true,
        };
        let args = create_pr_args("o/r", &pr).unwrap();
        assert!(args.contains(&"--title=-Title".to_string()));
        assert_eq!(args.last().unwrap(), "--draft");
        assert_eq!(
            number_from_pr_url("Creating pull request\nhttps://github.com/o/r/pull/431\n"),
            Some(431)
        );
        assert_eq!(number_from_pr_url("nothing useful"), None);
    }

    #[test]
    fn a_thread_resolves_and_unresolves_by_its_node_id() {
        let resolve = thread_resolution_args("PRRT_1", true);
        let unresolve = thread_resolution_args("PRRT_1", false);
        assert!(resolve[3].contains("resolveReviewThread("));
        assert!(unresolve[3].contains("unresolveReviewThread("));
        assert_eq!(unresolve.last().unwrap(), "threadId=PRRT_1");
    }

    #[test]
    fn a_review_summary_is_edited_by_the_review_node_id() {
        let args = edit_review_body_args("PRR_9", "@not-a-file");
        assert!(args[3].contains("updatePullRequestReview("));
        assert_eq!(args[4..], ["-f", "review=PRR_9", "-f", "body=@not-a-file"]);
    }

    #[test]
    fn reopen_and_draft_are_gh_pr_verbs() {
        assert_eq!(
            pr_verb_args("o/r", "reopen", 4, &[]),
            ["pr", "reopen", "4", "--repo", "o/r"]
        );
        assert_eq!(
            pr_verb_args("o/r", "ready", 4, &["--undo"]),
            ["pr", "ready", "4", "--repo", "o/r", "--undo"]
        );
    }

    #[test]
    fn updating_a_git_branch_names_the_head_it_expects() {
        let sha = "c".repeat(40);
        assert_eq!(
            update_branch_args("o/r", 12, &sha).unwrap(),
            [
                "api",
                "--method",
                "PUT",
                "repos/o/r/pulls/12/update-branch",
                "-f",
                &format!("expected_head_sha={sha}")
            ]
        );
        assert!(update_branch_args("o/r", 12, "HEAD").is_err());
    }

    #[test]
    fn a_pr_edit_patches_only_what_it_sets() {
        let both = PrEdit {
            title: Some("New title".into()),
            body: Some("@body".into()),
        };
        assert_eq!(
            edit_pr_args("o/r", 3, &both).unwrap(),
            [
                "api",
                "--method",
                "PATCH",
                "repos/o/r/pulls/3",
                "-f",
                "title=New title",
                "-f",
                "body=@body"
            ]
        );
        let body_only = PrEdit {
            title: None,
            body: Some(String::new()),
        };
        assert_eq!(
            edit_pr_args("o/r", 3, &body_only).unwrap()[4..],
            ["-f", "body="]
        );
        assert!(edit_pr_args("o/r", 3, &PrEdit::default()).is_err());
        let blank_title = PrEdit {
            title: Some("  ".into()),
            body: None,
        };
        assert!(edit_pr_args("o/r", 3, &blank_title).is_err());
    }

    #[test]
    fn reviewers_and_teams_go_in_their_own_arrays() {
        let people = [
            Reviewer {
                login: "jo-r".into(),
                is_team: false,
            },
            Reviewer {
                login: "core".into(),
                is_team: true,
            },
        ];
        assert_eq!(
            reviewers_args("o/r", 5, "POST", &people).unwrap().unwrap(),
            [
                "api",
                "--method",
                "POST",
                "repos/o/r/pulls/5/requested_reviewers",
                "-f",
                "reviewers[]=jo-r",
                "-f",
                "team_reviewers[]=core"
            ]
        );
        assert_eq!(reviewers_args("o/r", 5, "DELETE", &[]).unwrap(), None);
        let bad = [Reviewer {
            login: "--x".into(),
            is_team: false,
        }];
        assert!(reviewers_args("o/r", 5, "POST", &bad).is_err());
    }
}
