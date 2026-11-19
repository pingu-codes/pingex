import { render, screen, waitFor } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import Sidebar from "$lib/layout/Sidebar.svelte";
import { sidebarPrefs } from "$lib/layout/sidebarPrefs.svelte";
import { activeTurns, approvals, unansweredQuestions, userInputRequests } from "$lib/services/codexEvents.svelte";
import { commands } from "$lib/services/homeRouting";
import type { Project, SidebarLayout, SideQuestion, ThreadSection } from "$lib/types";
import { gitStatusCache } from "$lib/worktrees/gitStatus.svelte";

vi.mock("$lib/services/homeRouting", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/services/homeRouting")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      setProjectExpanded: vi.fn(() => Promise.resolve(null)),
      // The preview desk's seeded agent reviews would add rows of their own.
      reviewAgentReviews: vi.fn(() => Promise.resolve([])),
    },
  };
});

function project(pinned = false, threadPinned = false): Project {
  return {
    name: "codex-custom",
    path: "/projects/codex-custom",
    kind: "folder",
    workspaceId: null,
    archived: false,
    instructions: "",
    sources: [],
    pinned,
    expanded: true,
    threads: [
      {
        id: "thread-1",
        cwd: "/projects/codex-custom",
        title: "First thread",
        updatedAt: Date.now() / 1000,
        status: "idle",
        pinned: threadPinned,
        parentThreadId: null,
        agentNickname: null,
        agentRole: null,
        projectId: null,
        sectionId: null,
        subagentCount: 0,
        hidden: false,
        inTempWorktree: false,
      },
    ],
  };
}

function projectWithThreads(count: number): Project {
  const base = project();
  base.threads = Array.from({ length: count }, (_, index) => ({
    ...base.threads[0],
    id: `thread-${index + 1}`,
    title: `Thread ${index + 1}`,
  }));
  return base;
}

function setup(
  source = project(),
  sideQuestions: SideQuestion[] = [],
  selectedThread: string | null = null,
  sectionProps: {
    sections?: ThreadSection[];
    sectionsSupported?: boolean;
    sidebarLayout?: SidebarLayout;
    onNewFolder?: () => void;
  } = {},
) {
  const onSelectThread = vi.fn();
  const onMenuAction = vi.fn();
  const onSelectArchived = vi.fn();
  const onNewThread = vi.fn();
  // The app hands the sidebar `$state` data, so expansion writes are reactive.
  const projects = $state([source]);
  const result = render(Sidebar, {
    projects,
    account: null,
    selectedThread,
    loading: false,
    sideQuestions,
    onAddProject: vi.fn(),
    onSelectThread,
    onNewThread,
    onOpenSettings: vi.fn(),
    onMenuAction,
    onSelectArchived,
    onUnarchived: vi.fn(),
    ...sectionProps,
  });
  return { ...result, onSelectThread, onMenuAction, onSelectArchived, onNewThread, source: projects[0] };
}

const SECTIONS: ThreadSection[] = [
  { id: "sec-week", name: "This week", icon: null, color: "#f59e0b" },
  { id: "sec-later", name: "Later", icon: null, color: null },
];

/** Three threads: one in each section and one unsectioned. */
function sectionedProject(): Project {
  const base = projectWithThreads(3);
  base.threads[0].sectionId = "sec-later";
  base.threads[1].sectionId = "sec-week";
  return base;
}

