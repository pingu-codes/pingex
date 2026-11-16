// What a checked-out PR's standing against GitHub says, in words: one place
// for the copy every surface shows (badge, PR page, inbox, Stack page, the
// Update toast).

import type { PrCheckout, UpdateBlocker } from "$lib/types";
import { plural } from "$lib/utils/format";

type Standing = Pick<PrCheckout, "sync" | "behind" | "ahead" | "updateBlocker">;

/** GitHub has commits the checkout lacks, so Update has something to do. */
export function hasNewCommits(checkout: Standing): boolean {
  return checkout.sync === "behind" || checkout.sync === "notFetched" || checkout.sync === "diverged";
}

/** Update can bring the checkout level with the PR now. */
export function canUpdate(checkout: Standing): boolean {
  return hasNewCommits(checkout) && checkout.updateBlocker === null;
}

/** The checkout against the PR's head, as a short line; `where` names the
 *  head ("the PR", or "GitHub" on the Stack page). */
export function syncLine(checkout: Standing, where = "the PR"): string {
  switch (checkout.sync) {
    case "upToDate":
      return `Up to date with ${where}`;
    case "behind":
      return `${plural(checkout.behind, "new commit")} on ${where}`;
    case "notFetched":
      return `New commits on ${where}`;
    case "ahead":
      return `${plural(checkout.ahead, "local commit")} not on ${where}`;
    case "diverged":
      return `${plural(checkout.behind, "new commit")} on ${where}, ${plural(checkout.ahead, "local commit")} not on it`;
  }
}

/** The short count for a chip: "3 behind", or "new" when not fetched yet. */
export function behindLabel(checkout: Standing): string | null {
  if (checkout.sync === "notFetched") return "new commits";
  if (checkout.sync === "behind" || checkout.sync === "diverged") return `${checkout.behind} behind`;
  return null;
}

/** What Update would bring in, for its button: "2 new commits". */
export function newCommitsLabel(checkout: Standing): string {
  return checkout.sync === "notFetched" ? "new commits" : plural(checkout.behind, "new commit");
}

/** Why Update leaves the checkout where it is. */
export function blockerLine(blocker: UpdateBlocker, checkout: Pick<PrCheckout, "ahead">): string {
  switch (blocker) {
    case "dirty":
      return "Commit or stash your changes first";
    case "localCommits":
      return checkout.ahead === 1
        ? "Your local commit isn't on the PR: rebase it in the worktree"
        : `Your ${checkout.ahead} local commits aren't on the PR: rebase them in the worktree`;
    case "offPrBranch":
      return "The worktree is on another branch";
    case "detached":
      return "The worktree isn't on a branch";
    case "rebaseInProgress":
      return "A rebase is stopped here: continue or abort it first";
  }
}

/** What Update would do, for a tooltip: why it can't, or what it brings in. */
export function updateHint(checkout: Standing): string {
  if (!hasNewCommits(checkout)) return syncLine(checkout);
  if (checkout.updateBlocker) return blockerLine(checkout.updateBlocker, checkout);
  return checkout.sync === "notFetched"
    ? "Fetch the PR's new commits and fast-forward to them"
    : `Fast-forward ${plural(checkout.behind, "new commit")} from the PR`;
}
