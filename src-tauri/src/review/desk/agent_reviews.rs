//! Agent reviews: the queue, the first message, and the Findings that come
//! back.
//!
//! Start review enqueues a run. The queue lets `MAX_RUNNING` run at once
//! across the Home; the frontend claims the runs it may start, starts each
//! as a thread filed under the PR, and hands back the final message, which
//! `findings` parses into stored drafts. Dismiss reasons and the
//! repository's review rules feed the next run's prompt.

use std::collections::HashSet;
use std::sync::LazyLock;

use tokio::sync::Mutex;
use turso::Database;

use super::{pr_number, ReviewDesk, PROVIDER};
use crate::git::{checkouts as git, objects};
use crate::review::agent_prompt::{agent_review_prompt, PromptInput, SinceLastRun};
use crate::review::agent_review::{
    AgentReview, AgentReviewRequest, AgentReviewStatus, FocusArea, ReviewRule, MAX_RUNNING,
};
use crate::review::checkout_types::CheckoutTarget;
use crate::review::findings::{
    findings_from_report, parse_findings_block, DismissReason, Finding, FindingState, ReviewedPr,
};
use crate::review::types::PrDetail;
use crate::storage::{self, PrLink};
use crate::util::id::unique_suffix;
use crate::util::time::{unix_millis, unix_secs};

/// Claims run one at a time, so two callers never start the same run.
static CLAIM: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// How many runs the repository listing returns.
const LISTED: i64 = 50;

/// Whether `request` names a PR to review.
fn check_request(request: &AgentReviewRequest) -> Result<(), String> {
    if request.targets.is_empty() {
        return Err("Pick a pull request to review".to_string());
    }
    Ok(())
}

/// The queued runs of the Home that may start now, moved to running: as
/// many as keep `MAX_RUNNING` running. Needs no repository.
pub(crate) async fn claim_agent_reviews(database: &Database) -> Result<Vec<AgentReview>, String> {
    let _claiming = CLAIM.lock().await;
    storage::claim_agent_reviews(database, MAX_RUNNING).await
}

/// Every queued or running run of the Home, oldest first: what the queue
/// resumes after a restart.
pub(crate) async fn active_agent_reviews(database: &Database) -> Result<Vec<AgentReview>, String> {
    storage::active_agent_reviews(database).await
}

impl ReviewDesk {
    /// Queue an agent review of `request.targets`: one PR, or a whole stack
    /// reviewed as one unit, filed under its top PR.
    pub(crate) async fn enqueue_agent_review(
        &self,
        request: AgentReviewRequest,
    ) -> Result<AgentReview, String> {
        self.enqueue(request, None).await
    }

    async fn enqueue(
        &self,
        request: AgentReviewRequest,
        since_sha: Option<String>,
    ) -> Result<AgentReview, String> {
        check_request(&request)?;
        let top = request
            .filed_under()
            .cloned()
            .ok_or_else(|| "Pick a pull request to review".to_string())?;
        let review = AgentReview {
            id: format!("ar-{}", unique_suffix()),
            repo_dir: self.repo_key(),
            repo: self.slug().await?,
            number: top.number,
            request,
            status: AgentReviewStatus::Queued,
            thread_id: None,
            head_sha: top.head_sha,
            since_sha,
            findings: 0,
            parse_error: None,
            error: None,
            created_at: unix_millis(),
            started_at: None,
            finished_at: None,
        };
        storage::insert_agent_review(&self.database, PROVIDER, &review).await?;
        Ok(review)
    }

    /// The repository's agent reviews, newest first.
    pub(crate) async fn agent_reviews(&self) -> Result<Vec<AgentReview>, String> {
        let slug = self.slug().await?;
        storage::list_agent_reviews(&self.database, PROVIDER, &slug, LISTED).await
    }

    /// `claim_agent_reviews` on this desk's database.
    #[cfg(test)]
    pub(crate) async fn claim_agent_reviews(&self) -> Result<Vec<AgentReview>, String> {
        claim_agent_reviews(&self.database).await
    }

