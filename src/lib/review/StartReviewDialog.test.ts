import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import StartReviewDialog from "$lib/review/StartReviewDialog.svelte";
import { inboxPr } from "$lib/services/preview/factories";
import type { CheckoutTarget, HarnessKind } from "$lib/types";

const pr = inboxPr({
  number: 399,
  title: "Readable theme focus rings",
  author: "jo-r",
  headRef: "jo-r/focus-rings",
  headSha: "7e2c1f0".padEnd(40, "0"),
  additions: 38,
  deletions: 12,
});

const target: CheckoutTarget = {
  number: pr.number,
  headRef: pr.headRef,
  headSha: pr.headSha,
  mine: false,
  stack: null,
  headRepo: null,
  stackBranches: [],
};

function open(harnesses: HarnessKind[] = ["codex", "claude"]) {
  const close = vi.fn();
  render(StartReviewDialog, {
    props: { prs: [pr], targets: [target], harnesses, close },
  });
  return close;
}

describe("Start review", () => {
  it("shows the PR, says the agent works in a temporary worktree, and starts a review with drafts by default", async () => {
    const close = open();
    expect(screen.getByText("Review #399")).toBeInTheDocument();
    expect(screen.getByText(/jo-r · Readable theme focus rings · \+38 −12/)).toBeInTheDocument();
    expect(screen.getByText(/temporary worktree at the PR's head/)).toBeInTheDocument();
    expect(screen.queryByText(/setup command runs there first/)).toBeNull();
    expect(screen.queryByRole("radio", { name: /No checkout/ })).toBeNull();
    expect(screen.getByRole("switch", { name: "Keep findings as drafts" })).toBeChecked();
    expect(screen.getByRole("switch", { name: "Re-run when new commits land" })).not.toBeChecked();

    await userEvent.click(screen.getByRole("button", { name: "Start review" }));
    expect(close).toHaveBeenCalledWith({
      kind: "start",
      request: {
        targets: [expect.objectContaining({ number: 399, headRef: "jo-r/focus-rings", mine: false })],
        harness: "codex",
        focus: ["correctness", "tests"],
        keepDrafts: true,
        rerunOnNewCommits: false,
        extraInstructions: "",
      },
    });
  });

  it("sends what the reviewer typed as extra instructions", async () => {
    const close = open();
    await userEvent.type(
      screen.getByRole("textbox", { name: "Extra instructions" }),
      " Check the migration reverses. ",
    );
    await userEvent.click(screen.getByRole("button", { name: "Start review" }));
    expect(close).toHaveBeenCalledWith({
      kind: "start",
      request: expect.objectContaining({ extraInstructions: "Check the migration reverses." }),
    });
  });

  it("reviews a whole stack as one run, filed under its top PR", async () => {
    const close = vi.fn();
    const below = inboxPr({ number: 398, title: "Focus ring tokens", author: "jo-r" });
    render(StartReviewDialog, {
      props: {
        prs: [below, pr],
        targets: [{ ...target, number: 398 }, target],
        harnesses: ["codex"],
        close,
      },
    });
    expect(screen.getByText("Review whole stack")).toBeInTheDocument();
    expect(screen.getByText(/#398, #399 · one review, bottom first/)).toBeInTheDocument();
    expect(screen.getByText(/filed under #399/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open without agent" })).toBeNull();

    await userEvent.click(screen.getByRole("button", { name: "Start review" }));
    expect(close.mock.calls[0][0].request.targets.map((entry: CheckoutTarget) => entry.number)).toEqual([398, 399]);
  });

  it("runs tests and re-runs on new commits when asked, whatever the harness", async () => {
    const close = open(["codex", "maki"]);
    await userEvent.click(screen.getByRole("radio", { name: "maki" }));
    await userEvent.click(screen.getByRole("button", { name: "Run tests" }));
    expect(screen.getByRole("button", { name: "Run tests" })).toHaveAttribute("aria-pressed", "true");
    // Tests need dependencies the fresh worktree lacks.
    expect(screen.getByText(/setup command runs there first/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("switch", { name: "Re-run when new commits land" }));
    await userEvent.click(screen.getByRole("button", { name: "Start review" }));
    expect(close).toHaveBeenCalledWith({
      kind: "start",
      request: expect.objectContaining({
        harness: "maki",
        focus: ["correctness", "tests", "runTests"],
        rerunOnNewCommits: true,
      }),
    });
  });

  it("opens the PR without an agent", async () => {
    const close = open();
    await userEvent.click(screen.getByRole("button", { name: "Open without agent" }));
    expect(close).toHaveBeenCalledWith({ kind: "open" });
  });
});
