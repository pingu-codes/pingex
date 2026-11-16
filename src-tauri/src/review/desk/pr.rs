//! Changes to a PR itself, none of which needs a checkout: merge, close,
//! reopen, retarget, draft and ready, its title, description and reviewers,
//! updating its git branch, its checks, and opening a new PR.

use super::ReviewDesk;
use crate::review::types::{
    CheckLog, MergeOptions, MergeRequest, NewPr, PrCheck, PrEdit, Reviewer,
};

impl ReviewDesk {
    pub(crate) async fn merge(&self, number: i64, request: MergeRequest) -> Result<(), String> {
        self.blocking("Merging failed", move |desk| {
            desk.github.merge(number, &request)
        })
        .await
    }

    pub(crate) async fn close(&self, number: i64) -> Result<(), String> {
        self.blocking("Closing failed", move |desk| desk.github.close(number))
            .await
    }

    /// Point PR `number` at another base git branch.
    pub(crate) async fn retarget(&self, number: i64, base: String) -> Result<(), String> {
        self.blocking("Retargeting failed", move |desk| {
            desk.github.retarget(number, &base)
        })
        .await
    }

    pub(crate) async fn reopen(&self, number: i64) -> Result<(), String> {
        self.blocking("Reopening failed", move |desk| desk.github.reopen(number))
            .await
    }

    pub(crate) async fn convert_to_draft(&self, number: i64) -> Result<(), String> {
        self.blocking("Converting to draft failed", move |desk| {
            desk.github.convert_to_draft(number)
        })
        .await
    }

    /// Merge the base into PR `number`'s head on GitHub, if the head is still
    /// `head_sha`. GitHub does the merge after answering.
    pub(crate) async fn update_branch(&self, number: i64, head_sha: String) -> Result<(), String> {
        self.blocking("Updating the git branch failed", move |desk| {
            desk.github.update_branch(number, &head_sha)
        })
        .await
    }

    pub(crate) async fn edit_pr(&self, number: i64, edit: PrEdit) -> Result<(), String> {
        self.blocking("Editing the pull request failed", move |desk| {
            desk.github.edit_pr(number, &edit)
        })
        .await
    }

    pub(crate) async fn set_reviewers(
        &self,
        number: i64,
        add: Vec<Reviewer>,
        remove: Vec<Reviewer>,
    ) -> Result<(), String> {
        self.blocking("Changing the reviewers failed", move |desk| {
            desk.github.set_reviewers(number, &add, &remove)
        })
        .await
    }

    /// Every check at PR `number`'s head.
    pub(crate) async fn checks(&self, number: i64) -> Result<Vec<PrCheck>, String> {
        self.blocking("Reading the checks failed", move |desk| {
            desk.github.checks(number)
        })
        .await
    }

    pub(crate) async fn merge_options(&self) -> Result<MergeOptions, String> {
        self.blocking("Reading the merge methods failed", |desk| {
            desk.github.merge_options()
        })
        .await
    }

    pub(crate) async fn mark_ready(&self, number: i64) -> Result<(), String> {
        self.blocking("Marking ready failed", move |desk| {
            desk.github.mark_ready(number)
        })
        .await
    }

    /// The finished logs of PR `number`'s failing checks.
    pub(crate) async fn failed_check_logs(&self, number: i64) -> Result<Vec<CheckLog>, String> {
        self.blocking("Reading check logs failed", move |desk| {
            desk.github.failed_check_logs(number)
        })
        .await
    }

    pub(crate) async fn rerun_failed_checks(&self, number: i64) -> Result<(), String> {
        self.blocking("Re-running checks failed", move |desk| {
            desk.github.rerun_failed_checks(number)
        })
        .await
    }

    /// Open a PR from a pushed git branch; returns its number.
    pub(crate) async fn create_pr(&self, pr: NewPr) -> Result<i64, String> {
        self.blocking("Opening the pull request failed", move |desk| {
            desk.github.create_pr(&pr)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::fixture;
    use crate::review::fake::Sent;
    use crate::review::provider::STALE_HEAD;
    use crate::review::types::{
        CheckLog, MergeMethod, MergeOptions, MergeRequest, NewPr, PrCheck, PrDetail, PrEdit,
        Reviewer,
    };

    #[tokio::test]
    async fn pr_writes_reach_github_without_a_checkout() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(21, "feature", "src/lib.rs");
        let merge = MergeRequest {
            method: MergeMethod::Squash,
            head_sha: Some(pr.head_sha.clone()),
        };

        fixture.desk.mark_ready(21).await.unwrap();
        fixture.desk.retarget(21, "release".into()).await.unwrap();
        fixture.desk.merge(21, merge.clone()).await.unwrap();

        assert_eq!(
            fixture.github.sent(),
            [
                Sent::MarkReady(21),
                Sent::Retarget {
                    number: 21,
                    base: "release".into()
                },
                Sent::Merge {
                    number: 21,
                    request: merge
                },
            ]
        );
        assert!(fixture.desk.sync_inbox().await.unwrap().prs.is_empty());
        assert_eq!(fixture.repo.git(&["status", "--porcelain"]), "");
    }

    #[tokio::test]
    async fn a_new_pr_comes_back_with_its_number_and_shows_in_the_inbox() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = NewPr {
            base: "feature".into(),
            head: "feature-2".into(),
            title: "On top".into(),
            ..NewPr::default()
        };

        let number = fixture.desk.create_pr(pr.clone()).await.unwrap();

        assert_eq!(fixture.github.sent(), [Sent::CreatePr(pr)]);
        let inbox = fixture.desk.sync_inbox().await.unwrap();
        assert_eq!(inbox.prs[0].number, number);
        assert_eq!(inbox.prs[0].base_ref, "feature");
    }

    #[tokio::test]
    async fn failing_checks_can_be_read_and_re_run() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.open_pr(22, "feature", "src/lib.rs");
        let log = CheckLog {
            name: "test".into(),
            log: "assertion failed".into(),
            truncated: false,
        };
        fixture.github.put_check_logs(22, vec![log.clone()]);

        assert_eq!(fixture.desk.failed_check_logs(22).await.unwrap(), [log]);
        fixture.desk.rerun_failed_checks(22).await.unwrap();
        assert_eq!(fixture.github.sent(), [Sent::RerunFailedChecks(22)]);
    }