    /// Record the thread a claimed run started as, and file it under the
    /// run's PR. The link names no worktree: the run's own is gone when it
    /// ends, so the thread has nowhere to be continued from.
    pub(crate) async fn agent_review_started(
        &self,
        id: String,
        thread_id: String,
    ) -> Result<PrLink, String> {
        let review = self.run(&id).await?;
        storage::set_agent_review_thread(&self.database, &id, &thread_id).await?;
        let link = PrLink {
            thread_id,
            repo_key: self.repo_key(),
            pr_number: review.number,
            mine: review
                .request
                .filed_under()
                .is_some_and(|target| target.mine),
            checkout_path: None,
            git_branch: None,
            start_sha: Some(review.head_sha),
            created_at: unix_secs(),
            closed_at: None,
        };
        storage::write_pr_link(&self.database, &link).await?;
        Ok(link)
    }

    /// Where this repository's agent reviews work:
    /// `<home>/worktrees-review/<repository>/`, one folder per run.
    fn review_worktrees_dir(&self) -> Result<String, String> {
        let root = self.host.join_str(self.home()?, "worktrees-review");
        Ok(self.host.join_str(&root, &self.repo_name()))
    }

    fn review_worktree_path(&self, id: &str) -> Result<String, String> {
        Ok(self.host.join_str(&self.review_worktrees_dir()?, id))
    }

    /// Make run `id` its worktree and return its path: a throwaway one,
    /// detached at the head under review (a stack's top, which holds the
    /// PRs below it). No PR has to be checked out, and no worktree of the
    /// reviewer's is touched. With "Run tests" asked for, the repository's
    /// setup command runs there first. Worktrees that runs no longer
    /// queued or running left behind are removed on the way.
    pub(crate) async fn prepare_agent_review_worktree(&self, id: String) -> Result<String, String> {
        let review = self.run(&id).await?;
        self.sweep_review_worktrees().await;
        let path = self.review_worktree_path(&id)?;
        let made = path.clone();
        let head = review.head_sha.clone();
        let number = review.number;
        let targets = review.request.targets.clone();
        self.blocking("Making the review worktree failed", move |desk| {
            // Best effort: the lower PRs' heads, for the agent to diff.
            let _ = desk.fetch_heads(&targets);
            let sha = desk.ensure_commit(number, &head)?;
            // A folder left by a run that was claimed twice.
            let _ = git::remove_review_worktree(&desk.host, desk.dir(), &made);
            git::add_review_worktree(&desk.host, desk.dir(), &made, &sha)
        })
        .await?;
        if review.request.focus.contains(&FocusArea::RunTests) {
            let settings =
                storage::read_repository_settings(&self.database, &self.repo_key()).await?;
            if let Some(command) = settings.setup_command {
                if let Err(error) = self.run_setup_in(path.clone(), command).await {
                    self.discard_review_worktree(&id).await;
                    return Err(error);
                }
            }
        }
        Ok(path)
    }

    /// Remove run `id`'s worktree and whatever the agent left in it. Best
    /// effort: the next sweep takes what this could not.
    async fn discard_review_worktree(&self, id: &str) {
        let Ok(path) = self.review_worktree_path(id) else {
            return;
        };
        let _ = self
            .blocking("Removing the review worktree failed", move |desk| {
                if desk.host.is_dir(&path) {
                    git::remove_review_worktree(&desk.host, desk.dir(), &path)?;
                }
                Ok(())
            })
            .await;
    }

    /// Remove this repository's review worktrees whose run is neither
    /// queued nor running: what a crash, or a failed removal, left behind.
    pub(crate) async fn sweep_review_worktrees(&self) {
        let (Ok(dir), Ok(active)) = (
            self.review_worktrees_dir(),
            storage::active_agent_reviews(&self.database).await,
        ) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(self.host.to_local(&dir)) else {
            return;
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            if !active.iter().any(|review| review.id == id) {
                self.discard_review_worktree(&id).await;
            }
        }
    }

