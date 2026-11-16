// The checkouts running now, so every Check out button can lock while its
// checkout runs and a second press joins the first instead of starting
// another. `checkOut` in `prOnDisk.ts` is the only writer.

import { SvelteMap } from "svelte/reactivity";
import type { PrCheckout } from "$lib/types";

/** What to check out: a PR (a stack's PR checks out the whole stack), or a
 *  stack by GitHub's number. */
export type CheckOutWhat = { pr: number } | { stack: number };

const running = new SvelteMap<string, Promise<PrCheckout | null>>();

function key(repoDir: string, what: CheckOutWhat): string {
  return "pr" in what ? `${repoDir}\0pr:${what.pr}` : `${repoDir}\0stack:${what.stack}`;
}

/** `what` is being checked out now. Reactive. */
export function isCheckingOut(repoDir: string, what: CheckOutWhat): boolean {
  return running.has(key(repoDir, what));
}

/** Run `run` unless `what` is already being checked out, in which case the
 *  call joins the one running. */
export function inFlight(
  repoDir: string,
  what: CheckOutWhat,
  run: () => Promise<PrCheckout | null>,
): Promise<PrCheckout | null> {
  const id = key(repoDir, what);
  const existing = running.get(id);
  if (existing) return existing;
  const work = run().finally(() => running.delete(id));
  running.set(id, work);
  return work;
}
