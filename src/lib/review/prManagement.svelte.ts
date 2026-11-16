// What the review page's PR menu (⋯) does: merge with the methods the
// repository allows, update the branch from its base, mark ready or convert
// to draft, edit the title and description, ask for reviewers, retarget,
// close and reopen, and start an agent review. The entries are
// `prMenuEntries`'; this runs them.
//
// - One action at a time, from the menu's click to GitHub's answer: a second
//   click while one asks or runs starts nothing, and the running entry says
//   what it is doing. Writes go through `PrUnderReview.write` under the "pr"
//   key, which re-reads the PR after; a refusal is its `error`, which the
//   page shows. Edit and Reviewers say a refusal in their dialogs.
// - Update branch merges the base into the PR's branch on GitHub, which
//   answers before it is done: the PR is read again after `UPDATE_SETTLE.ms`.
//   Not the checkout's Update, which brings a worktree up to GitHub. A PR in
//   a stack has none; its stack moves with Restack.
// - Start agent review is the inbox's, through `agentReviewHandlers`, and
//   needs the PR checked out (`CHECK_OUT_FIRST`).
//
// Construct it during component setup: it reads through `query`.

import { openDialog } from "$lib/app/dialogs.svelte";
import type { MenuEntry } from "$lib/components/actionMenu";
import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
import type { People } from "$lib/inbox/inbox";
import { inboxes } from "$lib/inbox/inboxStore.svelte";
import { ACTION_LABELS } from "$lib/review/actions";
import EditPrDialog from "$lib/review/EditPrDialog.svelte";
import { agentReviewHandlers } from "$lib/review/inboxAgentReviews";
import {
  inboxPrFromDetail,
  mergeConfirm,
  mergeEntries,
  mergeMethod,
  prActionOf,
  prMenuEntries,
  prState,
} from "$lib/review/prActions";
import type { PrUnderReview } from "$lib/review/prUnderReview.svelte";
import ReviewersDialog from "$lib/review/ReviewersDialog.svelte";
import { commands } from "$lib/services/homeRouting";
import { query } from "$lib/services/queryCache.svelte";
import BranchNameDialog from "$lib/stack/BranchNameDialog.svelte";
import type { PrDetail, PrEdit, Reviewer } from "$lib/types";

/** How long after Update branch the PR is read again: GitHub merges the
 *  base in behind its answer. */
export const UPDATE_SETTLE = { ms: 4000 };

export class PrManagement {
  readonly #review: PrUnderReview;
  readonly #checkoutHint: () => string | null;
  readonly #people: () => People;
  #asking = false;
  #running = $state<string | null>(null);
  readonly #options;

  constructor(options: {
    review: PrUnderReview;
    /** Why what needs the PR's worktree can't run yet (`CHECK_OUT_FIRST`). */
    checkoutHint: () => string | null;
    /** Who the inbox knows: Reviewers' suggestions. */
    people: () => People;
  }) {
    this.#review = options.review;
    this.#checkoutHint = options.checkoutHint;
    this.#people = options.people;
    this.#options = query("reviewMergeOptions", () => [this.#review.repoDir]);
  }

  /** The PR action running now, by its menu id (`merge` for any method). */
  get running(): string | null {
    return this.#running;
  }