    /// The run's first message: the commits to diff and the files they
    /// touch (or, on a re-run, only the new commits), the conversation with
    /// comment ids, the focus areas, the reviewer's instructions for the
    /// run, the repository's review rules, what the reviewer dismissed last
    /// time, and the findings contract. The agent reads the source itself.
    pub(crate) async fn agent_review_prompt(&self, id: String) -> Result<String, String> {
        let review = self.run(&id).await?;
        let rules: Vec<String> = storage::read_review_rules(&self.database, PROVIDER, &review.repo)
            .await?
            .into_iter()
            .map(|rule| rule.rule)
            .collect();
        let dismissed = self.dismissed_last_time(&review).await?;
        let request = review.request.clone();
        let since_sha = review.since_sha.clone();
        let numbers: Vec<i64> = request.targets.iter().map(|target| target.number).collect();
        let prs = self
            .blocking("Writing the review prompt failed", move |desk| {
                numbers
                    .iter()
                    .map(|number| desk.github.pr_detail(*number))
                    .collect::<Result<Vec<PrDetail>, String>>()
            })
            .await?;
        // What "Run tests" had set up in the run's worktree, if anything.
        let setup = if request.focus.contains(&FocusArea::RunTests) {
            storage::read_repository_settings(&self.database, &self.repo_key())
                .await?
                .setup_command
        } else {
            None
        };
        let reviewed = review.head_sha.clone();
        self.blocking("Writing the review prompt failed", move |desk| {
            // Best effort: the agent diffs these heads in its worktree.
            let _ = desk.fetch_heads(&request.targets);
            let head = prs.last().map(|pr| pr.head_sha.clone()).unwrap_or_default();
            // A last-reviewed head that is gone (force-pushed away and
            // pruned) cannot be diffed from: review the whole PR again.
            let since = since_sha
                .as_deref()
                .filter(|since| objects::diff_between(&desk.host, desk.dir(), since, &head).is_ok())
                .map(|sha| SinceLastRun { sha });
            Ok(agent_review_prompt(&PromptInput {
                request: &request,
                prs: &prs,
                worktree_head: &reviewed,
                setup: setup.as_deref(),
                rules: &rules,
                dismissed: &dismissed,
                since,
            }))
        })
        .await
    }

    /// End run `id` with its final message. `None` means the turn failed
    /// (`error` says how). A message without a readable findings block
    /// still ends the run, with `parse_error` set and no Findings.
    pub(crate) async fn record_agent_review_result(
        &self,
        id: String,
        message: Option<String>,
        error: Option<String>,
    ) -> Result<AgentReview, String> {
        let review = self.run(&id).await?;
        // The run is over whatever it found: its worktree goes with it.
        self.discard_review_worktree(&id).await;
        let Some(message) = message else {
            let error = error.unwrap_or_else(|| "The agent review stopped".to_string());
            storage::finish_agent_review(
                &self.database,
                &id,
                AgentReviewStatus::Failed,
                0,
                None,
                Some(error),
            )
            .await?;
            return self.run(&id).await;
        };
        match parse_findings_block(&message) {
            Ok(reported) => {
                // Each PR of a stack review with its own head and comments.
                let mut prs = Vec::new();
                for target in &review.request.targets {
                    prs.push(ReviewedPr {
                        number: target.number,
                        head_sha: if target.number == review.number {
                            review.head_sha.clone()
                        } else {
                            target.head_sha.clone()
                        },
                        comment_ids: self.comment_ids(target.number).await,
                    });
                }
                let findings = findings_from_report(&review.id, review.number, &prs, reported);
                storage::write_findings(&self.database, PROVIDER, &review.repo, &id, &findings)
                    .await?;
                let count = i64::try_from(findings.len()).unwrap_or(i64::MAX);
                storage::finish_agent_review(
                    &self.database,
                    &id,
                    AgentReviewStatus::Done,
                    count,
                    None,
                    None,
                )
                .await?;
            }
            Err(parse_error) => {
                storage::finish_agent_review(
                    &self.database,
                    &id,
                    AgentReviewStatus::Done,
                    0,
                    Some(parse_error.to_string()),
                    None,
                )
                .await?;
            }
        }
        self.run(&id).await
    }

    /// Queue run `id` again for `targets` (the PRs at their heads now),
    /// reviewing only the commits since the run's head when the head moved.
    pub(crate) async fn rerun_agent_review(
        &self,
        id: String,
        targets: Vec<CheckoutTarget>,
    ) -> Result<AgentReview, String> {
        let previous = self.run(&id).await?;
        let mut request = previous.request.clone();
        if !targets.is_empty() {
            request.targets = targets;
        }
        let head = request
            .filed_under()
            .map(|target| target.head_sha.clone())
            .unwrap_or_default();
        let since = (head != previous.head_sha).then_some(previous.head_sha);
        self.enqueue(request, since).await
    }

