import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import PrWorktreeActions from "$lib/review/PrWorktreeActions.svelte";
import type { PrCheckout } from "$lib/types";

const worktree = (overrides: Partial<PrCheckout> = {}): PrCheckout => ({
  number: 12,
  path: "/wt/pr-12",
  headSha: "abc",
  gitBranch: "pr/12",
  setupPending: null,
  ahead: 0,
  behind: 0,
  dirty: false,
  adopted: false,
  onPrBranch: true,
  mainCheckout: false,
  stack: null,
  sync: "upToDate",
  updateBlocker: null,
  ...overrides,
});

describe("a PR's worktree actions", () => {
  it("says a level, clean worktree is up to date and still offers work", () => {
    render(PrWorktreeActions, {
      checkout: worktree(),
      mine: false,
      onWork: vi.fn(),
      onPush: vi.fn(),
      onUpdate: vi.fn(),
    });
    expect(screen.getByRole("button", { name: "Work on this PR" })).toBeInTheDocument();
    expect(screen.getByText("Up to date")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Push to PR" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Update/ })).not.toBeInTheDocument();
    expect(screen.queryByText(/local commit|Uncommitted|behind/)).not.toBeInTheDocument();
  });

  it("offers Update when the PR has new commits", async () => {
    const onUpdate = vi.fn();
    render(PrWorktreeActions, { checkout: worktree({ behind: 3, sync: "behind" }), mine: false, onUpdate });
    const button = screen.getByRole("button", { name: "Update · 3 new commits" });
    expect(button).toHaveAttribute("title", "Fast-forward 3 new commits from the PR");
    await userEvent.click(button);
    expect(onUpdate).toHaveBeenCalledOnce();
  });

  it("says why Update can't run, and locks it while it runs", () => {
    const { unmount } = render(PrWorktreeActions, {
      checkout: worktree({ behind: 1, sync: "behind", dirty: true, updateBlocker: "dirty" }),
      mine: false,
      onUpdate: vi.fn(),
    });
    const blocked = screen.getByRole("button", { name: "Update · 1 new commit" });
    expect(blocked).toBeDisabled();
    expect(blocked).toHaveAttribute("title", "Commit or stash your changes first");
    unmount();
    render(PrWorktreeActions, {
      checkout: worktree({ sync: "notFetched" }),
      mine: false,
      updating: true,
      onUpdate: vi.fn(),
    });
    expect(screen.getByRole("button", { name: "Updating…" })).toHaveAttribute("aria-busy", "true");
  });

  it("shows what the worktree holds that the PR doesn't, and pushes it", async () => {
    const onPush = vi.fn();
    render(PrWorktreeActions, {
      checkout: worktree({ ahead: 2, behind: 1, dirty: true, sync: "diverged", updateBlocker: "localCommits" }),
      mine: false,
      onWork: vi.fn(),
      onPush,
    });
    expect(screen.getByText("2 local commits")).toBeInTheDocument();
    expect(screen.getByText("Uncommitted changes")).toBeInTheDocument();
    expect(screen.getByText("1 behind")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Push to PR" }));
    expect(onPush).toHaveBeenCalledOnce();
  });

  it("makes work the primary action on my own checked-out PR", () => {
    render(PrWorktreeActions, { checkout: worktree(), mine: true, onWork: vi.fn() });
    expect(screen.getByRole("button", { name: "Work on this PR" }).className).toContain("preset-filled-primary-500");
  });

  it("offers Check out until the PR is checked out, and work waits for it", async () => {
    const onCheckOut = vi.fn();
    render(PrWorktreeActions, { checkout: null, known: true, mine: true, onCheckOut, onWork: vi.fn() });
    const work = screen.getByRole("button", { name: "Work on this PR" });
    expect(work).toBeDisabled();
    expect(work).toHaveAttribute("title", "Check out first");
    await userEvent.click(screen.getByRole("button", { name: "Check out" }));
    expect(onCheckOut).toHaveBeenCalledOnce();
  });

  it("locks Check out while it runs", () => {
    render(PrWorktreeActions, { checkout: null, known: true, mine: true, checkingOut: true, onCheckOut: vi.fn() });
    const button = screen.getByRole("button", { name: "Checking out…" });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("aria-busy", "true");
  });
});
