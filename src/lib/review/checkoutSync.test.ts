import { describe, expect, it } from "vitest";
import {
  behindLabel,
  blockerLine,
  canUpdate,
  hasNewCommits,
  newCommitsLabel,
  syncLine,
  updateHint,
} from "./checkoutSync";

const standing = (overrides: Partial<Parameters<typeof syncLine>[0]> = {}) => ({
  sync: "upToDate" as const,
  ahead: 0,
  behind: 0,
  updateBlocker: null,
  ...overrides,
});

describe("a checkout's standing against its PR", () => {
  it("has nothing to update when level or only ahead", () => {
    expect(hasNewCommits(standing())).toBe(false);
    expect(hasNewCommits(standing({ sync: "ahead", ahead: 2 }))).toBe(false);
    expect(syncLine(standing({ sync: "ahead", ahead: 2 }))).toBe("2 local commits not on the PR");
    expect(behindLabel(standing())).toBeNull();
  });

  it("counts new commits, or says there are some before they are fetched", () => {
    expect(syncLine(standing({ sync: "behind", behind: 1 }))).toBe("1 new commit on the PR");
    expect(behindLabel(standing({ sync: "behind", behind: 1 }))).toBe("1 behind");
    expect(newCommitsLabel(standing({ sync: "behind", behind: 2 }))).toBe("2 new commits");
    expect(newCommitsLabel(standing({ sync: "notFetched" }))).toBe("new commits");
    expect(syncLine(standing({ sync: "notFetched" }))).toBe("New commits on the PR");
    expect(canUpdate(standing({ sync: "notFetched" }))).toBe(true);
    expect(updateHint(standing({ sync: "notFetched" }))).toBe("Fetch the PR's new commits and fast-forward to them");
  });

  it("says why Update can't move a diverged or dirty checkout", () => {
    const diverged = standing({ sync: "diverged", ahead: 1, behind: 2, updateBlocker: "localCommits" });
    expect(canUpdate(diverged)).toBe(false);
    expect(updateHint(diverged)).toBe("Your local commit isn't on the PR: rebase it in the worktree");
    expect(blockerLine("localCommits", { ahead: 3 })).toBe(
      "Your 3 local commits aren't on the PR: rebase them in the worktree",
    );
    expect(updateHint(standing({ sync: "behind", behind: 1, updateBlocker: "dirty" }))).toBe(
      "Commit or stash your changes first",
    );
  });
});