    /// Queue re-runs for PRs whose head moved past their last finished run,
    /// where that run asked for "Re-run when new commits land". `heads` are
    /// the PRs as the inbox has them now. Returns the queued runs.
    pub(crate) async fn rerun_on_new_commits(
        &self,
        heads: Vec<CheckoutTarget>,
    ) -> Result<Vec<AgentReview>, String> {
        let reviews = self.agent_reviews().await?;
        let mut queued = Vec::new();
        for target in heads {
            // Newest first: the PR's latest run decides.
            let Some(latest) = reviews.iter().find(|review| review.number == target.number) else {
                continue;
            };
            let moved = latest.head_sha != target.head_sha;
            if latest.status != AgentReviewStatus::Done
                || !latest.request.rerun_on_new_commits
                || !moved
                || latest.request.targets.len() != 1
            {
                continue;
            }
            queued.push(
                self.rerun_agent_review(latest.id.clone(), vec![target])
                    .await?,
            );
        }
        Ok(queued)
    }

    /// PR `number`'s Findings from every run.
    pub(crate) async fn findings(&self, number: i64) -> Result<Vec<Finding>, String> {
        pr_number(number)?;
        let slug = self.slug().await?;
        storage::read_findings(&self.database, PROVIDER, &slug, number).await
    }

    /// Record the reviewer's decision on a Finding: added to the review,
    /// back to a draft, or dismissed with a reason (and a note for
    /// "Wrong, tell the agent why").
    pub(crate) async fn set_finding_state(
        &self,
        id: String,
        state: FindingState,
        reason: Option<DismissReason>,
        note: Option<String>,
    ) -> Result<Finding, String> {
        let (reason, note) = match state {
            FindingState::Dismissed => (
                Some(reason.unwrap_or(DismissReason::NotAProblem)),
                note.filter(|note| !note.trim().is_empty()),
            ),
            _ => (None, None),
        };
        storage::set_finding_state(&self.database, &id, state, reason, note).await?;
        storage::read_finding(&self.database, &id)
            .await?
            .ok_or_else(|| "That finding is gone".to_string())
    }

    pub(crate) async fn review_rules(&self) -> Result<Vec<ReviewRule>, String> {
        let slug = self.slug().await?;
        storage::read_review_rules(&self.database, PROVIDER, &slug).await
    }

    /// Save "Skip this kind of finding" as a repository review rule.
    pub(crate) async fn add_review_rule(&self, rule: String) -> Result<ReviewRule, String> {
        let rule = rule.trim().to_string();
        if rule.is_empty() {
            return Err("Write the rule first".to_string());
        }
        let slug = self.slug().await?;
        let rule = ReviewRule {
            id: format!("rule-{}", unique_suffix()),
            rule,
            created_at: unix_millis(),
        };
        storage::insert_review_rule(&self.database, PROVIDER, &slug, &rule).await?;
        Ok(rule)
    }

    pub(crate) async fn update_review_rule(&self, id: String, rule: String) -> Result<(), String> {
        let rule = rule.trim();
        if rule.is_empty() {
            return Err("Write the rule first".to_string());
        }
        let slug = self.slug().await?;
        storage::update_review_rule(&self.database, PROVIDER, &slug, &id, rule).await
    }

    pub(crate) async fn remove_review_rule(&self, id: String) -> Result<(), String> {
        let slug = self.slug().await?;
        storage::delete_review_rule(&self.database, PROVIDER, &slug, &id).await
    }

    // --- helpers ---------------------------------------------------------------

    async fn run(&self, id: &str) -> Result<AgentReview, String> {
        storage::read_agent_review(&self.database, id)
            .await?
            .ok_or_else(|| "That agent review is gone".to_string())
    }

    /// The Findings the reviewer dismissed on the PR's previous run.
    async fn dismissed_last_time(&self, review: &AgentReview) -> Result<Vec<Finding>, String> {
        let reviews =
            storage::list_agent_reviews(&self.database, PROVIDER, &review.repo, LISTED).await?;
        let Some(previous) = reviews.iter().find(|other| {
            other.number == review.number
                && other.id != review.id
                && other.created_at <= review.created_at
                && other.status == AgentReviewStatus::Done
        }) else {
            return Ok(Vec::new());
        };
        Ok(storage::read_run_findings(&self.database, &previous.id)
            .await?
            .into_iter()
            .filter(|finding| finding.state == FindingState::Dismissed)
            .collect())
    }

