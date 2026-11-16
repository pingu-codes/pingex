//! One PR under review: its detail and the review written on it. The typed
//! pending review joins this file.

use super::ReviewDesk;
use crate::review::stack_types::PrBaseInput;
use crate::review::types::{CommentRef, PrDetail, PrSummary, ReviewSubmission};

impl ReviewDesk {
    /// Open PRs, for moving a thread onto one.
    pub(crate) async fn list_prs(&self) -> Result<Vec<PrSummary>, String> {
        self.blocking("Pull-request listing failed", |desk| {
            desk.github.list_open_prs()
        })
        .await
    }

    /// The PR as GitHub has it, with how far its head is behind its base
    /// counted here (fetching either when the clone lacks it). The count is
    /// left out for a closed PR, and when the commits cannot be had.
    pub(crate) async fn pr_detail(&self, number: i64) -> Result<PrDetail, String> {
        self.blocking("Pull-request fetch failed", move |desk| {
            let mut detail = desk.github.pr_detail(number)?;
            let open = !matches!(detail.summary.state.as_str(), "CLOSED" | "MERGED");
            if open && !detail.head_sha.is_empty() && !detail.base_sha.is_empty() {
                detail.behind_by = desk.behind_one(&PrBaseInput {
                    number,
                    head_sha: detail.head_sha.clone(),
                    base_ref: detail.summary.base_ref.clone(),
                    base_sha: detail.base_sha.clone(),
                });
            }
            Ok(detail)
        })
        .await
    }

    /// Post one review with its inline comments.
    pub(crate) async fn submit_review(
        &self,
        number: i64,
        review: ReviewSubmission,
    ) -> Result<(), String> {
        self.blocking("Review submission failed", move |desk| {
            desk.github.submit_review(number, &review)
        })
        .await
    }

    /// Reply in an inline comment's thread at once, outside any review.
    pub(crate) async fn reply(
        &self,
        number: i64,
        comment_id: i64,
        body: String,
    ) -> Result<(), String> {
        self.blocking("Reply failed", move |desk| {
            desk.github.reply(number, comment_id, &body)
        })
        .await
    }

    pub(crate) async fn resolve_thread(&self, thread_id: String) -> Result<(), String> {
        self.blocking("Resolve failed", move |desk| {
            desk.github.resolve_thread(&thread_id)
        })
        .await
    }

    pub(crate) async fn unresolve_thread(&self, thread_id: String) -> Result<(), String> {
        self.blocking("Unresolve failed", move |desk| {
            desk.github.unresolve_thread(&thread_id)
        })
        .await
    }

    /// Replace the summary of the submitted review `review_id` (its node id).
    pub(crate) async fn edit_review_body(
        &self,
        review_id: String,
        body: String,
    ) -> Result<(), String> {
        self.blocking("Editing the review failed", move |desk| {
            desk.github.edit_review_body(&review_id, &body)
        })
        .await
    }

    pub(crate) async fn edit_comment(
        &self,
        comment: CommentRef,
        body: String,
    ) -> Result<(), String> {
        self.blocking("Editing the comment failed", move |desk| {
            desk.github.edit_comment(comment, &body)
        })
        .await
    }

    pub(crate) async fn delete_comment(&self, comment: CommentRef) -> Result<(), String> {
        self.blocking("Deleting the comment failed", move |desk| {
            desk.github.delete_comment(comment)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::fixture;
    use super::*;
    use crate::review::fake::Sent;
    use crate::review::types::{PendingComment, PrDetail, ReviewVerdict};

    #[tokio::test]
    async fn a_submitted_review_reaches_github_pinned_to_the_head_it_was_read_at() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(3, "feature", "src/lib.rs");
        let review = ReviewSubmission {
            verdict: ReviewVerdict::RequestChanges,
            body: "Two things".into(),
            commit_id: Some(pr.head_sha.clone()),
            comments: vec![PendingComment {
                path: "src/lib.rs".into(),
                line: 1,
                side: Some("RIGHT".into()),
                start_line: None,
                start_side: None,
                body: "Name this".into(),
            }],
            replies: vec![],
        };

        fixture.desk.submit_review(3, review.clone()).await.unwrap();

        assert_eq!(fixture.github.sent(), [Sent::Review { number: 3, review }]);
    }

    #[tokio::test]
    async fn comment_edits_name_the_collection_the_comment_lives_in() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture
            .desk
            .edit_comment(CommentRef::Review(5), "Better".into())
            .await
            .unwrap();
        fixture
            .desk
            .delete_comment(CommentRef::Conversation(6))
            .await
            .unwrap();
        assert_eq!(
            fixture.github.sent(),
            [
                Sent::EditComment {
                    comment: CommentRef::Review(5),
                    body: "Better".into()
                },
                Sent::DeleteComment(CommentRef::Conversation(6)),
            ]
        );
    }

    #[tokio::test]
    async fn a_pr_reads_back_as_github_has_it_and_an_unknown_one_is_an_error() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let detail = PrDetail {
            body: "Adds the desk".into(),
            head_sha: "c".repeat(40),
            ..PrDetail::default()
        };
        fixture.github.put_detail(8, detail.clone());
        assert_eq!(fixture.desk.pr_detail(8).await.unwrap(), detail);
        assert!(fixture.desk.pr_detail(9).await.is_err());
    }

    #[tokio::test]
    async fn a_thread_unresolves_and_a_review_summary_is_edited() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.desk.resolve_thread("PRRT_1".into()).await.unwrap();
        fixture
            .desk
            .unresolve_thread("PRRT_1".into())
            .await
            .unwrap();
        fixture
            .desk
            .edit_review_body("PRR_2".into(), "Clearer".into())
            .await
            .unwrap();
        assert_eq!(
            fixture.github.sent(),
            [
                Sent::ResolveThread("PRRT_1".into()),
                Sent::UnresolveThread("PRRT_1".into()),
                Sent::EditReviewBody {
                    review_id: "PRR_2".into(),
                    body: "Clearer".into()
                },
            ]
        );
    }

    #[tokio::test]
    async fn a_pr_s_detail_counts_how_far_behind_its_base_it_is() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(10, "feature", "src/lib.rs");
        fixture
            .repo
            .commit("other.rs", "pub fn other() {}\n", "main moves");
        fixture.repo.git(&["push", "-q", "origin", "main"]);
        let base_tip = fixture.repo.git(&["rev-parse", "main"]);
        let detail = |state: &str| PrDetail {
            summary: PrSummary {
                number: 10,
                state: state.into(),
                base_ref: "main".into(),
                ..PrSummary::default()
            },
            head_sha: pr.head_sha.clone(),
            base_sha: base_tip.clone(),
            ..PrDetail::default()
        };

        fixture.github.put_detail(10, detail("OPEN"));
        assert_eq!(fixture.desk.pr_detail(10).await.unwrap().behind_by, Some(1));

        fixture.github.put_detail(10, detail("MERGED"));
        assert_eq!(fixture.desk.pr_detail(10).await.unwrap().behind_by, None);

        // Commits nobody can fetch: unknown, and the PR still reads.
        fixture.github.put_detail(
            10,
            PrDetail {
                base_sha: "0123456789abcdef0123456789abcdef01234567".into(),
                summary: PrSummary {
                    base_ref: "no-such-branch".into(),
                    ..detail("OPEN").summary
                },
                ..detail("OPEN")
            },
        );
        assert_eq!(fixture.desk.pr_detail(10).await.unwrap().behind_by, None);
    }
}
