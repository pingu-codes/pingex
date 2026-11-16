// The checkouts and updates running now, so every Check out and Update
// button can lock while its work runs and a second press joins the first
// instead of starting another. `checkOut` and `update` in `prOnDisk.ts` are
// the only writers.

import { SvelteMap } from "svelte/reactivity";

/** What to check out: a PR (a stack's PR checks out the whole stack), or a
 *  stack by GitHub's number. */
export type CheckOutWhat = { pr: number } | { stack: number };

/** Which work runs on a PR or stack: checking it out, or updating it. */
export type DiskOp = "checkOut" | "update";

const running = new SvelteMap<string, Promise<unknown>>();

function key(repoDir: string, what: CheckOutWhat, op: DiskOp): string {
  return "pr" in what ? `${repoDir}\0${op}\0pr:${what.pr}` : `${repoDir}\0${op}\0stack:${what.stack}`;
}

/** `what` is being checked out now. Reactive. */
export function isCheckingOut(repoDir: string, what: CheckOutWhat): boolean {
  return running.has(key(repoDir, what, "checkOut"));
}

/** `what` is being updated now. Reactive. */
export function isUpdating(repoDir: string, what: CheckOutWhat): boolean {
  return running.has(key(repoDir, what, "update"));
}

/** Run `run` unless `op` already runs on `what`, in which case the call
 *  joins the one running. */
export function inFlight<T>(
  repoDir: string,
  what: CheckOutWhat,
  run: () => Promise<T>,
  op: DiskOp = "checkOut",
): Promise<T> {
  const id = key(repoDir, what, op);
  const existing = running.get(id);
  if (existing) return existing as Promise<T>;
  const work = run().finally(() => running.delete(id));
  running.set(id, work);
  return work;
}
