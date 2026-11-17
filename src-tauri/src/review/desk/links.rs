//! The PR link on threads: which PR a thread is about, and where it started
//! (worktree, git branch, start commit).
//!
//! Every PR thread a person starts runs in the PR's worktree, so `link_thread`
//! links only a checked-out PR. An agent review's thread is linked by its
//! run instead, with no worktree (`agent_reviews::agent_review_started`). The PR decides where the sidebar groups a thread; the
//! worktree decides where it runs. "Move to PR" changes only the PR, never
//! the recorded start.

use std::path::Path;

use super::check_out::Move;
use super::ReviewDesk;
use crate::git::{checkouts as git, objects};
use crate::review::checkout_types::BranchProgress;
use crate::storage::{self, PrLink};
use crate::util::time::unix_secs;

/// A new link, and whether making it moved the worktree's HEAD.
pub(crate) struct NewLink {
    pub(crate) link: PrLink,
    /// The worktree fast-forwarded to the PR's head, so start tips recorded
    /// before the link no longer say where the thread started.
    pub(crate) moved: bool,
}

impl ReviewDesk {
    /// Record that `thread_id` is about PR `number`, starting from its
    /// worktree, brought level with the PR where that is safe. Refused for a
    /// PR that is not checked out.
    pub(crate) async fn link_thread(
        &self,
        thread_id: String,
        number: i64,
    ) -> Result<NewLink, String> {
        let target = self.target_for(number).await?;
        let before = self.pr_checkout(number).await?;
        let state = self
            .synced_pr_checkout(number, Some(target.head_sha.clone()), Move::Auto)
            .await?
            .ok_or_else(|| format!("Check out #{number} first"))?;
        let moved = before.is_some_and(|before| before.head_sha != state.head_sha);
        let link = PrLink {
            thread_id,
            repo_key: self.repo_key(),
            pr_number: number,
            mine: target.mine,
            checkout_path: Some(state.path),
            git_branch: state.git_branch.or(Some(target.head_ref)),
            start_sha: state.head_sha.or(Some(target.head_sha)),
            created_at: unix_secs(),
            closed_at: None,
        };
        storage::write_pr_link(&self.database, &link).await?;
        Ok(NewLink { link, moved })
    }

    /// File `thread_id` under open PR `number` instead, or under no PR.
    /// Whether the new PR is mine comes from GitHub.
    pub(crate) async fn move_thread_to_pr(
        &self,
        thread_id: String,
        number: Option<i64>,
    ) -> Result<(), String> {
        let Some(number) = number else {
            return storage::delete_pr_link(&self.database, &thread_id).await;
        };
        self.link(&thread_id).await?;
        let mine = self
            .blocking("Reading the pull request failed", move |desk| {
                let inbox = desk.github.inbox()?;
                let pr = inbox
                    .prs
                    .iter()
                    .find(|pr| pr.number == number)
                    .ok_or_else(|| format!("#{number} is not an open pull request"))?;
                Ok(pr.author == inbox.viewer)
            })
            .await?;
        storage::move_pr_link(&self.database, &thread_id, number, mine).await
    }

    async fn link(&self, thread_id: &str) -> Result<PrLink, String> {
        storage::read_pr_link(&self.database, thread_id)
            .await?
            .ok_or_else(|| "This thread is not filed under a pull request".to_string())
    }

    /// The git branch a link's thread works on: its worktree's as stored now,
    /// else what was recorded when it started. A link written before review
    /// checkouts became worktrees recorded the PR's branch, which the thread
    /// was never on.
    async fn working_branch(&self, link: &PrLink) -> Result<Option<String>, String> {
        let stored = storage::read_checkout(&self.database, &link.repo_key, link.pr_number).await?;
        Ok(stored
            .filter(|stored| Some(&stored.path) == link.checkout_path.as_ref())
            .and_then(|stored| stored.git_branch)
            .or_else(|| link.git_branch.clone()))
    }

    /// The tip of `branch`: the local branch, else the PR head.
    fn tip(&self, link: &PrLink, branch: Option<&str>) -> Result<Option<String>, String> {
        if let Some(branch) = branch {
            if let Some(tip) = git::branch_tip(&self.host, self.dir(), branch)? {
                return Ok(Some(tip));
            }
        }
        let number = super::pr_number(link.pr_number)?;
        objects::resolve(&self.host, self.dir(), &objects::head_ref(number))
    }

    /// How far the thread's git branch has moved since its start commit.
    pub(crate) async fn branch_progress(
        &self,
        thread_id: String,
    ) -> Result<BranchProgress, String> {
        let link = self.link(&thread_id).await?;
        let branch = self.working_branch(&link).await?;
        self.blocking("Reading the git branch failed", move |desk| {
            let start = link
                .start_sha
                .clone()
                .ok_or_else(|| "This thread has no start commit".to_string())?;
            let tip = desk.tip(&link, branch.as_deref())?;
            let (ahead, behind) = match &tip {
                Some(tip) => git::ahead_behind(&desk.host, desk.dir(), &start, tip)?,
                None => (0, 0),
            };
            Ok(BranchProgress {
                start_sha: start,
                tip_sha: tip,
                ahead,
                behind,
            })
        })
        .await
    }

