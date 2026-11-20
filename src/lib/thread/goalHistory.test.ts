import { describe, expect, it } from "vitest";
import type { ThreadGoal } from "$lib/types";
import { goalChange, goalChangeLabel, isPastGoal } from "./goalHistory";

const goal = (overrides: Partial<ThreadGoal> = {}): ThreadGoal => ({
  threadId: "t1",
  objective: "Ship it",
  status: "active",
  tokenBudget: null,
  tokensUsed: 0,
  timeUsedSeconds: 0,
  createdAt: 1,
  ...overrides,
});

// The same cases as `goal_change`'s tests in src-tauri/src/storage/goals.rs.
describe("goalChange", () => {
  it("ignores spend alone", () => {
    expect(goalChange(goal(), goal({ tokensUsed: 900, timeUsedSeconds: 40, updatedAt: 99 }))).toBeNull();
  });

  it("names each kind of change", () => {
    const base = goal();
    expect(goalChange(null, base)).toBe("set");
    expect(goalChange(base, goal({ status: "paused" }))).toBe("paused");
    expect(goalChange(base, goal({ status: "complete" }))).toBe("complete");
    expect(goalChange(base, goal({ status: "weird" }))).toBe("status");
    expect(goalChange(base, goal({ objective: "Ship it faster" }))).toBe("edited");
    expect(goalChange(base, goal({ tokenBudget: 5000 }))).toBe("budget");
    expect(goalChange(base, goal({ createdAt: 2 }))).toBe("set");
    expect(goalChange(base, null)).toBe("cleared");
  });

  it("needs a goal to clear", () => {
    expect(goalChange(null, null)).toBeNull();
  });
});

describe("goalChangeLabel", () => {
  it("reads a resume and a budget plainly", () => {
    expect(goalChangeLabel("active", goal())).toBe("Goal resumed");
    expect(goalChangeLabel("budget", goal({ tokenBudget: null }))).toBe("Goal budget lifted");
    expect(goalChangeLabel("cleared", goal())).toBe("Goal cleared");
  });
});

describe("isPastGoal", () => {
  it("tells the current goal from an earlier one", () => {
    expect(isPastGoal(goal(), null)).toBe(true);
    expect(isPastGoal(goal(), goal({ status: "paused" }))).toBe(false);
    expect(isPastGoal(goal(), goal({ createdAt: 2 }))).toBe(true);
    // Without createdAt the objective stands in.
    expect(isPastGoal(goal({ createdAt: undefined }), goal({ createdAt: undefined, objective: "Other" }))).toBe(true);
  });
});
