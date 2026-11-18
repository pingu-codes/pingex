import type { ChangesScope } from "$lib/types";

/** The scopes the floating menu's Changes section can list: this thread's
 *  changes, or the working tree as git status shows it. */
export type MenuChangesScope = Extract<ChangesScope, "thread" | "status">;
