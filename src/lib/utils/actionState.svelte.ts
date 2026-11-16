import { SvelteMap } from "svelte/reactivity";
import { errorMessage } from "$lib/utils/errors";

export interface SubmitStateOptions {
  /** Turns a rejection into the `error` string; `errorMessage` by default. */
  describe?: (cause: unknown) => string;
  /**
   * By default a `run` while another is in flight is refused (returns false),
   * which is what a submit button wants. `false` lets runs overlap; `busy` is
   * then true while any of them is in flight.
   */
  exclusive?: boolean;
}

/**
 * Busy/error state for a view or dialog that performs work itself and reports
 * a failure inline (a dialog stays open with the error rather than resolving
 * and letting the caller report it out of context). `run` returns whether the
 * action succeeded and never throws.
 *
 * A run can name what it acts on with a `key` (`thread:<id>`, `submit`), so
 * one control can show its own spinner while `busy` still says whether
 * anything runs. Exclusive (the default) refuses an unkeyed run while anything
 * runs, and a keyed run while the same key or an unkeyed run does: runs on
 * different keys overlap.
 */
export function submitState(options: SubmitStateOptions = {}) {
  const describe = options.describe ?? errorMessage;
  const exclusive = options.exclusive ?? true;
  let pending = $state(0);
  let error = $state<string | null>(null);
  let errorKey = $state<string | null>(null);
  /** Runs in flight per key; unkeyed runs count under `UNKEYED`. */
  const running = new SvelteMap<string, number>();
  const UNKEYED = "\u0000";
  const count = (key: string) => running.get(key) ?? 0;

  function refused(key: string | undefined): boolean {
    if (!exclusive) return false;
    if (key === undefined) return pending > 0;
    return count(key) > 0 || count(UNKEYED) > 0;
  }

  return {
    /** Any run is in flight. */
    get busy() {
      return pending > 0;
    },
    /** A run with this key is in flight. */
    isBusy(key: string): boolean {
      return count(key) > 0;
    },
    get error() {
      return error;
    },
    set error(value: string | null) {
      error = value;
      errorKey = null;
    },
    /** The key of the run `error` came from; `null` for an unkeyed one or
     *  an error set by hand. */
    get errorKey() {
      return errorKey;
    },
    async run(action: () => Promise<unknown>, key?: string): Promise<boolean> {
      if (refused(key)) return false;
      const slot = key ?? UNKEYED;
      pending += 1;
      running.set(slot, count(slot) + 1);
      error = null;
      errorKey = null;
      try {
        await action();
        return true;
      } catch (cause) {
        error = describe(cause);
        errorKey = key ?? null;
        return false;
      } finally {
        pending -= 1;
        const left = count(slot) - 1;
        if (left > 0) running.set(slot, left);
        else running.delete(slot);
      }
    },
  };
}