    /// Check out the thread's start commit (`start`) or its git branch's tip
    /// in the thread's checkout. Refused when that checkout has changes, or
    /// when moving would strand commits that are on no branch.
    pub(crate) async fn check_out_thread_commit(
        &self,
        thread_id: String,
        start: bool,
    ) -> Result<(), String> {
        let link = self.link(&thread_id).await?;
        let path = link
            .checkout_path
            .clone()
            .ok_or_else(|| "This thread started without a checkout".to_string())?;
        let branch = self.working_branch(&link).await?;
        self.blocking("Checking out failed", move |desk| {
            let dir = Path::new(&path);
            if !git::is_linked_worktree(&desk.host, dir)? {
                return Err("This thread ran in the repository's main clone, which is not moved".to_string());
            }
            if !git::is_clean(&desk.host, dir)? {
                return Err("The checkout has uncommitted changes".to_string());
            }
            if git::branch_of(&desk.host, dir)?.is_none() {
                let branch_ref = branch.as_ref().map(|name| format!("refs/heads/{name}"));
                let mut kept: Vec<&str> = branch_ref.iter().map(String::as_str).collect();
                kept.extend(link.start_sha.as_deref());
                if git::commits_outside(&desk.host, dir, &["HEAD"], &kept)? > 0 {
                    return Err("This checkout has commits on no branch. Put them on a branch first, so they aren't lost".to_string());
                }
            }
            match (&branch, start) {
                (Some(name), false)
                    if git::branch_tip(&desk.host, desk.dir(), name)?.is_some() =>
                {
                    git::switch_branch(&desk.host, desk.dir(), dir, name)
                }
                _ => {
                    let sha = if start {
                        link.start_sha.clone()
                    } else {
                        desk.tip(&link, branch.as_deref())?
                    }
                    .ok_or_else(|| "That commit is not in this repository".to_string())?;
                    git::detach_at(&desk.host, desk.dir(), dir, &sha)
                }
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::{fixture, VIEWER};
    use crate::review::checkout_types::CheckOutOutcome;
    use crate::review::types::InboxPr;

    #[tokio::test]
    async fn a_thread_records_the_pr_and_the_worktree_it_started_in() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(31, "feature", "src/lib.rs");
        fixture.desk.sync_inbox().await.unwrap();

        let refused = fixture.desk.link_thread("early".into(), 31).await;
        assert!(refused.is_err(), "a PR thread runs in the worktree");

        let path = fixture.check_out(31).await.path;
        let tests = fixture.desk.link_thread("tests".into(), 31).await.unwrap();

        assert!(!tests.moved);
        let tests = tests.link;
        assert_eq!(tests.checkout_path.as_deref(), Some(path.as_str()));
        assert_eq!(tests.git_branch.as_deref(), Some("pr/31"));
        assert_eq!(tests.start_sha.as_deref(), Some(pr.head_sha.as_str()));
        assert!(!tests.mine);
        let links = crate::storage::read_pr_links(&fixture.desk.database)
            .await
            .unwrap();
        let ids: Vec<&str> = links.iter().map(|link| link.thread_id.as_str()).collect();
        assert_eq!(ids, ["tests"]);
    }

    #[tokio::test]
    async fn a_link_that_catches_the_worktree_up_says_it_moved() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(36, "feature", "src/lib.rs");
        fixture.check_out(36).await;
        let second = fixture.push_to_pr(36, "feature", "src/two.rs");
        fixture.relist(&InboxPr {
            head_sha: second.clone(),
            ..pr
        });
        fixture.desk.sync_inbox().await.unwrap();

        let made = fixture.desk.link_thread("t".into(), 36).await.unwrap();

        assert!(made.moved);
        assert_eq!(made.link.start_sha.as_deref(), Some(second.as_str()));
    }

    #[tokio::test]
    async fn a_sync_corrects_a_link_when_the_viewer_changes() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(32, "feature", "src/lib.rs");
        fixture.check_out(32).await;
        let link = fixture.desk.link_thread("t".into(), 32).await.unwrap().link;
        assert!(!link.mine);
        fixture.desk.sync_inbox().await.unwrap();

        crate::review::provider::GitHubProvider::switch_account(&*fixture.github, &pr.author)
            .unwrap();
        let inbox = fixture.desk.sync_inbox().await.unwrap();

        assert!(inbox.events.is_empty(), "the same PRs: nothing happened");
        let links = crate::storage::read_pr_links(&fixture.desk.database)
            .await
            .unwrap();
        assert!(links[0].mine);
    }

    #[tokio::test]
    async fn moving_a_thread_to_another_pr_keeps_its_recorded_start() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.open_pr(32, "feature", "src/lib.rs");
        let mut my_pr = fixture.open_pr(40, "mine", "src/mine.rs");
        my_pr.author = VIEWER.to_string();
        fixture.github.put_pr(my_pr);
        fixture.check_out(32).await;
        let before = fixture.desk.link_thread("t".into(), 32).await.unwrap().link;

        fixture
            .desk
            .move_thread_to_pr("t".into(), Some(40))
            .await
            .unwrap();

        let after = crate::storage::read_pr_links(&fixture.desk.database)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(after.pr_number, 40);
        assert!(after.mine);
        assert_eq!(
            (
                after.checkout_path,
                after.git_branch,
                after.start_sha,
                after.created_at
            ),
            (
                before.checkout_path,
                before.git_branch,
                before.start_sha,
                before.created_at
            )
        );

        assert!(fixture
            .desk
            .move_thread_to_pr("t".into(), Some(77))
            .await
            .is_err());
        fixture
            .desk
            .move_thread_to_pr("t".into(), None)
            .await
            .unwrap();
        assert!(crate::storage::read_pr_links(&fixture.desk.database)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn the_branch_chip_counts_how_far_the_git_branch_moved_and_returns_to_the_start() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(33, "feature", "src/lib.rs");
        let path = fixture.check_out(33).await.path;
        fixture.desk.link_thread("t".into(), 33).await.unwrap();
        let dir = std::path::Path::new(&path);
        std::fs::write(dir.join("more.rs"), "more").unwrap();
        fixture.repo.git_in(dir, &["add", "more.rs"]);
        fixture.repo.git_in(dir, &["commit", "-q", "-m", "more"]);
        let tip = fixture.repo.git_in(dir, &["rev-parse", "HEAD"]);

        let progress = fixture.desk.branch_progress("t".into()).await.unwrap();
        assert_eq!(progress.start_sha, pr.head_sha);
        assert_eq!(progress.tip_sha.as_deref(), Some(tip.as_str()));
        assert_eq!((progress.ahead, progress.behind), (1, 0));

        fixture
            .desk
            .check_out_thread_commit("t".into(), true)
            .await
            .unwrap();
        assert_eq!(
            fixture.repo.git_in(dir, &["rev-parse", "HEAD"]),
            pr.head_sha
        );
        fixture
            .desk
            .check_out_thread_commit("t".into(), false)
            .await
            .unwrap();
        assert_eq!(
            fixture.repo.git_in(dir, &["branch", "--show-current"]),
            "pr/33"
        );
        assert_eq!(fixture.repo.git_in(dir, &["rev-parse", "HEAD"]), tip);
    }

    #[tokio::test]
    async fn the_branch_chip_never_moves_the_main_clone() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.open_my_pr(35, "feature", "src/lib.rs");
        fixture.repo.switch("feature");
        let CheckOutOutcome::BranchInUse {
            path, main_clone, ..
        } = fixture.check_out_now(35).await
        else {
            panic!("the branch is in use in the main clone");
        };
        assert!(main_clone);
        fixture.desk.adopt_worktree(35, path).await.unwrap();
        let link = fixture.desk.link_thread("t".into(), 35).await.unwrap().link;
        assert!(link.checkout_path.is_some(), "{link:?}");
        fixture.repo.commit("src/more.rs", "more", "more");

        let refused = fixture.desk.check_out_thread_commit("t".into(), true).await;

        assert!(refused.is_err());
        assert_eq!(fixture.repo.git(&["branch", "--show-current"]), "feature");
    }

    #[tokio::test]
    async fn the_branch_chip_will_not_strand_commits_made_on_no_branch() {
        let Some(fixture) = fixture().await else {
            return;
        };
        fixture.open_pr(34, "feature", "src/lib.rs");
        let path = fixture.check_out(34).await.path;
        fixture.desk.link_thread("t".into(), 34).await.unwrap();
        let dir = std::path::Path::new(&path);
        fixture
            .desk
            .check_out_thread_commit("t".into(), true)
            .await
            .unwrap();
        std::fs::write(dir.join("detached.rs"), "work").unwrap();
        fixture.repo.git_in(dir, &["add", "detached.rs"]);
        fixture
            .repo
            .git_in(dir, &["commit", "-q", "-m", "detached"]);
        let committed = fixture.repo.git_in(dir, &["rev-parse", "HEAD"]);

        for start in [true, false] {
            let error = fixture
                .desk
                .check_out_thread_commit("t".into(), start)
                .await
                .unwrap_err();
            assert!(error.contains("no branch"), "{error}");
        }

        assert_eq!(fixture.repo.git_in(dir, &["rev-parse", "HEAD"]), committed);
    }
}
