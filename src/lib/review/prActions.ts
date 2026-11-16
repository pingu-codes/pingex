// The entries of the review page's PR menu (⋯), and what a chosen id means.
// What an entry does needs the page, so that stays there. The merge methods
// a repository allows (`mergeEntries`) are shared with the inbox.

import type { MenuEntry } from "$lib/components/actionMenu";
import type { MergeMethod, MergeOptions } from "$lib/types";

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

export function prMenuEntries(isDraft: boolean): MenuEntry[] {
  return [
    {
      kind: "submenu",
      id: "merge",
      label: "Merge",
      entries: (["merge", "squash", "rebase"] as const).map((method) => ({
        id: `merge:${method}`,
        label: MERGE_LABELS[method],
      })),
    },
    ...(isDraft ? [{ id: "ready", label: "Mark ready for review" }] : []),
    { id: "retarget", label: "Retarget…" },
    { kind: "separator" },
    { id: "close", label: "Close pull request…", danger: true },
  ];
}

/** The merge method a menu id asks for, when it is one of Merge's entries. */
export function mergeMethod(id: string): MergeMethod | null {
  return id.startsWith("merge:") ? (id.slice("merge:".length) as MergeMethod) : null;
}
