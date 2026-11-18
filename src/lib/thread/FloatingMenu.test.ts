import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { describe, expect, it, vi } from "vitest";
import FloatingMenu from "$lib/thread/FloatingMenu.svelte";
import type { ChangeSegment, FileUpdateChange, ThreadChanges } from "$lib/types";

const change = (path: string, kind = "update"): FileUpdateChange => ({
  path,
  kind: { type: kind },
  diff: `+${path}`,
});

/** A thread outside any Git repository: the menu lists the edits it reported. */
const noRepository: ThreadChanges = { scope: "thread", repos: [], snapshotAt: null, readAt: 0 };

function segment(id: "thread" | "staged" | "unstaged", paths: string[]): ChangeSegment {
  return {
    id,
    kind: id,
    label: id,
    branch: null,
    prNumber: null,
    baseLabel: "origin/main",
    baseSha: "b".repeat(40),
    headSha: null,
    note: null,
    files: paths.map((path) => ({
      path,
      oldPath: null,
      status: "modified",
      additions: 2,
      deletions: 1,
      binary: false,
      contentKey: path,
    })),
    totalFiles: paths.length,
    truncated: false,
    additions: 2 * paths.length,
    deletions: paths.length,
  };
}

function setup(overrides: Partial<Record<string, unknown>> = {}) {
  const handlers = {
    onOpenFinder: vi.fn(),
    onOpenZed: vi.fn(),
    onShowPlan: vi.fn(),
    onShowSources: vi.fn(),
    onShowSideQuestions: vi.fn(),
    onShowChanges: vi.fn(),
    onShowFiles: vi.fn(),
    onShowMessageLog: vi.fn(),
    onOpenSubagent: vi.fn(),
  };
  render(FloatingMenu, {
    plan: "## Ship the feature\n1. do it",
    outputs: [change("src/lib/api.ts"), change("README.md", "add")],
    sources: ["how to debounce"],
    sideQuestionCount: 2,
    changes: noRepository,
    ...handlers,
    ...overrides,
  });
  return handlers;
}

function pressEscape(): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
  document.body.dispatchEvent(event);
  return event;
}

