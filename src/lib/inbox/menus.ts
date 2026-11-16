// The inbox's menus: a PR row's (Context menus board, "Pull request row")
// and the CI status badge's. Item ids are what `PullRequestsView` runs. What
// works in the PR's worktree is disabled until the PR is checked out.

import type { MenuEntry } from "$lib/components/actionMenu";
import { ACTION_LABELS } from "$lib/review/actions";
import { behindLabel, canUpdate, hasNewCommits, updateHint } from "$lib/review/checkoutSync";
import type { MergeEntry } from "$lib/review/prActions";
import { CHECK_OUT_FIRST } from "$lib/review/prOnDisk";
import type { InboxPr, PrCheckout } from "$lib/types";
import { basename } from "$lib/utils/path";

/** A PR row's menu. `checkout` is where the PR is checked out, `null` when it
 *  isn't, and `undefined` until read; what needs the worktree waits for it.
 *  `checkingOut` locks Check out while one runs, `updating` Update, and
 *  `closing` Close while the PR closes. `merge` offers Merge with the methods
 *  the repository allows (the PR page's list), locked by `merging`. */
export function prMenu(
  pr: InboxPr,
  context: {
    checkout: PrCheckout | null | undefined;
    checkingOut?: boolean;
    updating?: boolean;
    closing?: boolean;
    merge?: MergeEntry[] | null;
    merging?: boolean;
  },
): MenuEntry[] {
  const { checkout, checkingOut = false, updating = false, closing = false, merge = null, merging = false } = context;
  const needsCheckout = checkout ? undefined : CHECK_OUT_FIRST;
  return [
    { id: "open", label: "Open", shortcut: "Enter" },
    checkout
      ? { id: "checkOut", label: "Checked out", hint: basename(checkout.path), disabled: true }
      : checkingOut
        ? { id: "checkOut", label: `Checking out #${pr.number}…`, disabled: true }
        : { id: "checkOut", label: `Check out #${pr.number}`, disabled: checkout === undefined },
    ...(checkout && hasNewCommits(checkout) ? [updateEntry(checkout, updating)] : []),
    { id: "newThread", label: ACTION_LABELS.workOnPr, shortcut: "T", disabled: !checkout, title: needsCheckout },
    {
      id: "agentReview",
      label: ACTION_LABELS.startAgentReview,
      shortcut: "R",
      disabled: !checkout,
      title: needsCheckout,
    },
    { kind: "separator" },
    { id: "copyBranch", label: "Copy branch name", shortcut: "CmdOrCtrl+Shift+C" },
    { id: "copyLink", label: "Copy link" },
    { id: "openGitHub", label: "Open on GitHub", shortcut: "CmdOrCtrl+O" },
    { kind: "separator" },
    { id: "seen", label: ACTION_LABELS.markSeen, shortcut: "E" },
    { id: "mute", label: "Mute until new commits" },
    { kind: "separator" },
    ...mergeEntry(pr, merge, merging),
    closing
      ? { id: "close", label: "Closing…", disabled: true }
      : { id: "close", label: `${ACTION_LABELS.closePr}…`, danger: true },
  ];
}

/** Merge, with the repository's methods, on a PR that isn't a draft. */
function mergeEntry(pr: InboxPr, merge: MergeEntry[] | null, merging: boolean): MenuEntry[] {
  if (merging) return [{ id: "merge", label: "Merging…", disabled: true }];
  if (pr.isDraft || !merge || merge.length === 0) return [];
  return [
    {
      kind: "submenu",
      id: "merge",
      label: ACTION_LABELS.merge,
      entries: merge.map(({ id, label }) => ({ id, label })),
    },
  ];
}

/** Update, on a checkout the PR has moved past. */
function updateEntry(checkout: PrCheckout, updating: boolean): MenuEntry {
  return updating
    ? { id: "update", label: "Updating checkout…", disabled: true }
    : {
        id: "update",
        label: "Update checkout",
        hint: behindLabel(checkout) ?? undefined,
        disabled: !canUpdate(checkout),
        title: updateHint(checkout),
      };
}

export function ciMenu(checkedOut: boolean): MenuEntry[] {
  return [
    {
      id: "fixCi",
      label: ACTION_LABELS.fixCi,
      disabled: !checkedOut,
      title: checkedOut ? undefined : CHECK_OUT_FIRST,
    },
    { id: "rerunChecks", label: "Re-run failed checks" },
    { id: "viewLog", label: "View log" },
  ];
}