    #[tokio::test]
    async fn a_closed_pr_reopens_and_an_open_one_goes_back_to_draft() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.open_pr(23, "feature", "src/lib.rs");

        fixture.desk.close(23).await.unwrap();
        assert!(fixture.desk.sync_inbox().await.unwrap().prs.is_empty());
        fixture.desk.reopen(23).await.unwrap();
        fixture.desk.convert_to_draft(23).await.unwrap();

        assert_eq!(
            fixture.github.sent(),
            [Sent::Close(23), Sent::Reopen(23), Sent::ConvertToDraft(23)]
        );
        let inbox = fixture.desk.sync_inbox().await.unwrap();
        assert_eq!(inbox.prs[0].number, 23);
        assert!(inbox.prs[0].is_draft);
        // An open PR has nothing to reopen.
        assert!(fixture.desk.reopen(23).await.is_err());
    }

    #[tokio::test]
    async fn updating_a_git_branch_is_refused_once_the_head_has_moved() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(24, "feature", "src/lib.rs");
        let read_at = pr.head_sha.clone();
        fixture.relist(&crate::review::types::InboxPr {
            head_sha: "d".repeat(40),
            ..pr
        });

        let refused = fixture.desk.update_branch(24, read_at).await.unwrap_err();
        assert_eq!(refused, STALE_HEAD);
        assert!(fixture.github.sent().is_empty());

        fixture
            .desk
            .update_branch(24, "d".repeat(40))
            .await
            .unwrap();
        assert_eq!(
            fixture.github.sent(),
            [Sent::UpdateBranch {
                number: 24,
                head_sha: "d".repeat(40)
            }]
        );
    }

    #[tokio::test]
    async fn a_pr_edit_and_its_reviewers_read_back_from_github() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(25, "feature", "src/lib.rs");
        fixture.github.put_pr(crate::review::types::InboxPr {
            review_requests: vec!["mira-k".into()],
            ..pr
        });
        fixture.github.put_detail(
            25,
            PrDetail {
                body: "Old".into(),
                review_requests: vec!["mira-k".into()],
                ..PrDetail::default()
            },
        );
        let edit = PrEdit {
            title: Some("Renamed".into()),
            body: Some("New description".into()),
        };
        let core = Reviewer {
            login: "core".into(),
            is_team: true,
        };
        let mira = Reviewer {
            login: "mira-k".into(),
            is_team: false,
        };

        fixture.desk.edit_pr(25, edit.clone()).await.unwrap();
        fixture
            .desk
            .set_reviewers(25, vec![core.clone()], vec![mira.clone()])
            .await
            .unwrap();

        assert_eq!(
            fixture.github.sent(),
            [
                Sent::EditPr { number: 25, edit },
                Sent::SetReviewers {
                    number: 25,
                    add: vec![core],
                    remove: vec![mira]
                },
            ]
        );
        let detail = fixture.desk.pr_detail(25).await.unwrap();
        assert_eq!(
            (detail.summary.title.as_str(), detail.body.as_str()),
            ("Renamed", "New description")
        );
        assert_eq!(detail.review_requests, ["core"]);
        let inbox = fixture.desk.sync_inbox().await.unwrap();
        assert_eq!(inbox.prs[0].review_requests, ["core"]);
    }

    #[tokio::test]
    async fn checks_and_merge_methods_read_as_github_has_them() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let check = PrCheck {
            name: "test".into(),
            bucket: "fail".into(),
            state: "FAILURE".into(),
            ..PrCheck::default()
        };
        fixture.github.put_checks(26, vec![check.clone()]);
        let squash_only = MergeOptions {
            squash: true,
            default_method: MergeMethod::Squash,
            ..MergeOptions::default()
        };
        fixture.github.put_merge_options(squash_only.clone());

        assert_eq!(fixture.desk.checks(26).await.unwrap(), [check]);
        assert!(fixture.desk.checks(27).await.unwrap().is_empty());
        assert_eq!(fixture.desk.merge_options().await.unwrap(), squash_only);
    }
}