    /// The ids of PR `number`'s comments, for `sameAsCommentId`. Empty when
    /// GitHub can't be read: no Finding is merged then.
    async fn comment_ids(&self, number: i64) -> HashSet<i64> {
        self.blocking("Reading the PR failed", move |desk| {
            desk.github.pr_detail(number)
        })
        .await
        .map(|detail| {
            detail
                .comments
                .iter()
                .map(|comment| comment.id)
                .filter(|id| *id > 0)
                .collect()
        })
        .unwrap_or_default()
    }

    fn fetch_heads(&self, targets: &[CheckoutTarget]) -> Result<(), String> {
        let slug = self.github.repo()?;
        let remote = objects::remote_for_slug(&self.host, self.dir(), &slug)?
            .ok_or_else(|| format!("No remote in this repository points at {slug}"))?;
        let numbers = targets
            .iter()
            .map(|target| pr_number(target.number))
            .collect::<Result<Vec<_>, _>>()?;
        objects::fetch_pr_heads(&self.host, self.dir(), &remote, &numbers)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{fixture, Fixture};
    use crate::harness::HarnessKind;
    use crate::review::agent_review::{
        AgentReviewRequest, AgentReviewStatus, FocusArea, MAX_RUNNING,
    };
    use crate::review::checkout_types::CheckoutTarget;
    use crate::review::findings::{DismissReason, FindingSeverity, FindingState};
    use crate::review::types::{InboxPr, PrComment, PrDetail, PrFile, PrReview, PrSummary};

    fn target(pr: &InboxPr) -> CheckoutTarget {
        CheckoutTarget {
            number: pr.number,
            head_ref: pr.head_ref.clone(),
            head_sha: pr.head_sha.clone(),
            mine: false,
            stack: None,
            stack_branches: Vec::new(),
            head_repo: Some(super::super::test_support::SLUG.to_string()),
        }
    }

    fn request(targets: Vec<CheckoutTarget>) -> AgentReviewRequest {
        AgentReviewRequest {
            targets,
            harness: HarnessKind::Claude,
            focus: vec![FocusArea::Correctness],
            keep_drafts: true,
            rerun_on_new_commits: false,
            extra_instructions: String::new(),
        }
    }

    /// PR `number` with one human comment, id 501, as GitHub details it.
    fn detail(fixture: &Fixture, pr: &InboxPr) -> PrDetail {
        let detail = PrDetail {
            summary: PrSummary {
                number: pr.number,
                title: pr.title.clone(),
                author: pr.author.clone(),
                head_ref: pr.head_ref.clone(),
                base_ref: "main".into(),
                ..PrSummary::default()
            },
            head_sha: pr.head_sha.clone(),
            base_sha: pr.base_sha.clone(),
            files: vec![PrFile {
                path: "src/one.rs".into(),
                status: "added".into(),
                patch: "@@ -0,0 +1 @@\n+pub fn one() {}".into(),
                ..PrFile::default()
            }],
            comments: vec![PrComment {
                id: 501,
                author: "mira-k".into(),
                body: "Does this need a test?".into(),
                path: Some("src/one.rs".into()),
                line: Some(1),
                review_id: Some("PRR_2".into()),
                ..PrComment::default()
            }],
            reviews: vec![
                PrReview {
                    id: "PRR_1".into(),
                    author: "sam-o".into(),
                    state: "CHANGES_REQUESTED".into(),
                    body: "Split this up first.".into(),
                    submitted_at: "2026-07-21T09:00:00Z".into(),
                },
                PrReview {
                    id: "PRR_2".into(),
                    author: "mira-k".into(),
                    state: "COMMENTED".into(),
                    ..PrReview::default()
                },
            ],
            ..PrDetail::default()
        };
        fixture.github.put_detail(pr.number, detail.clone());
        detail
    }

    const FINAL_MESSAGE: &str = "Two things.\n\n```json\n[\
        {\"path\": \"src/one.rs\", \"line\": 1, \"severity\": \"high\", \"title\": \"No test\", \"body\": \"one() has no test.\", \"sameAsCommentId\": 501},\
        {\"path\": \"src/one.rs\", \"line\": 1, \"severity\": \"low\", \"title\": \"Naming\", \"body\": \"one is vague.\"}\
    ]\n```";

    #[tokio::test]
    async fn agent_reviews_queue_and_run_two_at_a_time() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let mut ids = Vec::new();
        for (number, branch, path) in [(1, "a", "a.rs"), (2, "b", "b.rs"), (3, "c", "c.rs")] {
            let pr = fixture.open_pr(number, branch, path);
            fixture.check_out(pr.number).await;
            let review = fixture
                .desk
                .enqueue_agent_review(request(vec![target(&pr)]))
                .await
                .unwrap();
            assert_eq!(review.status, AgentReviewStatus::Queued);
            ids.push(review.id);
        }

        let first = fixture.desk.claim_agent_reviews().await.unwrap();
        assert_eq!(first.len(), MAX_RUNNING);
        assert_eq!(first[0].number, 1);
        assert!(fixture.desk.claim_agent_reviews().await.unwrap().is_empty());

        fixture
            .desk
            .record_agent_review_result(ids[0].clone(), None, Some("crashed".into()))
            .await
            .unwrap();
        let next = fixture.desk.claim_agent_reviews().await.unwrap();
        assert_eq!(next.iter().map(|r| r.number).collect::<Vec<_>>(), [3]);

        let listed = fixture.desk.agent_reviews().await.unwrap();
        let failed = listed.iter().find(|review| review.id == ids[0]).unwrap();
        assert_eq!(failed.status, AgentReviewStatus::Failed);
        assert_eq!(failed.error.as_deref(), Some("crashed"));
    }

