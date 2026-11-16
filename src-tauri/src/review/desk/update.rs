//! Update: bring a checked-out PR, or every open PR of its stack, level with
//! GitHub when the user asks. Update only ever fast-forwards, by the same
//! rules Check out moves a worktree by (`follow_head`, `catch_up_branches`),
//! except that it also moves adopted worktrees and the main clone, which
//! Pingex never moves on its own (ADR 0008). What it can't move it leaves
//! where it is, and the checkouts it returns say why (`UpdateBlocker`).
//!
//! It reads the PR heads from the last inbox sync, so the frontend syncs
//! the inbox first. `fetch_checkout_heads` keeps the counts honest between
//! updates.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use super::check_out::Move;
use super::{pr_number, ReviewDesk};
use crate::git::{checkouts as git, objects};
use crate::review::checkout_types::{
    CheckOutOutcome, CheckoutSync, MovedBranch, PrCheckout, UpdateOutcome,
};
use crate::review::types::PrStack;
use crate::storage;

impl ReviewDesk {
    /// Update PR `number`'s checkout: a lone PR's worktree, or for a stack's
    /// PR, the stack's worktree and every open PR's git branch.
    pub(crate) async fn update_checkout(&self, number: i64) -> Result<UpdateOutcome, String> {
        pr_number(number)?;
        let row = self
            .live_row(number)
            .await?
            .ok_or_else(|| format!("Check out #{number} first"))?;
        if row.stack_number.is_some() {
            if let Some(stack) = self.stack_of(number).await? {
                return self.update_stack(stack).await;
            }
        }
        let target = self.target_for(number).await?;
        let (dir, head) = (row.path.clone(), target.head_sha.clone());
        let before = self
            .blocking("Fetching the pull request failed", move |desk| {
                desk.ensure_commit(number, &head)?;
                git::head_of(&desk.host, Path::new(&dir))
            })
            .await?;
        let checkout = self
            .synced(row, Some(&target.head_sha), Move::Explicit)
            .await?;
        let moved = match (before, checkout.head_sha.clone()) {
            (Some(from), Some(to)) if from != to => {
                let branch = checkout
                    .git_branch
                    .clone()
                    .unwrap_or_else(|| target.head_ref.clone());
                self.gained(&from, &to).await?.map(|commits| MovedBranch {
                    number,
                    branch,
                    commits,
                })
            }
            _ => None,
        };
        Ok(UpdateOutcome {
            checkouts: vec![checkout],
            moved: moved.into_iter().collect(),
            kept: Vec::new(),
        })
    }

    async fn update_stack(&self, stack: PrStack) -> Result<UpdateOutcome, String> {
        let input = self.stack_input(&stack).await?;
        let open: Vec<(i64, String)> = input
            .open_prs()
            .iter()
            .map(|pr| (pr.number, pr.head_ref.clone()))
            .collect();
        let before = self.branch_tips(&open).await?;
        let kept = match self.check_out_stack_as(input, Move::Explicit).await? {
            CheckOutOutcome::CheckedOut { kept, .. } => kept,
            CheckOutOutcome::BranchInUse { branch, path, .. } => {
                return Err(format!("{branch} is checked out in {path}"));
            }
        };
        let after = self.branch_tips(&open).await?;
        let mut moved = Vec::new();
        for (number, branch) in &open {
            if let (Some(Some(from)), Some(Some(to))) = (before.get(branch), after.get(branch)) {
                if from != to {
                    if let Some(commits) = self.gained(from, to).await? {
                        moved.push(MovedBranch {
                            number: *number,
                            branch: branch.clone(),
                            commits,
                        });
                    }
                }
            }
        }
        let numbers: HashSet<i64> = open.iter().map(|(number, _)| *number).collect();
        let checkouts: Vec<PrCheckout> = self
            .pr_checkouts()
            .await?
            .into_iter()
            .filter(|checkout| numbers.contains(&checkout.number))
            .collect();
        // The catch-up refuses the branch the worktree is on, which the
        // worktree's fast-forward then moves, or which its checkout's
        // blocker explains; only the other branches are kept.
        let explained: HashSet<&str> = checkouts
            .iter()
            .filter(|checkout| {
                checkout.on_pr_branch
                    || matches!(checkout.sync, CheckoutSync::UpToDate | CheckoutSync::Ahead)
            })
            .filter_map(|checkout| open.iter().find(|(number, _)| *number == checkout.number))
            .map(|(_, branch)| branch.as_str())
            .collect();
        let kept = kept
            .into_iter()
            .filter(|kept| !explained.contains(kept.branch.as_str()))
            .collect();
        Ok(UpdateOutcome {
            checkouts,
            moved,
            kept,
        })
    }

