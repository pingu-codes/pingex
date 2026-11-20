import { getContext, setContext } from "svelte";
import type { GoalChange, ThreadGoal } from "$lib/types";
import { formatTokensShort } from "$lib/utils/format";

const STATUS_CHANGES = new Set<GoalChange>([
  "active",
  "paused",
  "blocked",
  "usageLimited",
  "budgetLimited",
  "complete",
]);

/**
 * What moving from `prev` to `next` amounts to, or `null` when nothing a reader
 * would notice changed. `next` is `null` for a clear. Codex reports the goal
 * after every turn's usage accounting, so spend alone is never a change.
 *
 * Mirrors `goal_change` in `src-tauri/src/storage/goals.rs`, which records the
 * same changes for a reload; keep the two in step.
 */
export function goalChange(prev: ThreadGoal | null, next: ThreadGoal | null): GoalChange | null {
  if (!next) return prev ? "cleared" : null;
  if (!prev) return "set";
  if (prev.createdAt != null && next.createdAt != null && prev.createdAt !== next.createdAt) return "set";
  if (prev.objective !== next.objective) return "edited";
  if (prev.status !== next.status) {
    return STATUS_CHANGES.has(next.status as GoalChange) ? (next.status as GoalChange) : "status";
  }
  if ((prev.tokenBudget ?? null) !== (next.tokenBudget ?? null)) return "budget";
  return null;
}

/** The marker's lead-in, e.g. "Goal paused". The objective is drawn beside it. */
export function goalChangeLabel(change: GoalChange, goal: ThreadGoal): string {
  switch (change) {
    case "set":
      return "Goal set";
    case "edited":
      return "Goal edited";
    case "cleared":
      return "Goal cleared";
    case "budget":
      return goal.tokenBudget ? `Goal budget set to ${formatTokensShort(goal.tokenBudget)}` : "Goal budget lifted";
    case "active":
      return "Goal resumed";
    case "paused":
      return "Goal paused";
    case "blocked":
      return "Goal blocked";
    case "usageLimited":
      return "Goal waiting on usage limit";
    case "budgetLimited":
      return "Goal budget exhausted";
    case "complete":
      return "Goal complete";
    default:
      return `Goal ${goal.status}`;
  }
}

/**
 * Whether a marker's goal is something other than the one the thread has now,
 * so "Set again" would bring it back. Without `createdAt` (older Codex) the
 * objective stands in for identity.
 */
export function isPastGoal(goal: ThreadGoal, current: ThreadGoal | null): boolean {
  if (!current) return true;
  if (goal.createdAt != null && current.createdAt != null) return goal.createdAt !== current.createdAt;
  return goal.objective !== current.objective;
}

export interface GoalMarkerContext {
  /** The thread's goal right now. */
  current: () => ThreadGoal | null;
  /** Bring a past goal back as the active one. */
  restore: (goal: ThreadGoal) => void;
}

const GOAL_MARKER_KEY = Symbol("goal-marker");

/** Given by `ThreadView`, so a marker deep in a turn needs no prop threaded to it. */
export function setGoalMarkerContext(context: GoalMarkerContext): void {
  setContext(GOAL_MARKER_KEY, context);
}

export function getGoalMarkerContext(): GoalMarkerContext | undefined {
  return getContext<GoalMarkerContext | undefined>(GOAL_MARKER_KEY);
}
