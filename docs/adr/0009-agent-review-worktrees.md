---
status: accepted
---

# Agent reviews run in a Review worktree of their own

Supersedes, for agent reviews only, ADR 0008 point 2 (they no longer wait for
Check out), its point on every PR thread running in the PR's worktree, and its
consequence that an agent review and a re-run need the PR checked out.

Under ADR 0008 an agent review ran in the PR's worktree or the Stack worktree.
That made a review wait for a Check out nobody wanted, moved the reviewer's
worktree to the PR's head when the prompt was written, and, for a stack,
switched the Stack worktree to the top branch and held it while the agent
worked. The prompt also carried the PR's patch and its changed files in full,
which filled the agent's context before it had read anything.

1. **Every agent review gets a Review worktree.**
   `review_prepare_agent_review_worktree(id)` makes
   `<home>/worktrees-review/<repository>/<run id>`, detached at the head under
   review: the PR's, or a stack's top, which holds the commits of the PRs
   below it. It makes no branch, and no PR has to be checked out. The
   reviewer's PR and Stack worktrees are never read, moved or switched by a
   review.

2. **It is removed when the run ends.** `record_agent_review_result` removes
   it on every outcome, with whatever the agent wrote or committed there, and
   the prompt says so. Making one first sweeps the folders of runs that are
   neither queued nor running, which is what a crash leaves.

3. **Setup runs only for "Run tests".** A new worktree has no installed
   dependencies. With that focus area chosen, the repository's setup command
   runs there before the thread starts, and the prompt names it. Otherwise
   the agent is told dependencies are missing.

4. **The thread is filed under the PR with no worktree.**
   `review_agent_review_started` records the thread and writes its PR link
   with `checkout_path` empty, before the first turn. The sidebar files the
   review, not the thread (`review/agentReviewFiling.ts`): under the PR's
   worktree row when one is drawn (its managed PR worktree, the Stack
   worktree holding it, or a worktree on its branch), else in the
   repository's Agent reviews group. The row shows from the moment the run
   is queued, says "Review #N" with its status, and opens the thread once
   there is one. The Review worktree itself is never a sidebar row
   (`WorktreeEntry::is_review_worktree`). The thread stays readable and is
   left out of the threads Ask agent and Hand to agent offer to continue: it
   has nowhere to run.

5. **The prompt names what to read, not the source.** It gives each PR's base
   and head commits and its changed files with their line counts, and the
   agent runs `git diff` in the worktree. A re-run is given the last reviewed
   head and the new one.

## Considered and rejected

- **A temporary worktree only when the PR is not checked out.** Two routes
  again, with different rules for what the agent may leave behind.
- **The existing temporary worktree (`codex/tmp-*`).** It makes a branch in
  the user's repository and is never removed automatically (ADR 0005).
- **Keep it until the PR closes or the thread is archived.** Follow-up turns
  would work, at one worktree per run on disk.
- **Always run setup.** The common review reads and does not build; it would
  wait on an install it never uses.

## Consequences

- Work an agent does in a review is discarded. Anything worth keeping has to
  be a Finding. ADR 0007's "nothing discards work" still holds for PR and
  Stack worktrees.
- A follow-up turn on a finished review thread has no directory to run in.
- While a run is going its worktree shows in `git worktree list`, locked with
  the reason `pingex agent review`.
- Starting a review costs a `git worktree add` of the whole tree, and with
  "Run tests" the setup command, up to its 20 minute limit.