describe("Sidebar", () => {
  beforeEach(() => {
    activeTurns.list = [];
    approvals.list = [];
    userInputRequests.list = [];
    unansweredQuestions.list = [];
    gitStatusCache.byPath = {};
    gitStatusCache.loading = {};
    vi.mocked(commands.setProjectExpanded).mockClear();
  });

  it("shows a working indicator for threads with an active turn", () => {
    activeTurns.list = ["thread-1"];
    setup();

    expect(screen.getByTitle("Working")).toBeInTheDocument();
  });

  it("shows a waiting indicator when a thread has a pending approval or question", () => {
    activeTurns.list = ["thread-1"];
    approvals.list = [{ requestId: 1, kind: "command", threadId: "thread-1", turnId: "t", itemId: "i" }];
    setup();

    expect(screen.getByTitle("Waiting for your input")).toBeInTheDocument();
    expect(screen.queryByTitle("Working")).not.toBeInTheDocument();
  });

  it("keeps waiting on a question stranded by an earlier session", () => {
    unansweredQuestions.list = ["thread-1"];
    setup();

    expect(screen.getByTitle("Waiting for your input")).toBeInTheDocument();
  });

  // Sections come from Codex ≥0.149; the sidebar groups each project's
  // threads under them in server order and keeps unsectioned threads last.
  it("groups threads under their sections in server order", () => {
    setup(sectionedProject(), [], null, { sections: SECTIONS, sectionsSupported: true });

    const rows = screen.getAllByText(/^(This week|Later|Thread \d)$/).map((node) => node.textContent);
    expect(rows).toEqual(["This week", "Thread 2", "Later", "Thread 1", "Thread 3"]);
  });

  it("offers section actions only on a Codex that has sections", async () => {
    const user = userEvent.setup();
    setup(sectionedProject(), [], null, { sections: SECTIONS, sectionsSupported: false });

    expect(screen.queryByText("This week")).not.toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Thread menu" })[0]);
    expect(screen.queryByRole("menuitem", { name: "Move to section" })).not.toBeInTheDocument();
  });

  it("reports section menu actions with the section as the target", async () => {
    const user = userEvent.setup();
    const { onMenuAction } = setup(sectionedProject(), [], null, { sections: SECTIONS, sectionsSupported: true });

    await user.click(screen.getAllByRole("button", { name: "Section menu" })[0]);
    await user.click(screen.getByRole("menuitem", { name: "Rename section" }));
    expect(onMenuAction).toHaveBeenCalledWith("rename", { kind: "section", section: SECTIONS[0] });

    await user.click(screen.getAllByRole("button", { name: "Thread menu" })[0]);
    await user.click(screen.getByRole("menuitem", { name: "Move to section" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("moveToSection", expect.objectContaining({ kind: "thread" }));
  });

  it("shows no activity indicator for idle threads", () => {
    setup();

    expect(screen.queryByTitle("Working")).not.toBeInTheDocument();
    expect(screen.queryByTitle("Waiting for your input")).not.toBeInTheDocument();
  });

  it("selects a thread with its owning project", async () => {
    const user = userEvent.setup();
    const { onSelectThread, source } = setup();

    await user.click(screen.getByRole("button", { name: /First thread/ }));

    expect(onSelectThread).toHaveBeenCalledWith(source, "thread-1");
  });

  it("collapses and expands a project", async () => {
    const user = userEvent.setup();
    setup();
    const projectButton = screen.getByText("codex-custom").closest("button") as HTMLButtonElement;

    expect(screen.getByText("First thread")).toBeVisible();
    await user.click(projectButton);
    expect(screen.getByText("First thread")).not.toBeVisible();
    await user.click(projectButton);
    expect(screen.getByText("First thread")).toBeVisible();
  });

  it("starts collapsed when the bootstrap project says it is closed", () => {
    const source = project();
    source.expanded = false;
    setup(source);

    expect(screen.getByText("First thread")).not.toBeVisible();
  });

  it("persists each project expansion change", async () => {
    const user = userEvent.setup();
    const { source } = setup();
    const projectButton = screen.getByText("codex-custom").closest("button") as HTMLButtonElement;

    await user.click(projectButton);

    expect(commands.setProjectExpanded).toHaveBeenCalledWith(source.path, false);
  });

  it("exposes full project paths and thread names in tooltips", () => {
    const source = project();
    source.name = "codex-custom-with-a-long-project-name";
    source.threads[0].title = "A thread title that is longer than the sidebar can display";
    setup(source);

    expect(screen.getByLabelText(source.path)).toHaveTextContent(source.name);
    expect(screen.getByTitle(source.threads[0].title)).toHaveTextContent(source.threads[0].title);
  });

  it("shows the project path and branch as a multiline styled tooltip", async () => {
    const user = userEvent.setup();
    const source = project();
    gitStatusCache.byPath[source.path] = {
      branch: "feature/multiline-tooltip",
      detached: false,
      upstream: null,
      ahead: 0,
      behind: 0,
      counts: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0 },
      files: [],
      truncated: false,
      refreshedAt: Date.now(),
    };
    gitStatusCache.fetchedAt[source.path] = Date.now();
    setup(source);

    const projectName = screen.getByText(source.name);
    await user.hover(projectName);

    const tooltip = await screen.findByRole("tooltip");
    expect(tooltip).toHaveClass("whitespace-pre-line");
    expect(tooltip.textContent).toBe(`${source.path}\n⎇ feature/multiline-tooltip`);
    await user.unhover(projectName);
  });

  it("names the harness only on threads that carry one", () => {
    const source = projectWithThreads(2);
    source.threads[1].harness = "claude";
    setup(source);

    expect(screen.getAllByTitle(/^Runs on /)).toHaveLength(1);
    expect(screen.getByTitle("Runs on Claude")).toHaveTextContent("Claude");
  });

  it("shows a descendant subagent count on the root thread", () => {
    const source = project();
    source.threads[0].subagentCount = 3;
    setup(source);

    expect(screen.getByTitle("3 subagents")).toHaveTextContent("3");
  });

  it("opens the same menu on right-click and retargets it to the row clicked", async () => {
    const user = userEvent.setup();
    const { onMenuAction, source } = setup();

    await user.pointer({ keys: "[MouseRight]", target: screen.getByText(source.name) });
    expect(screen.getByRole("menuitem", { name: "Rename project" })).toBeVisible();
    await user.pointer({ keys: "[MouseRight]", target: screen.getByText(source.threads[0].title) });
    expect(screen.queryByRole("menuitem", { name: "Rename project" })).toBeNull();
    await user.click(screen.getByRole("menuitem", { name: "Rename thread" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("rename", expect.objectContaining({ kind: "thread" }));

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    expect(screen.getByRole("button", { name: "Thread menu" })).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("menuitem", { name: "Rename thread" })).toBeNull();
  });

  it("routes rename and pin actions for the selected thread target", async () => {
    const user = userEvent.setup();
    const { onMenuAction, source } = setup();

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Rename thread" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("rename", {
      kind: "thread",
      project: source,
      thread: source.threads[0],
      order: expect.any(Array),
    });

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Favorite thread" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("togglePin", {
      kind: "thread",
      project: source,
      thread: source.threads[0],
      order: expect.any(Array),
    });
  });

  it("offers unpin for pinned projects and threads", async () => {
    const user = userEvent.setup();
    setup(project(true, true));

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    expect(screen.getByRole("menuitem", { name: "Unfavorite thread" })).toBeVisible();
  });

  it("routes remove and reorder actions for projects", async () => {
    const user = userEvent.setup();
    const { onMenuAction, source } = setup();
    const target = { kind: "project", project: source };

    await user.click(screen.getByRole("button", { name: "Project menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Move up" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("moveUp", target);

    await user.click(screen.getByRole("button", { name: "Project menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Move down" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("moveDown", target);

    await user.click(screen.getByRole("button", { name: "Project menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Remove project" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("remove", target);
  });

  it("hides remove and reorder for worktree projects", async () => {
    const user = userEvent.setup();
    const worktree = { ...project(), kind: "worktree" as const };
    setup(worktree);

    await user.click(screen.getByRole("button", { name: "Project menu" }));
    expect(screen.queryByRole("menuitem", { name: "Remove project" })).not.toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Move up" })).not.toBeInTheDocument();
  });

  it("marks a stack worktree and a managed PR worktree apart from an ordinary one", () => {
    const stack = {
      ...project(),
      kind: "worktree" as const,
      purpose: { kind: "stack" as const, repoDir: "/repo", number: 7, name: "billing", baseRef: "main", prs: [] },
    };
    const { unmount } = setup(stack);
    expect(screen.getByTestId("project-icon")).toHaveAttribute("data-purpose", "stack");
    expect(screen.getByTestId("project-icon")).toHaveAccessibleName(
      'Stack worktree for "billing". Switching PR switches its branch.',
    );
    unmount();

    setup({ ...stack, purpose: { kind: "managedPr" as const, repoDir: "/repo", number: 57 } });
    expect(screen.getByTestId("project-icon")).toHaveAttribute("data-purpose", "managedPr");
  });

  it("treats multi-project workspaces as immutable containers while allowing thread moves", async () => {
    const user = userEvent.setup();
    const workspace = {
      ...project(),
      name: "API + Web",
      kind: "multiProject" as const,
      workspaceId: "workspace-1",
    };
    const { onMenuAction } = setup(workspace);

    await user.click(screen.getByRole("button", { name: "Project menu" }));
    expect(screen.getByRole("menuitem", { name: "Workspace details" })).toBeVisible();
    expect(screen.queryByRole("menuitem", { name: /Rename project/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: /Pin project/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: /Archive project/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("menuitem", { name: "Move up" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Move to workspace" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("moveToWorkspace", {
      kind: "thread",
      project: workspace,
      thread: workspace.threads[0],
      order: expect.any(Array),
    });
  });

  it("starts a new thread in a project from its row button", async () => {
    const user = userEvent.setup();
    const { onNewThread, source } = setup();

    await user.click(screen.getByRole("button", { name: `New thread in ${source.name}` }));

    expect(onNewThread).toHaveBeenCalledWith(source);
  });

  it("starts a new thread in the clicked one of two same-named worktrees", async () => {
    const user = userEvent.setup();
    const worktree = (hash: string): Project => ({
      ...project(),
      name: "inspekt-permanent-worktree",
      kind: "worktree",
      path: `/home/.codex/worktrees/${hash}/inspekt`,
      threads: [],
    });
    const onNewThread = vi.fn();
    const projects = $state([worktree("1152"), worktree("e0e0")]);
    render(Sidebar, {
      projects,
      account: null,
      selectedThread: null,
      loading: false,
      sideQuestions: [],
      onAddProject: vi.fn(),
      onSelectThread: vi.fn(),
      onNewThread,
      onOpenSettings: vi.fn(),
      onMenuAction: vi.fn(),
      onSelectArchived: vi.fn(),
      onUnarchived: vi.fn(),
    });

    const buttons = screen.getAllByRole("button", { name: "New thread in inspekt-permanent-worktree" });
    await user.click(buttons[1]);

    expect(onNewThread).toHaveBeenCalledWith(expect.objectContaining({ path: "/home/.codex/worktrees/e0e0/inspekt" }));
  });

  it("routes the fork action for threads", async () => {
    const user = userEvent.setup();
    const { onMenuAction, source } = setup();

    await user.click(screen.getByRole("button", { name: "Thread menu" }));
    await user.click(screen.getByRole("menuitem", { name: "Fork thread" }));
    expect(onMenuAction).toHaveBeenLastCalledWith("fork", {
      kind: "thread",
      project: source,
      thread: source.threads[0],
      order: expect.any(Array),
    });
  });

  it("shows a side-question count badge on threads", () => {
    setup(project(), [
      { sideThreadId: "side-1", parentThreadId: "thread-1", title: "Why?", createdAt: 0 },
      { sideThreadId: "side-2", parentThreadId: "thread-1", title: "How?", createdAt: 1 },
    ]);

    expect(screen.getByTitle("2 side questions")).toBeInTheDocument();
  });

  it("truncates a project's thread list and reveals the rest on demand", async () => {
    const user = userEvent.setup();
    setup(projectWithThreads(20));

    expect(screen.getByText("Thread 15")).toBeInTheDocument();
    expect(screen.queryByText("Thread 16")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show 5 more" }));
    expect(screen.getByText("Thread 20")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show less" }));
    expect(screen.queryByText("Thread 16")).not.toBeInTheDocument();
  });

  it("reveals ten folded threads per click and folds back with Show less", async () => {
    const user = userEvent.setup();
    setup(projectWithThreads(30));

    await user.click(screen.getByRole("button", { name: "Show 10 more" }));
    expect(screen.getByText("Thread 25")).toBeInTheDocument();
    expect(screen.queryByText("Thread 26")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show 5 more" }));
    expect(screen.getByText("Thread 30")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Show less" }));
    expect(screen.queryByText("Thread 16")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show 10 more" })).toBeInTheDocument();
  });

  it("advertises and reveals every folded thread while Cmd or Ctrl is held", async () => {
    const user = userEvent.setup();
    setup(projectWithThreads(30));

    await user.keyboard("{Control>}");
    expect(screen.getByRole("button", { name: "Show 15 more" })).toBeInTheDocument();
    await user.keyboard("{/Control}");
    expect(screen.getByRole("button", { name: "Show 10 more" })).toBeInTheDocument();

    await user.keyboard("{Meta>}");
    await user.click(screen.getByRole("button", { name: "Show 15 more" }));
    await user.keyboard("{/Meta}");
    expect(screen.getByText("Thread 30")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Show less" })).toBeInTheDocument();
  });

  it("does not truncate projects at or under the limit", () => {
    setup(projectWithThreads(15));

    expect(screen.getByText("Thread 15")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Show \d+ more/ })).not.toBeInTheDocument();
  });

  it("keeps the selected thread visible past the truncation point", () => {
    setup(projectWithThreads(20), [], "thread-19");

    expect(screen.getByText("Thread 19")).toBeInTheDocument();
    expect(screen.queryByText("Thread 18")).not.toBeInTheDocument();
  });

  describe("hide old threads", () => {
    const DAY = 86400;
    function projectWithStale(pinned = false): Project {
      const base = projectWithThreads(2);
      base.threads[1] = { ...base.threads[1], updatedAt: Date.now() / 1000 - 2 * DAY, pinned };
      return base;
    }

    afterEach(() => sidebarPrefs.setHideOldThreads(true));

    it("folds day-old threads behind Show more by default", async () => {
      const user = userEvent.setup();
      setup(projectWithStale());

      expect(screen.getByText("Thread 1")).toBeInTheDocument();
      expect(screen.queryByText("Thread 2")).not.toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Show 1 more" }));
      expect(screen.getByText("Thread 2")).toBeInTheDocument();
    });

    it("keeps pinned stale threads visible", () => {
      setup(projectWithStale(true));
      expect(screen.getByText("Thread 2")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /Show \d+ more/ })).not.toBeInTheDocument();
    });

    it("keeps the selected stale thread visible", () => {
      setup(projectWithStale(), [], "thread-2");
      expect(screen.getByText("Thread 2")).toBeInTheDocument();
    });

    it("shows stale threads when the preference is off", () => {
      sidebarPrefs.setHideOldThreads(false);
      setup(projectWithStale());
      expect(screen.getByText("Thread 2")).toBeInTheDocument();
      expect(screen.queryByRole("button", { name: /Show \d+ more/ })).not.toBeInTheDocument();
    });
  });

  describe("hidden threads", () => {
    function projectWithHidden(): Project {
      const source = projectWithThreads(3);
      source.threads[1].hidden = true;
      return source;
    }

    it("folds hidden threads behind Show more and dims them once shown", async () => {
      const user = userEvent.setup();
      setup(projectWithHidden());
      expect(screen.queryByText("Thread 2")).not.toBeInTheDocument();
      expect(screen.getByText("Thread 1")).toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Show 1 more" }));
      const row = screen.getByText("Thread 2").closest("[data-sidebar-row]");
      expect(row).toHaveClass("opacity-50");
      expect(screen.getByTitle("Hidden")).toBeInTheDocument();
    });

    it("keeps a hidden thread visible while it is selected", () => {
      setup(projectWithHidden(), [], "thread-2");
      expect(screen.getByText("Thread 2")).toBeInTheDocument();
    });

    it("offers Unhide for a hidden thread and Hide below for a visible one", async () => {
      const user = userEvent.setup();
      const { onMenuAction } = setup(projectWithHidden());
      await user.click(screen.getByRole("button", { name: "Show 1 more" }));

      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("Thread 2") });
      expect(screen.getByRole("menuitem", { name: "Unhide thread" })).toBeInTheDocument();
      expect(screen.queryByRole("menuitem", { name: "Hide threads below" })).not.toBeInTheDocument();
      // Claimed, so the composer does not also read it as "interrupt the turn".
      const escapeKey = new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true });
      document.body.dispatchEvent(escapeKey);
      expect(escapeKey.defaultPrevented).toBe(true);
      await tick();
      expect(screen.queryByRole("menuitem", { name: "Unhide thread" })).not.toBeInTheDocument();

      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("Thread 1") });
      await user.click(screen.getByRole("menuitem", { name: "Hide threads below" }));
      expect(onMenuAction).toHaveBeenCalledWith(
        "hideBelow",
        expect.objectContaining({
          kind: "thread",
          thread: expect.objectContaining({ id: "thread-1" }),
          order: ["thread-1", "thread-2", "thread-3"],
        }),
      );
    });

    it("orders the thread ids the way folders draw them", async () => {
      const user = userEvent.setup();
      const source = projectWithThreads(3);
      const { onMenuAction } = setup(source, [], null, {
        sidebarLayout: {
          folders: [{ id: "work", scope: source.path, parentId: null, name: "Work", expanded: true, ordinal: 0 }],
          placements: [{ itemKey: "thread-3", scope: source.path, parentId: "work", ordinal: 0 }],
        },
      });
      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("Thread 1") });
      await user.click(screen.getByRole("menuitem", { name: "Hide threads below" }));
      expect(onMenuAction).toHaveBeenCalledWith(
        "hideBelow",
        expect.objectContaining({ order: ["thread-3", "thread-1", "thread-2"] }),
      );
    });

    it("lets the project menu unhide everything and reset the order", async () => {
      const user = userEvent.setup();
      const { onMenuAction } = setup(projectWithHidden());
      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("codex-custom") });
      await user.click(screen.getByRole("menuitem", { name: "Unhide 1 thread" }));
      expect(onMenuAction).toHaveBeenCalledWith("unhideAll", expect.objectContaining({ kind: "project" }));

      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("codex-custom") });
      await user.click(screen.getByRole("menuitem", { name: "Reset thread order" }));
      expect(onMenuAction).toHaveBeenCalledWith("resetOrder", expect.objectContaining({ kind: "project" }));
    });
  });

  describe("favorites", () => {
    it("labels the pin action as Favorite for threads", async () => {
      const user = userEvent.setup();
      const { onMenuAction } = setup(project(false, true));
      await user.pointer({ keys: "[MouseRight]", target: screen.getByText("First thread") });
      await user.click(screen.getByRole("menuitem", { name: "Unfavorite thread" }));
      expect(onMenuAction).toHaveBeenCalledWith("togglePin", expect.objectContaining({ kind: "thread" }));
    });
  });

  describe("session focus button", () => {
    it("fires onSessionFocus from the header", async () => {
      const user = userEvent.setup();
      const onSessionFocus = vi.fn();
      render(Sidebar, {
        projects: [projectWithThreads(2)],
        account: null,
        selectedThread: null,
        loading: false,
        onAddProject: vi.fn(),
        onSelectThread: vi.fn(),
        onNewThread: vi.fn(),
        onOpenSettings: vi.fn(),
        onMenuAction: vi.fn(),
        onSessionFocus,
      });
      await user.click(screen.getByTestId("session-focus"));
      expect(onSessionFocus).toHaveBeenCalledOnce();
    });

    it("collapses a project when the data's expanded flag flips", async () => {
      const { source } = setup(projectWithThreads(1));
      expect(screen.getByText("Thread 1")).toBeVisible();
      source.expanded = false;
      await waitFor(() => expect(screen.getByText("Thread 1")).not.toBeVisible());
    });
  });

  it("lists archived threads and selects them", async () => {
    const user = userEvent.setup();
    const { onSelectArchived } = setup();

    await user.click(screen.getByRole("button", { name: /Archived/ }));
    await user.click(await screen.findByRole("button", { name: /^Old research thread/ }));
    expect(onSelectArchived).toHaveBeenCalledWith(
      expect.objectContaining({ id: "archived-1", title: "Old research thread" }),
    );
  });

  describe("folders", () => {
    const folder = (id: string, scope: string, parentId: string | null = null, name = id) => ({
      id,
      scope,
      parentId,
      name,
      expanded: true,
      ordinal: 0,
    });

    it("nests a project inside a root folder and a thread inside a project folder", () => {
      const source = projectWithThreads(2);
      setup(source, [], null, {
        sidebarLayout: {
          folders: [folder("root-f", "", null, "Clients"), folder("proj-f", source.path, null, "Bugs")],
          placements: [
            { itemKey: source.path, scope: "", parentId: "root-f", ordinal: 0 },
            { itemKey: "thread-2", scope: source.path, parentId: "proj-f", ordinal: 0 },
          ],
        },
      });

      const clients = screen.getByText("Clients").closest("[data-sidebar-row]") as HTMLElement;
      expect(clients.dataset.sidebarRow).toBe("folder:root-f");
      expect(clients.parentElement?.parentElement?.textContent).toContain("codex-custom");
      const bugs = screen.getByText("Bugs").closest("[data-sidebar-row]") as HTMLElement;
      expect(bugs.dataset.sidebarScope).toBe(source.path);
      expect(bugs.parentElement?.textContent).toContain("Thread 2");
      // The project row counts the folder's thread too.
      expect(screen.getByText("Clients").parentElement?.textContent).toContain("1");
    });

    it("offers folder actions from the folder menu and a root New folder button", async () => {
      const user = userEvent.setup();
      const onNewFolder = vi.fn();
      const { onMenuAction } = setup(project(), [], null, {
        sidebarLayout: { folders: [folder("f", "", null, "Empty")], placements: [] },
        onNewFolder,
      });

      expect(screen.getByText("Drop projects here")).toBeInTheDocument();
      await user.click(screen.getByLabelText("Folder menu"));
      await user.click(screen.getByRole("menuitem", { name: "Delete folder" }));
      expect(onMenuAction).toHaveBeenCalledWith("deleteFolder", expect.objectContaining({ kind: "folder" }));

      await user.click(screen.getByLabelText("New folder"));
      expect(onNewFolder).toHaveBeenCalled();
    });

    it("marks every row draggable within its scope", () => {
      const source = project();
      setup(source);
      const rows = [...document.querySelectorAll<HTMLElement>("[data-sidebar-row]")].map((row) => [
        row.dataset.sidebarRow,
        row.dataset.sidebarScope,
      ]);
      expect(rows).toEqual([
        [`item:${source.path}`, ""],
        ["item:thread-1", source.path],
      ]);
    });
  });
});