  /** The PR is in a stack: GitHub lists it in one, or it sits on another
   *  open PR's branch. Its base comes in by Restack, not Update branch. */
  get inStack(): boolean {
    const repo = inboxes[this.#review.repoDir];
    const number = this.#review.number;
    if (repo?.stacks?.stacks.some((stack) => stack.prs.some((entry) => entry.number === number))) return true;
    const baseRef = this.#review.detail?.summary.baseRef;
    return !!baseRef && !!repo?.inbox?.prs.some((pr) => pr.number !== number && pr.headRef === baseRef);
  }

  get entries(): MenuEntry[] {
    const detail = this.#review.detail;
    if (!detail) return [];
    const options = this.#options.value;
    const state = prState(detail.summary);
    return prMenuEntries({
      state,
      isDraft: detail.summary.isDraft,
      baseRef: detail.summary.baseRef,
      merge: options ? mergeEntries(options) : null,
      canUpdateBranch: state === "open" && (detail.behindBy ?? 0) > 0 && !this.inStack,
      agentReviewHint: this.#checkoutHint(),
      running: this.#running,
    });
  }

  /** Run the menu's `id`. Nothing starts while another action asks or runs. */
  async run(id: string): Promise<void> {
    const detail = this.#review.detail;
    if (!detail || this.#asking || this.#running) return;
    this.#asking = true;
    try {
      await this.#run(id, detail);
    } finally {
      this.#asking = false;
    }
  }

  async #run(id: string, at: PrDetail): Promise<void> {
    const { repoDir, number } = this.#review;
    const method = mergeMethod(id);
    if (method) {
      if (await openDialog(ConfirmDialog, mergeConfirm(at.summary, method))) {
        await this.#write(id, () => commands.reviewMerge(repoDir, number, { method, headSha: at.headSha }));
      }
      return;
    }
    switch (id) {
      case "agentReview": {
        const pr = inboxes[repoDir]?.inbox?.prs.find((entry) => entry.number === number) ?? inboxPrFromDetail(at);
        await agentReviewHandlers(() => {}).startAgentReviews(repoDir, [pr]);
        return;
      }
      case "updateBranch":
        await this.#write(id, async () => {
          await commands.reviewUpdateBranch(repoDir, number, at.headSha);
          await new Promise((resolve) => setTimeout(resolve, UPDATE_SETTLE.ms));
        });
        return;
      case "ready":
        await this.#write(id, () => commands.reviewMarkReady(repoDir, number));
        return;
      case "draft":
        await this.#write(id, () => commands.reviewConvertToDraft(repoDir, number));
        return;
      case "reopen":
        await this.#write(id, () => commands.reviewReopen(repoDir, number));
        return;
      case "close":
        if (
          await openDialog(ConfirmDialog, {
            title: `Close #${number}?`,
            body: "The pull request closes without merging. It can be reopened from this menu.",
            confirmLabel: ACTION_LABELS.closePr,
          })
        )
          await this.#write(id, () => commands.reviewClose(repoDir, number));
        return;
      case "retarget": {
        const base = await openDialog(BranchNameDialog, {
          title: `Retarget #${number}`,
          subtitle: `Now into ${at.summary.baseRef}`,
          initial: at.summary.baseRef,
          label: "New base git branch",
          confirmLabel: ACTION_LABELS.retarget,
        });
        if (base) await this.#write(id, () => commands.reviewRetarget(repoDir, number, base));
        return;
      }
      case "edit":
        // The dialog says a refusal itself; the PR re-reads once a write lands.
        await openDialog(EditPrDialog, {
          number,
          title: at.summary.title,
          body: at.body,
          submit: (edit: PrEdit) => this.#saving(id, () => commands.reviewEditPr(repoDir, number, edit)),
        });
        return;
      case "reviewers":
        await openDialog(ReviewersDialog, {
          number,
          author: at.summary.author,
          requested: at.reviewRequests,
          people: this.#people(),
          submit: (add: Reviewer[], remove: Reviewer[]) =>
            this.#saving(id, () => commands.reviewSetReviewers(repoDir, number, add, remove)),
        });
        return;
    }
  }

  /** A write from the menu: its entry shows it running until GitHub answers
   *  and the PR is read again. */
  async #write(id: string, work: () => Promise<unknown>): Promise<boolean> {
    this.#running = prActionOf(id);
    try {
      return await this.#review.write(work, "pr");
    } finally {
      this.#running = null;
    }
  }

  /** A write from a dialog, which shows the refusal: it throws. */
  async #saving(id: string, work: () => Promise<unknown>): Promise<void> {
    this.#running = id;
    try {
      await work();
    } finally {
      this.#running = null;
    }
  }
}