    #[tokio::test]
    async fn a_final_message_becomes_draft_findings_and_a_repeat_of_a_comment_is_merged() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        fixture.check_out(7).await;
        detail(&fixture, &pr);
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&pr)]))
            .await
            .unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        fixture
            .desk
            .agent_review_started(review.id.clone(), "thread-1".into())
            .await
            .unwrap();

        let done = fixture
            .desk
            .record_agent_review_result(review.id.clone(), Some(FINAL_MESSAGE.into()), None)
            .await
            .unwrap();
        assert_eq!(done.status, AgentReviewStatus::Done);
        assert_eq!(done.findings, 2);
        assert_eq!(done.thread_id.as_deref(), Some("thread-1"));
        assert_eq!(done.parse_error, None);

        let findings = fixture.desk.findings(7).await.unwrap();
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].state, FindingState::Merged);
        assert_eq!(findings[0].same_as_comment_id, Some(501));
        assert_eq!(findings[0].severity, FindingSeverity::High);
        assert_eq!(findings[1].state, FindingState::Draft);
        assert_eq!(findings[1].head_sha, pr.head_sha);
        assert!(fixture.desk.findings(8).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_final_message_without_a_findings_block_ends_with_no_findings_parsed() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        fixture.check_out(7).await;
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&pr)]))
            .await
            .unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        let done = fixture
            .desk
            .record_agent_review_result(review.id, Some("Looks fine to me.".into()), None)
            .await
            .unwrap();
        assert_eq!(done.status, AgentReviewStatus::Done);
        assert_eq!(done.findings, 0);
        assert!(done.parse_error.is_some());
        assert!(fixture.desk.findings(7).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_run_works_in_a_throwaway_worktree_that_goes_when_it_ends() {
        let Some(fixture) = fixture().await else {
            return;
        };
        // Nothing is checked out: the run brings its own worktree.
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&pr)]))
            .await
            .unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();

        let path = fixture
            .desk
            .prepare_agent_review_worktree(review.id.clone())
            .await
            .unwrap();

        assert!(path.ends_with(&review.id), "{path}");
        let at = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .arg("-C")
                .arg(&path)
                .args(args)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        assert_eq!(at(&["rev-parse", "HEAD"]), pr.head_sha);
        // Detached: the run adds no branch to the repository.
        assert_eq!(at(&["branch", "--show-current"]), "");
        assert!(fixture.desk.pr_checkout(7).await.unwrap().is_none());
        // Listed as a Review worktree, so the sidebar never draws it.
        let listed = crate::git::worktrees::read_worktrees(
            &fixture.desk.host,
            fixture.desk.dir(),
            std::path::Path::new("/nonexistent-codex-home"),
        )
        .unwrap();
        let entry = listed
            .iter()
            .find(|entry| std::path::Path::new(&entry.path).ends_with(&review.id))
            .expect("the run's worktree is listed");
        assert!(entry.is_review_worktree && !entry.is_managed_pr_worktree);

        // The agent left a file behind; the worktree goes all the same.
        std::fs::write(std::path::Path::new(&path).join("scratch.txt"), "notes").unwrap();
        fixture
            .desk
            .record_agent_review_result(review.id, Some(FINAL_MESSAGE.into()), None)
            .await
            .unwrap();
        assert!(!std::path::Path::new(&path).exists());
    }

    #[tokio::test]
    async fn a_worktree_left_by_a_run_that_is_over_is_swept() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&pr)]))
            .await
            .unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        let path = fixture
            .desk
            .prepare_agent_review_worktree(review.id.clone())
            .await
            .unwrap();
        // As a crash leaves it: the run ended without its worktree removed.
        crate::storage::finish_agent_review(
            &fixture.desk.database,
            &review.id,
            AgentReviewStatus::Failed,
            0,
            None,
            Some("Pingex closed".into()),
        )
        .await
        .unwrap();

        fixture.desk.sweep_review_worktrees().await;

        assert!(!std::path::Path::new(&path).exists());
    }

    #[tokio::test]
    async fn a_rerun_on_new_commits_needs_no_checkout() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        let mut first = request(vec![target(&pr)]);
        first.rerun_on_new_commits = true;
        let review = fixture.desk.enqueue_agent_review(first).await.unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        fixture
            .desk
            .record_agent_review_result(review.id, Some(FINAL_MESSAGE.into()), None)
            .await
            .unwrap();
        let mut moved = target(&pr);
        moved.head_sha = fixture.push_to_pr(7, "feature", "src/two.rs");

        let queued = fixture
            .desk
            .rerun_on_new_commits(vec![moved])
            .await
            .unwrap();

        assert_eq!(queued.len(), 1);
    }

    #[tokio::test]
    async fn the_prompt_carries_comment_ids_rules_and_the_contract() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        fixture.check_out(7).await;
        detail(&fixture, &pr);
        fixture
            .desk
            .add_review_rule("Import order nits".into())
            .await
            .unwrap();
        let mut asked = request(vec![target(&pr)]);
        asked.extra_instructions = "  Check the migration is reversible.\n".into();
        let review = fixture.desk.enqueue_agent_review(asked).await.unwrap();
        let prompt = fixture.desk.agent_review_prompt(review.id).await.unwrap();
        assert!(
            prompt.contains(
                "## Instructions from the reviewer for this run\n\nCheck the migration is reversible.\n"
            ),
            "{prompt}"
        );
        assert!(
            prompt.contains("[comment 501] mira-k on src/one.rs:1"),
            "{prompt}"
        );
        assert!(
            prompt.contains("- [review] sam-o requested changes: Split this up first."),
            "{prompt}"
        );
        // A bodiless "reviewed" adds nothing its inline comment doesn't.
        assert!(!prompt.contains("[review] mira-k"), "{prompt}");
        // The source stays out: the agent is told what to diff instead.
        assert!(!prompt.contains("pub fn one() {}"), "{prompt}");
        assert!(
            prompt.contains(&format!(
                "git diff {}...{} -- <path>",
                pr.base_sha, pr.head_sha
            )),
            "{prompt}"
        );
        assert!(prompt.contains("- src/one.rs ("), "{prompt}");
        assert!(prompt.contains("- Import order nits"));
        assert!(
            prompt.contains(&format!(
                "a temporary git worktree made for this review, detached at the head of #7 ({})",
                pr.head_sha
            )),
            "{prompt}"
        );
        assert!(
            prompt.contains("Dependencies are not installed here"),
            "{prompt}"
        );
        assert!(prompt.contains("```json"));
        assert!(prompt.contains("sameAsCommentId"));
    }

    #[tokio::test]
    async fn a_rerun_on_new_commits_reviews_only_them_and_hears_why_findings_were_dismissed() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(7, "feature", "src/one.rs");
        fixture.check_out(7).await;
        detail(&fixture, &pr);
        let mut first = request(vec![target(&pr)]);
        first.rerun_on_new_commits = true;
        let review = fixture.desk.enqueue_agent_review(first).await.unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        fixture
            .desk
            .record_agent_review_result(review.id.clone(), Some(FINAL_MESSAGE.into()), None)
            .await
            .unwrap();
        let naming = fixture.desk.findings(7).await.unwrap()[1].id.clone();
        let dismissed = fixture
            .desk
            .set_finding_state(
                naming,
                FindingState::Dismissed,
                Some(DismissReason::Wrong),
                Some("one is the domain term".into()),
            )
            .await
            .unwrap();
        assert_eq!(dismissed.dismiss_reason, Some(DismissReason::Wrong));

        // Nothing moved yet: no re-run.
        assert!(fixture
            .desk
            .rerun_on_new_commits(vec![target(&pr)])
            .await
            .unwrap()
            .is_empty());

        let new_head = fixture.push_to_pr(7, "feature", "src/two.rs");
        let mut moved = target(&pr);
        moved.head_sha = new_head.clone();
        let mut updated = detail(&fixture, &pr);
        updated.head_sha = new_head.clone();
        fixture.github.put_detail(7, updated);

        let queued = fixture
            .desk
            .rerun_on_new_commits(vec![moved.clone()])
            .await
            .unwrap();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].since_sha.as_deref(), Some(pr.head_sha.as_str()));
        assert_eq!(queued[0].head_sha, new_head);

        let prompt = fixture
            .desk
            .agent_review_prompt(queued[0].id.clone())
            .await
            .unwrap();
        assert!(
            prompt.contains("New commits since the last review"),
            "{prompt}"
        );
        assert!(
            prompt.contains(&format!("git diff {} {new_head}", pr.head_sha)),
            "{prompt}"
        );
        assert!(!prompt.contains("pub fn two() {}"), "{prompt}");
        assert!(!prompt.contains("### Changes"), "{prompt}");
        assert!(prompt.contains("Naming. Wrong: one is the domain term"));
        // The merged finding was not dismissed, so it isn't listed.
        assert!(!prompt.contains("No test. "));
    }

    #[tokio::test]
    async fn a_stack_review_is_filed_under_its_top_pr() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let bottom = fixture.open_pr(1, "a", "a.rs");
        let top = fixture.open_pr(2, "b", "b.rs");
        fixture.check_out(2).await;
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&bottom), target(&top)]))
            .await
            .unwrap();
        assert_eq!(review.number, 2);
        assert_eq!(review.head_sha, top.head_sha);
        assert_eq!(review.request.targets.len(), 2);
    }

    #[tokio::test]
    async fn a_stack_reviews_findings_belong_to_their_own_pr_and_its_comments() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let bottom = fixture.open_pr(1, "a", "a.rs");
        let top = fixture.open_pr(2, "b", "b.rs");
        fixture.check_out(2).await;
        // Comment 501 is on the bottom PR only.
        detail(&fixture, &bottom);
        let mut top_detail = detail(&fixture, &top);
        top_detail.comments.clear();
        fixture.github.put_detail(2, top_detail);
        let review = fixture
            .desk
            .enqueue_agent_review(request(vec![target(&bottom), target(&top)]))
            .await
            .unwrap();
        fixture.desk.claim_agent_reviews().await.unwrap();
        let message = "```json\n[\
            {\"pr\": 1, \"path\": \"a.rs\", \"line\": 1, \"severity\": \"high\", \"title\": \"Repeat\", \"body\": \"x\", \"sameAsCommentId\": 501},\
            {\"pr\": 2, \"path\": \"b.rs\", \"line\": 1, \"severity\": \"low\", \"title\": \"New\", \"body\": \"y\"}\
        ]\n```";

        fixture
            .desk
            .record_agent_review_result(review.id, Some(message.into()), None)
            .await
            .unwrap();

        let lower = fixture.desk.findings(1).await.unwrap();
        assert_eq!(lower.len(), 1);
        assert_eq!(lower[0].state, FindingState::Merged);
        assert_eq!(lower[0].same_as_comment_id, Some(501));
        assert_eq!(lower[0].head_sha, bottom.head_sha);
        let upper = fixture.desk.findings(2).await.unwrap();
        assert_eq!(upper[0].head_sha, top.head_sha);
    }

    #[tokio::test]
    async fn review_rules_are_kept_per_repository_and_editable() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let rule = fixture
            .desk
            .add_review_rule("  Import order nits ".into())
            .await
            .unwrap();
        assert_eq!(rule.rule, "Import order nits");
        fixture
            .desk
            .update_review_rule(rule.id.clone(), "Import order".into())
            .await
            .unwrap();
        let rules = fixture.desk.review_rules().await.unwrap();
        assert_eq!(
            rules.iter().map(|r| r.rule.as_str()).collect::<Vec<_>>(),
            ["Import order"]
        );
        fixture.desk.remove_review_rule(rule.id).await.unwrap();
        assert!(fixture.desk.review_rules().await.unwrap().is_empty());
        assert!(fixture.desk.add_review_rule(" ".into()).await.is_err());
    }
}
