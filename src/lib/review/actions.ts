// The words for review desk actions: one label per action, which menus, row
// buttons and their hovers, and dialogs all read, so an action is called the
// same wherever it is offered. The hint on those that need the PR's worktree
// is `CHECK_OUT_FIRST` in `prOnDisk.ts`.

export const ACTION_LABELS = {
  merge: "Merge",
  fixCi: "Fix CI in a new thread",
  changesSince: "Review changes since",
  workOnPr: "Work on this PR",
  checkOut: "Check out",
  startAgentReview: "Start agent review",
  /** The bulk bar's, for several PRs at once. */
  startAgentReviews: "Start agent reviews",
  addToReview: "Add to review",
  removeFromReview: "Remove from review",
  markSeen: "Mark as seen",
  addBranchOnTop: "Add branch on top",
  reviewWholeStack: "Review whole stack",
  pushToPr: "Push to PR",
  closePr: "Close pull request",
  reopenPr: "Reopen pull request",
  convertToDraft: "Convert to draft",
  markReady: "Mark ready for review",
  editPr: "Edit title and description",
  reviewers: "Reviewers",
  retarget: "Retarget",
} as const;

/** "Update branch from main": GitHub merges the base into the PR's branch.
 *  Not the checkout's Update, which brings a local worktree up to GitHub. */
export function updateBranchLabel(baseRef: string): string {
  return `Update branch from ${baseRef}`;
}
