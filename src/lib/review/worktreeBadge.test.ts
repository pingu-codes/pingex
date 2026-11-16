import { render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import type { PrCheckout } from "$lib/types";
import WorktreeBadge from "./WorktreeBadge.svelte";

const checkout: PrCheckout = {
  number: 12,
  path: "/worktrees/repo/feat-x",
  headSha: "abc",
  gitBranch: "feat/x",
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
};

describe("WorktreeBadge", () => {
  it("draws nothing until the read has answered", () => {
    render(WorktreeBadge, { checkout: null, known: false, variant: "chip" });
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByText("Not checked out")).toBeNull();
  });

  it("says there is no worktree once it knows", () => {
    render(WorktreeBadge, { checkout: null, known: true, variant: "chip" });
    expect(screen.getByRole("img", { name: /^Not checked out/ })).toHaveTextContent("Not checked out");
  });

  it("shows the folder's name on a page and the whole path to assistive tech", () => {
    render(WorktreeBadge, { checkout, known: true, variant: "chip" });
    const badge = screen.getByRole("img", { name: /\/worktrees\/repo\/feat-x/ });
    expect(badge).toHaveTextContent("feat-x");
    expect(badge).toHaveAttribute("data-worktree-state", "here");
  });

  it("marks a worktree the PR has moved past, on a row and on a page", () => {
    const behind = { ...checkout, behind: 2, sync: "behind" as const };
    const { container, unmount } = render(WorktreeBadge, { checkout: behind, known: true, variant: "icon" });
    expect(screen.getByRole("img", { name: /2 new commits on the PR/ })).toBeInTheDocument();
    expect(container.querySelector("[data-worktree-behind]")).not.toBeNull();
    unmount();
    render(WorktreeBadge, { checkout: behind, known: true, variant: "chip" });
    expect(screen.getByRole("img", { name: /Worktree feat-x/ })).toHaveTextContent("2 behind");
  });

  it("says when Update can't move it", () => {
    render(WorktreeBadge, {
      checkout: { ...checkout, dirty: true, sync: "notFetched", updateBlocker: "dirty" },
      known: true,
      variant: "icon",
    });
    expect(
      screen.getByRole("img", { name: /Update can't run: Commit or stash your changes first/ }),
    ).toBeInTheDocument();
  });

  it("is only an icon on a row, with the state in its label", () => {
    render(WorktreeBadge, { checkout, known: true, variant: "icon" });
    const badge = screen.getByRole("img", { name: /Worktree feat-x/ });
    expect(badge).toHaveTextContent("");
  });
});