describe("FloatingMenu", () => {
  // The composer interrupts the running turn on an unclaimed Escape.
  it("claims Escape only while its dropdown is open", async () => {
    const user = userEvent.setup();
    setup();
    expect(pressEscape().defaultPrevented).toBe(false);

    await user.click(screen.getByRole("button", { name: "Open in" }));
    expect(screen.getByRole("menuitem", { name: "Zed" })).toBeInTheDocument();
    expect(pressEscape().defaultPrevented).toBe(true);
    await tick();
    expect(screen.queryByRole("menuitem", { name: "Zed" })).not.toBeInTheDocument();
  });

  it("opens the project in Finder or Zed from the Open in menu", async () => {
    const user = userEvent.setup();
    const { onOpenFinder, onOpenZed } = setup();

    await user.click(screen.getByRole("button", { name: "Open in" }));
    await user.click(screen.getByRole("menuitem", { name: "Finder" }));
    expect(onOpenFinder).toHaveBeenCalledOnce();

    await user.click(screen.getByRole("button", { name: "Open in" }));
    await user.click(screen.getByRole("menuitem", { name: "Zed" }));
    expect(onOpenZed).toHaveBeenCalledOnce();
  });

  it("shows plan, outputs, sources, and side question sections in the default-open overview panel", async () => {
    const user = userEvent.setup();
    const { onShowPlan, onShowSideQuestions, onShowChanges } = setup();

    expect(screen.getByText("Ship the feature")).toBeInTheDocument();
    expect(screen.getByText("api.ts")).toBeInTheDocument();
    expect(screen.getByText("Web search")).toBeInTheDocument();
    // Both the side question count and the Changes count read "2" here.
    expect(screen.getByRole("button", { name: /Side questions 2/ })).toBeInTheDocument();

    await user.click(screen.getByText("api.ts"));
    expect(onShowChanges).toHaveBeenCalledWith("src/lib/api.ts");

    await user.click(screen.getByText("Ship the feature"));
    expect(onShowPlan).toHaveBeenCalledOnce();

    // The panel stays open after actions, so side questions are reachable
    // without reopening it.
    await user.click(screen.getByText("Side questions"));
    expect(onShowSideQuestions).toHaveBeenCalledOnce();
    expect(screen.getByText("Ship the feature")).toBeInTheDocument();
  });

  it("toggles the overview panel closed and open again", async () => {
    const user = userEvent.setup();
    setup();

    expect(screen.getByText("Ship the feature")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Thread overview" }));
    expect(screen.queryByText("Ship the feature")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Thread overview" }));
    expect(screen.getByText("Ship the feature")).toBeInTheDocument();
  });

  it("anchors the overview to the thread view and scrolls long content inside it", () => {
    setup();

    expect(screen.getByRole("menu", { name: "Thread overview panel" })).toHaveClass(
      "absolute",
      "top-[52px]",
      "bottom-4",
      "overflow-y-auto",
    );
  });

  it("lists nested subagents with resolved model, effort, state, and navigation", async () => {
    const user = userEvent.setup();
    const { onOpenSubagent } = setup({
      subagents: [
        {
          id: "agent-1",
          parentThreadId: "parent-1",
          title: "Research",
          cwd: "/project",
          status: "running",
          agentNickname: "Scout",
          agentRole: "researcher",
          model: "gpt-5.6-terra",
          reasoningEffort: "high",
        },
        {
          id: "agent-2",
          parentThreadId: "agent-1",
          title: "Review",
          cwd: "/project",
          status: "completed",
          agentNickname: null,
          agentRole: "reviewer",
          model: "gpt-5.6-sol",
          reasoningEffort: "xhigh",
        },
      ],
    });

    expect(screen.getByText("Scout")).toBeInTheDocument();
    expect(screen.getByText("gpt-5.6-terra")).toBeInTheDocument();
    expect(screen.getByText("Active")).toBeInTheDocument();
    expect(screen.getByText("Finished")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open subagent Scout" }));
    expect(onOpenSubagent).toHaveBeenCalledWith(expect.objectContaining({ id: "agent-1" }));
  });

  it("opens the file tree from the Files button below side questions", async () => {
    const user = userEvent.setup();
    const { onShowFiles } = setup();

    await user.click(screen.getByText("Files"));
    expect(onShowFiles).toHaveBeenCalledOnce();
  });

  it("labels created and edited files alike, rather than listing paths bare", () => {
    setup();

    expect(screen.getByText("api.ts")).toBeInTheDocument();
    expect(screen.getByText("Edited")).toBeInTheDocument();
    expect(screen.getByText("README.md")).toBeInTheDocument();
    expect(screen.getByText("New")).toBeInTheDocument();
  });

  it("lists every touched file and still offers the Changes page", async () => {
    const user = userEvent.setup();
    const { onShowChanges } = setup({
      outputs: ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts", "f.ts"]
        .map((path) => change(path))
        .concat(change("late-edit.ts")),
    });

    // The seventh entry used to fall off the end of the list, which is what
    // made a late edit look like it was never made.
    expect(screen.getByText("late-edit.ts")).toBeInTheDocument();
    await user.click(screen.getByText("Open Changes"));
    expect(onShowChanges).toHaveBeenCalledWith(null);
  });

  it("lists each changed file once, from the thread's repositories", async () => {
    const user = userEvent.setup();
    const { onShowChanges } = setup({
      changes: {
        ...noRepository,
        repos: [
          {
            root: "/repos/api",
            label: "api",
            branch: "feat",
            headSha: null,
            inProgress: null,
            purpose: null,
            segments: [segment("staged", ["now.ts"]), segment("unstaged", ["now.ts", "below.ts"])],
            error: null,
            note: null,
          },
        ],
      },
    });
    const rows = screen.getAllByTitle(/\.ts$/).map((row) => row.getAttribute("title"));
    expect(rows).toEqual(["now.ts", "below.ts"]);
    // The edits the agent reported give way to what git says.
    expect(screen.queryByText("api.ts")).not.toBeInTheDocument();
    await user.click(screen.getByTitle("now.ts"));
    expect(onShowChanges).toHaveBeenCalledWith("now.ts");
  });

  it("toggles between this thread's changes and the working tree", async () => {
    const user = userEvent.setup();
    const onChangesScope = vi.fn();
    const repo = (segments: ChangeSegment[], note: string | null = null) => ({
      ...noRepository,
      repos: [
        {
          root: "/repos/api",
          label: "api",
          branch: "feat",
          headSha: null,
          inProgress: null,
          purpose: null,
          segments,
          error: null,
          note,
        },
      ],
    });
    setup({ changes: repo([], "This thread's starting point is recorded from its next turn"), onChangesScope });
    expect(screen.getByText("This thread's starting point is recorded from its next turn")).toBeInTheDocument();
    const toggle = screen.getByRole("radiogroup", { name: "Which changes" });
    expect(within(toggle).getByRole("radio", { name: "This thread" })).toHaveAttribute("aria-checked", "true");

    await user.click(within(toggle).getByRole("radio", { name: "Git" }));
    expect(onChangesScope).toHaveBeenCalledWith("status");
  });

  it("opens the status panel from the usage row instead of listing figures inline", async () => {
    const user = userEvent.setup();
    const onShowStatus = vi.fn();
    setup({
      onShowStatus,
      costUsd: 0.42,
      contextStats: {
        contextWindow: 200_000,
        usedTokens: 42_000,
        usedFraction: 0.16,
        percentUsed: 16,
        percentRemaining: 84,
        sessionTotalTokens: 120_600,
        sessionInputTokens: 114_400,
        sessionCachedInputTokens: 96_000,
        sessionOutputTokens: 6_200,
        sessionReasoningTokens: 1_100,
      },
    });

    const row = screen.getByRole("button", { name: "Show usage" });
    expect(row).toHaveTextContent("42k / 200k · 16%");
    expect(row).toHaveTextContent("121k · ≈$0.42");
    expect(screen.queryByText("Thread tokens")).not.toBeInTheDocument();
    await user.click(row);
    expect(onShowStatus).toHaveBeenCalledOnce();
  });

  it("shows empty states when the thread has no plan or outputs", () => {
    setup({ plan: null, outputs: [], sources: [], sideQuestionCount: 0 });

    expect(screen.getByText("No plan in this thread.")).toBeInTheDocument();
    expect(screen.getByText("No files changed yet.")).toBeInTheDocument();
    expect(screen.getByText("No web searches.")).toBeInTheDocument();
    expect(screen.getByText("No commands run yet.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show usage" })).toHaveTextContent("No tokens used yet");
  });

  describe("processes", () => {
    const process = (overrides: Partial<Record<string, unknown>> = {}) => ({
      key: "t:c1",
      threadId: "t",
      turnId: "turn-1",
      itemId: "c1",
      command: "sleep 60",
      cwd: "/repo",
      status: "running",
      startedAt: Date.now(),
      finishedAt: null,
      output: "",
      exitCode: null,
      processId: null,
      background: false,
      ...overrides,
    });

    it("stops a background process, or all of them, without opening it", async () => {
      const user = userEvent.setup();
      const onOpenProcess = vi.fn();
      const onStopProcess = vi.fn();
      const onStopAllBackground = vi.fn();
      setup({
        processes: [process({ processId: "1000", background: true }), process({ key: "t:c2", itemId: "c2" })],
        currentThreadId: "t",
        onOpenProcess,
        onStopProcess,
        onStopAllBackground,
      });

      const rows = screen.getAllByRole("button", { name: "Open process sleep 60" });
      expect(rows[0]).toHaveTextContent("background");
      // Only the command with a PTY session can be stopped on its own.
      const stops = screen.getAllByRole("button", { name: "Stop process sleep 60" });
      expect(stops).toHaveLength(1);
      await user.click(stops[0]);
      expect(onStopProcess).toHaveBeenCalledWith(expect.objectContaining({ key: "t:c1" }));
      expect(onOpenProcess).not.toHaveBeenCalled();

      await user.click(screen.getByRole("button", { name: "Stop all background processes" }));
      expect(onStopAllBackground).toHaveBeenCalled();
    });

    it("offers no stop controls when the harness keeps no background terminals", () => {
      setup({ processes: [process({ processId: "1000", background: true })], currentThreadId: "t" });
      expect(screen.queryByRole("button", { name: "Stop process sleep 60" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Stop all background processes" })).toBeNull();
    });

    it("lists a running process and opens it on click", async () => {
      const user = userEvent.setup();
      const onOpenProcess = vi.fn();
      setup({ processes: [process()], currentThreadId: "t", onOpenProcess });

      const row = screen.getByRole("button", { name: "Open process sleep 60" });
      expect(row).toHaveTextContent("sleep 60");
      expect(row).toHaveTextContent("Active");
      await user.click(row);
      expect(onOpenProcess).toHaveBeenCalledWith(expect.objectContaining({ key: "t:c1" }));
    });

    it("marks a process from another thread and shows its exit code once finished", async () => {
      const user = userEvent.setup();
      setup({
        processes: [process({ key: "o:c2", threadId: "o", status: "completed", exitCode: 0 })],
        currentThreadId: "t",
      });

      // Finished processes are hidden until the Finished chip is toggled on.
      expect(screen.getByText("No matching processes.")).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Finished" }));

      const row = screen.getByRole("button", { name: "Open process sleep 60" });
      expect(row).toHaveTextContent("Finished");
      expect(row).toHaveTextContent("exit 0");
      expect(row).toHaveTextContent("other thread");
    });

    it("filters processes with the state chips, showing only active by default", async () => {
      const user = userEvent.setup();
      setup({
        processes: [
          process(),
          process({ key: "t:c2", itemId: "c2", command: "npm test", status: "completed", exitCode: 0 }),
          process({ key: "t:c3", itemId: "c3", command: "bad cmd", status: "failed", exitCode: 1 }),
        ],
        currentThreadId: "t",
      });

      expect(screen.getByRole("button", { name: "Open process sleep 60" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Open process npm test" })).not.toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Open process bad cmd" })).not.toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Failed" }));
      expect(screen.getByRole("button", { name: "Open process bad cmd" })).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: "Open process npm test" })).not.toBeInTheDocument();

      // Toggling Active off hides the running process again.
      await user.click(screen.getByRole("button", { name: "Active" }));
      expect(screen.queryByRole("button", { name: "Open process sleep 60" })).not.toBeInTheDocument();
    });
  });
});
