// The entries of the review page's PR menu (⋯), what a chosen id means, and
// the words the PR's actions share with the inbox: the merge methods a
// repository allows (`mergeEntries`) and what merging asks (`mergeConfirm`).
// What an entry does is `prManagement.svelte.ts`'s.

import type { MenuEntry } from "$lib/components/actionMenu";
import { ACTION_LABELS, updateBranchLabel } from "$lib/review/actions";
import type { InboxPr, MergeMethod, MergeOptions, PrDetail, PrSummary } from "$lib/types";

/** One merge method a repository allows, as a menu item: `id` is
 *  `merge:<method>`, which `mergeMethod` reads back. */
export type MergeEntry = { id: `merge:${MergeMethod}`; label: string; method: MergeMethod };

const MERGE_LABELS: Record<MergeMethod, string> = {
  merge: "Create a merge commit",
  squash: "Squash and merge",
  rebase: "Rebase and merge",
};

/** The merge methods `options` allows, the repository's default first and
 *  the rest in GitHub's order (merge, squash, rebase). */
export function mergeEntries(options: MergeOptions): MergeEntry[] {
  const allowed: Record<MergeMethod, boolean> = {
    merge: options.mergeCommit,
    squash: options.squash,
    rebase: options.rebase,
  };
  const order: MergeMethod[] = ["merge", "squash", "rebase"];
  const first = allowed[options.defaultMethod] ? [options.defaultMethod] : [];
  return [...first, ...order.filter((method) => allowed[method] && method !== options.defaultMethod)].map((method) => ({
    id: `merge:${method}`,
    label: MERGE_LABELS[method],
    method,
  }));
}

/** What a merge asks before it runs, on the PR page and in the inbox. */
export function mergeConfirm(pr: { number: number; headRef: string; baseRef: string }, method: MergeMethod) {
  const how: Record<MergeMethod, string> = {
    merge: `Merges ${pr.headRef} into ${pr.baseRef} with a merge commit`,
    squash: `Squashes ${pr.headRef} into one commit on ${pr.baseRef}`,
    rebase: `Rebases the commits of ${pr.headRef} onto ${pr.baseRef}`,
  };
  return {
    title: `Merge #${pr.number}?`,
    body: `${how[method]}, on GitHub. Nothing merges if the PR has commits you haven't seen.`,
    confirmLabel: MERGE_LABELS[method],
    tone: "warning" as const,
  };
}

/** A PR is open, closed without merging, or merged. */
export type PrState = "open" | "closed" | "merged";

export function prState(summary: Pick<PrSummary, "state">): PrState {
  if (summary.state === "MERGED") return "merged";
  return summary.state === "CLOSED" ? "closed" : "open";
}

/** What the PR menu offers depends on. */
export type PrMenuContext = {
  state: PrState;
  isDraft: boolean;
  baseRef: string;
  /** The merge methods the repository allows; `null` until read. */
  merge: MergeEntry[] | null;
  /** Update branch is offered: the PR is behind its base and in no stack
   *  (a stack's PRs move with Restack). */
  canUpdateBranch: boolean;
  /** Why Start agent review can't run yet (the PR isn't checked out). */
  agentReviewHint: string | null;
  /** The menu id of the PR action running now. */
  running: string | null;
};

/** What a running action's entry says instead of its label. */
const RUNNING_LABELS: Record<string, string> = {
  merge: "Merging…",
  updateBranch: "Updating branch…",
  ready: "Marking ready…",
  draft: "Converting to draft…",
  edit: "Saving…",
  reviewers: "Saving reviewers…",
  retarget: "Retargeting…",
  close: "Closing…",
  reopen: "Reopening…",
};

/** The action a menu id runs: every Merge entry is `merge`. */
export function prActionOf(id: string): string {
  return mergeMethod(id) ? "merge" : id;
}

export function prMenuEntries(context: PrMenuContext): MenuEntry[] {
  const { running } = context;
  /** An entry, or while it runs what it is doing; nothing else starts meanwhile. */
  const entry = (id: string, label: string, extra: { danger?: boolean; title?: string } = {}): MenuEntry =>
    running === id
      ? { id, label: RUNNING_LABELS[id] ?? label, disabled: true }
      : { id, label, disabled: running !== null, ...extra };
  const edit = entry("edit", `${ACTION_LABELS.editPr}…`);

  if (context.state === "merged") return [edit];
  if (context.state === "closed") return [entry("reopen", ACTION_LABELS.reopenPr), { kind: "separator" }, edit];
  return [
    {
      id: "agentReview",
      label: ACTION_LABELS.startAgentReview,
      disabled: !!context.agentReviewHint,
      title: context.agentReviewHint ?? undefined,
    },
    { kind: "separator" },
    mergeEntry(context),
    ...(context.canUpdateBranch ? [entry("updateBranch", updateBranchLabel(context.baseRef))] : []),
    context.isDraft ? entry("ready", ACTION_LABELS.markReady) : entry("draft", ACTION_LABELS.convertToDraft),
    { kind: "separator" },
    edit,
    entry("reviewers", `${ACTION_LABELS.reviewers}…`),
    entry("retarget", `${ACTION_LABELS.retarget}…`),
    { kind: "separator" },
    entry("close", `${ACTION_LABELS.closePr}…`, { danger: true }),
  ];
}

/** Merge: the methods the repository allows. A draft is marked ready first. */
function mergeEntry({ merge, running, isDraft }: PrMenuContext): MenuEntry {
  if (running === "merge") return { id: "merge", label: RUNNING_LABELS.merge, disabled: true };
  if (isDraft || !merge || merge.length === 0 || running !== null) {
    const title = isDraft
      ? "Mark it ready for review first"
      : !merge
        ? "Reading which merge methods the repository allows"
        : merge.length === 0
          ? "The repository allows no merge method"
          : undefined;
    return { id: "merge", label: ACTION_LABELS.merge, disabled: true, title };
  }
  return {
    kind: "submenu",
    id: "merge",
    label: ACTION_LABELS.merge,
    entries: merge.map(({ id, label }) => ({ id, label })),
  };
}

/** The merge method a menu id asks for, when it is one of Merge's entries. */
export function mergeMethod(id: string): MergeMethod | null {
  return id.startsWith("merge:") ? (id.slice("merge:".length) as MergeMethod) : null;
}

/** The PR as an inbox row, for what takes one (Start agent review), when the
 *  inbox doesn't list it: what the detail doesn't say is left empty. */
export function inboxPrFromDetail(detail: PrDetail): InboxPr {
  const { summary } = detail;
  return {
    number: summary.number,
    title: summary.title,
    author: summary.author,
    url: summary.url,
    isDraft: summary.isDraft,
    createdAt: summary.updatedAt,
    updatedAt: summary.updatedAt,
    headRef: summary.headRef,
    headSha: detail.headSha,
    baseRef: summary.baseRef,
    baseSha: detail.baseSha,
    headRepo: summary.headRepo,
    maintainerCanModify: summary.maintainerCanModify,
    reviewDecision: detail.reviewDecision,
    reviewRequests: detail.reviewRequests,
    reviews: [],
    checks: null,
    unresolvedThreads: 0,
    additions: detail.files.reduce((sum, file) => sum + file.additions, 0),
    deletions: detail.files.reduce((sum, file) => sum + file.deletions, 0),
    changedFiles: detail.files.length,
  };
}