    /// The local tip of each git branch in `prs`.
    async fn branch_tips(
        &self,
        prs: &[(i64, String)],
    ) -> Result<HashMap<String, Option<String>>, String> {
        let branches: Vec<String> = prs.iter().map(|(_, branch)| branch.clone()).collect();
        self.blocking("Reading the stack's branches failed", move |desk| {
            branches
                .into_iter()
                .map(|branch| {
                    let tip = git::branch_tip(&desk.host, desk.dir(), &branch)?;
                    Ok((branch, tip))
                })
                .collect()
        })
        .await
    }

    /// The commits `to` has that `from` lacks.
    async fn gained(&self, from: &str, to: &str) -> Result<Option<i64>, String> {
        let (from, to) = (from.to_string(), to.to_string());
        self.blocking("Counting the new commits failed", move |desk| {
            Ok(git::ahead_behind(&desk.host, desk.dir(), &from, &to)
                .ok()
                .map(|(ahead, _)| ahead))
        })
        .await
    }

    /// Fetch the head of each checked-out PR whose head, as of the last inbox
    /// sync, is not in the repository yet, so its checkout can count how far
    /// behind it is. Moves nothing and writes no rows; does nothing at all
    /// when every head is here. Returns the PRs it fetched.
    pub(crate) async fn fetch_checkout_heads(&self) -> Result<Vec<i64>, String> {
        let rows = storage::read_checkouts(&self.database, &self.repo_key()).await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let heads: HashMap<i64, String> = self
            .inbox_snapshot()
            .await?
            .into_iter()
            .map(|pr| (pr.number, pr.head_sha))
            .collect();
        let wanted: Vec<(i64, String)> = rows
            .iter()
            .filter_map(|row| Some((row.pr_number, heads.get(&row.pr_number)?.clone())))
            .filter(|(_, head)| !head.is_empty())
            .collect();
        self.blocking("Fetching pull requests failed", move |desk| {
            let mut missing = Vec::new();
            for (number, head) in wanted {
                if !git::has_commit(&desk.host, desk.dir(), &head)? && !missing.contains(&number) {
                    missing.push(number);
                }
            }
            if missing.is_empty() {
                return Ok(missing);
            }
            let numbers = missing
                .iter()
                .map(|number| pr_number(*number))
                .collect::<Result<Vec<_>, _>>()?;
            let slug = desk.github.repo()?;
            let remote = objects::remote_for_slug(&desk.host, desk.dir(), &slug)?
                .ok_or_else(|| format!("No remote in this repository points at {slug}"))?;
            objects::fetch_pr_heads(&desk.host, desk.dir(), &remote, &numbers)?;
            Ok(missing)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::stack_support::StackFixture;
    use super::super::test_support::fixture;
    use crate::review::checkout_types::{CheckoutSync, UpdateBlocker};
    use crate::review::types::InboxPr;

    #[tokio::test]
    async fn a_moved_pr_is_not_fetched_until_its_head_is_then_behind() {
        let Some(stack) = StackFixture::new().await else {
            return;
        };
        let before = stack.checked_out().await.head_sha;
        // A teammate's clone: the new head is on GitHub only.
        let head = stack.teammate_pushes(418, "feat/maki");
        stack.relist(418, &head);
        stack.desk().sync_inbox().await.unwrap();

        let unknown = stack.desk().pr_checkout(418).await.unwrap().unwrap();
        assert_eq!(unknown.sync, CheckoutSync::NotFetched);
        assert_eq!(unknown.update_blocker, None);

        assert_eq!(
            stack.desk().fetch_checkout_heads().await.unwrap(),
            vec![418]
        );
        let behind = stack.desk().pr_checkout(418).await.unwrap().unwrap();
        assert_eq!((behind.sync, behind.behind), (CheckoutSync::Behind, 1));
        assert_eq!(behind.head_sha, before);

        // Every head is here now: nothing to fetch.
        assert!(stack
            .desk()
            .fetch_checkout_heads()
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    async fn update_fast_forwards_a_clean_worktree_and_counts_the_new_commits() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(5, "feature", "src/lib.rs");
        fixture.check_out(5).await;
        let second = fixture.github_moves(5, "feature");
        fixture.relist(&InboxPr {
            head_sha: second.clone(),
            ..pr.clone()
        });
        fixture.desk.sync_inbox().await.unwrap();

        let outcome = fixture.desk.update_checkout(5).await.unwrap();

        assert_eq!(outcome.moved.len(), 1);
        assert_eq!((outcome.moved[0].number, outcome.moved[0].commits), (5, 1));
        let [checkout] = outcome.checkouts.as_slice() else {
            panic!("one checkout");
        };
        assert_eq!(checkout.head_sha.as_deref(), Some(second.as_str()));
        assert_eq!(checkout.sync, CheckoutSync::UpToDate);

        let again = fixture.desk.update_checkout(5).await.unwrap();
        assert!(again.moved.is_empty());
    }

    #[tokio::test]
    async fn update_leaves_uncommitted_changes_and_local_commits_and_says_why() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_pr(5, "feature", "src/lib.rs");
        let path = fixture.check_out(5).await.path;
        let dir = Path::new(&path);
        std::fs::write(dir.join("scratch.txt"), "mine").unwrap();
        let second = fixture.github_moves(5, "feature");
        fixture.relist(&InboxPr {
            head_sha: second,
            ..pr.clone()
        });
        fixture.desk.sync_inbox().await.unwrap();

        let dirty = fixture.desk.update_checkout(5).await.unwrap();
        assert!(dirty.moved.is_empty());
        assert_eq!(dirty.checkouts[0].sync, CheckoutSync::Behind);
        assert_eq!(
            dirty.checkouts[0].update_blocker,
            Some(UpdateBlocker::Dirty)
        );
        assert!(dir.join("scratch.txt").exists());

        fixture.repo.git_in(dir, &["add", "scratch.txt"]);
        fixture.repo.git_in(dir, &["commit", "-q", "-m", "mine"]);
        let diverged = fixture.desk.update_checkout(5).await.unwrap();
        assert!(diverged.moved.is_empty());
        assert_eq!(diverged.checkouts[0].sync, CheckoutSync::Diverged);
        assert_eq!(
            diverged.checkouts[0].update_blocker,
            Some(UpdateBlocker::LocalCommits)
        );
    }

    #[tokio::test]
    async fn update_moves_an_adopted_worktree_that_check_out_leaves() {
        let Some(fixture) = fixture().await else {
            return;
        };
        let pr = fixture.open_my_pr(8, "feature", "src/lib.rs");
        let place = fixture.repo.repo.parent().unwrap().join("mine");
        fixture
            .repo
            .git(&["worktree", "add", "-q", place.to_str().unwrap(), "feature"]);
        fixture.check_out_now(8).await;
        let path = place.display().to_string();
        let adopted = fixture.desk.adopt_worktree(8, path).await.unwrap();
        assert!(adopted.adopted);

        let second = fixture.github_moves(8, "feature");
        fixture.relist(&InboxPr {
            head_sha: second.clone(),
            ..pr.clone()
        });
        let stayed = fixture.check_out(8).await;
        assert_eq!(stayed.head_sha.as_deref(), Some(pr.head_sha.as_str()));
        assert_eq!(stayed.update_blocker, None);

        let outcome = fixture.desk.update_checkout(8).await.unwrap();
        assert_eq!(outcome.moved.len(), 1);
        assert_eq!(
            outcome.checkouts[0].head_sha.as_deref(),
            Some(second.as_str())
        );
        assert!(outcome.checkouts[0].adopted);
    }

    #[tokio::test]
    async fn update_moves_each_branch_of_a_stack_that_can_fast_forward() {
        let Some(stack) = StackFixture::new().await else {
            return;
        };
        stack.checked_out().await;
        let bottom = stack.teammate_pushes(412, "feat/driver");
        stack.relist(412, &bottom);
        let top = stack.teammate_pushes(418, "feat/maki");
        stack.relist(418, &top);
        stack.list_stack();
        stack.desk().sync_inbox().await.unwrap();

        let outcome = stack.desk().update_checkout(418).await.unwrap();

        let mut moved: Vec<i64> = outcome.moved.iter().map(|moved| moved.number).collect();
        moved.sort_unstable();
        assert_eq!(moved, vec![412, 418]);
        assert!(outcome.kept.is_empty(), "{:?}", outcome.kept);
        assert_eq!(stack.tip("feat/driver"), bottom);
        assert_eq!(stack.tip("feat/maki"), top);
        assert_eq!(outcome.checkouts.len(), 3);
        assert!(outcome
            .checkouts
            .iter()
            .all(|checkout| checkout.sync == CheckoutSync::UpToDate));
    }

    #[tokio::test]
    async fn update_keeps_a_stack_branch_with_commits_of_its_own() {
        let Some(stack) = StackFixture::new().await else {
            return;
        };
        stack.checked_out().await;
        stack.git(&["switch", "-q", "feat/claude"]);
        stack.git(&["commit", "-q", "--allow-empty", "-m", "mine"]);
        stack.git(&["switch", "-q", "main"]);
        let local = stack.tip("feat/claude");
        let head = stack.teammate_pushes(415, "feat/claude");
        stack.relist(415, &head);
        stack.list_stack();
        stack.desk().sync_inbox().await.unwrap();

        let outcome = stack.desk().update_checkout(418).await.unwrap();

        assert!(outcome.moved.is_empty());
        assert_eq!(outcome.kept.len(), 1);
        assert_eq!(outcome.kept[0].branch, "feat/claude");
        assert_eq!(stack.tip("feat/claude"), local);
        let claude = outcome
            .checkouts
            .iter()
            .find(|checkout| checkout.number == 415)
            .unwrap();
        assert_eq!(claude.update_blocker, Some(UpdateBlocker::LocalCommits));
    }
}
