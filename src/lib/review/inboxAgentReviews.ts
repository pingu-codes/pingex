// The inbox's "Start agent review": the Start review dialog for one PR, and
// a review per PR, without asking, for a multi-select batch
// (`InboxHandlers.startAgentReviews`). An agent review brings its own
// throwaway worktree, so the PR need not be checked out.

import { openDialog } from "$lib/app/dialogs.svelte";
import type { InboxHandlers } from "$lib/inbox/handlers";
import { defaultRequest, enqueueAgentReview, reviewTarget } from "$lib/review/agentReviews.svelte";
import StartReviewDialog from "$lib/review/StartReviewDialog.svelte";
import { toastError, toaster, toastFailure } from "$lib/toaster";
import type { InboxPr } from "$lib/types";
import { errorMessage } from "$lib/utils/errors";

export function agentReviewHandlers(
  openPr: (repoDir: string, pr: InboxPr) => void,
): Required<Pick<InboxHandlers, "startAgentReviews">> {
  return {
    async startAgentReviews(repoDir, prs) {
      if (prs.length !== 1) {
        let queued = 0;
        for (const pr of prs) {
          try {
            await enqueueAgentReview(repoDir, defaultRequest([reviewTarget(repoDir, pr)]));
            queued++;
          } catch (cause) {
            toastError(`#${pr.number}: ${errorMessage(cause)}`);
          }
        }
        if (queued > 0) toaster.success({ title: `Queued ${queued} agent review${queued === 1 ? "" : "s"}` });
        return;
      }
      const [pr] = prs;
      try {
        const result = await openDialog(StartReviewDialog, {
          prs: [pr],
          targets: [reviewTarget(repoDir, pr)],
        });
        if (!result) return;
        if (result.kind === "open") {
          openPr(repoDir, pr);
          return;
        }
        await enqueueAgentReview(repoDir, result.request);
        toaster.success({ title: `Agent review queued on #${pr.number}` });
        openPr(repoDir, pr);
      } catch (cause) {
        toastFailure(cause);
      }
    },
  };
}
