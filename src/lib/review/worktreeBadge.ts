// What a PR's worktree badge says: its state and the lines of its tooltip, from
// where the backend found the PR (`PrCheckout`).

import { behindLabel, blockerLine, hasNewCommits, syncLine } from "$lib/review/checkoutSync";
import type { PrCheckout } from "$lib/types";
import { basename } from "$lib/utils/path";

/** On the PR's own branch, in a worktree on another one, or not checked out. */
export type BadgeState = "here" | "elsewhere" | "none";

export type WorktreeBadgeFacts = {
  state: BadgeState;
  /** The worktree's folder name, or what stands in for one. */
  name: string;
  path: string | null;
  /** The tooltip's lines under the name and path. */
  lines: string[];
  /** The worktree has something the PR doesn't: worth a mark on the row. */
  holdsWork: boolean;
  /** The PR has commits the worktree lacks: "3 behind", or `null`. */
  behind: string | null;
  /** The whole thing as one sentence, for the accessibility tree. */
  label: string;
};

const NO_WORKTREE = "Not checked out";

export function worktreeBadge(checkout: PrCheckout | null, noneHint: string): WorktreeBadgeFacts {
  if (!checkout) {
    return {
      state: "none",
      name: NO_WORKTREE,
      path: null,
      lines: [noneHint],
      holdsWork: false,
      behind: null,
      label: `${NO_WORKTREE}. ${noneHint}`,
    };
  }
  const { path, gitBranch, onPrBranch, dirty, ahead, adopted, mainCheckout, updateBlocker } = checkout;
  const name = mainCheckout ? "Main checkout" : basename(path);
  const lines: string[] = [];
  if (onPrBranch) lines.push(gitBranch ? `On ${gitBranch}` : "Detached HEAD");
  else lines.push(`Now on ${gitBranch ?? "a detached HEAD"}, not this PR's branch`);
  if (dirty) lines.push("Uncommitted changes");
  lines.push(syncLine(checkout));
  if (updateBlocker && hasNewCommits(checkout)) lines.push(`Update can't run: ${blockerLine(updateBlocker, checkout)}`);
  lines.push(
    adopted
      ? "Found checked out here: Pingex never switches or removes it, and moves it only when you press Update"
      : "Pingex removes this once the PR closes, if it holds no work",
  );
  return {
    state: onPrBranch ? "here" : "elsewhere",
    name,
    path,
    lines,
    // Uncommitted changes on another branch belong to that branch's PR.
    holdsWork: ahead > 0 || (dirty && onPrBranch),
    behind: behindLabel(checkout),
    label: `Worktree ${name} at ${path}. ${lines.join(". ")}`,
  };
}
