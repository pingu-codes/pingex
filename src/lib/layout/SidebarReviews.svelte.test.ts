import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { menuAction } from "$lib/app/actions.svelte";
import { closeAllDialogs } from "$lib/app/dialogs.svelte";
import DialogHost from "$lib/components/DialogHost.svelte";
import Sidebar from "$lib/layout/Sidebar.svelte";
import { resetAgentReviews } from "$lib/review/agentReviews.svelte";
import { prLinks, resetPrLinks } from "$lib/review/prLinks.svelte";
import { seedPreviewDesk } from "$lib/services/preview/desk";
import { agentReview, deskRepository, inboxPr, threadSummary } from "$lib/services/preview/factories";
import type { PrLink, Project } from "$lib/types";

vi.mock("$lib/services/homeRouting", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/services/homeRouting")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      setProjectExpanded: vi.fn(() => Promise.resolve(null)),
      gitStatus: vi.fn(() => Promise.reject(new Error("not in tests"))),
    },
  };
});

const repo = "/Users/ciaran/Projects/codex-custom";

function link(threadId: string, overrides: Partial<PrLink> = {}): PrLink {
  return {
    threadId,
    repoKey: repo,
    prNumber: 126,
    mine: false,
    checkoutPath: null,
    gitBranch: "octo/worktrees",
    startSha: "6".repeat(40),
    createdAt: 1,
    closedAt: null,
    ...overrides,
  };
}

function setup(extra: Project[] = [], onOpenReview = vi.fn()) {
  const project: Project = {
    path: repo,
    name: "codex-custom",
    kind: "folder",
    workspaceId: null,
    archived: false,
    instructions: "",
    sources: [],
    pinned: false,
    expanded: true,
    threads: [
      threadSummary({ id: "diff", title: "Diff review of #126", cwd: repo }),
      threadSummary({ id: "plain", title: "Plain thread", cwd: repo }),
      threadSummary({ id: "mine", title: "Address review on #128", cwd: repo }),
    ],
  };
  render(DialogHost);
  render(Sidebar, {
    projects: [project, ...extra],
    onOpenReview,
    account: null,
    selectedThread: null,
    loading: false,
    onAddProject: vi.fn(),
    onSelectThread: vi.fn(),
    onNewThread: vi.fn(),
    onOpenSettings: vi.fn(),
    onMenuAction: menuAction,
  });
}

describe("Sidebar Reviews group", () => {
  beforeEach(() => {
    // Someone's #126 and my #128, with a thread filed under each.
    seedPreviewDesk({
      repositories: [
        deskRepository("ciaran/codex-custom", {
          repository: { path: repo },
          prs: [
            inboxPr({ number: 126, title: "Native git worktree service", author: "octo-helper" }),
            inboxPr({ number: 128, title: "Add pull-request review view" }),
          ],
        }),
      ],
      links: [link("diff"), link("mine", { prNumber: 128, mine: true, checkoutPath: "/wt/review" })],
    });
    resetPrLinks();
    resetAgentReviews();
    closeAllDialogs();
  });

  it("files threads on other people's PRs under Reviews and keeps my worktree threads in place with a PR chip", async () => {
    setup();
    const reviews = await screen.findByTestId("reviews-group");

    expect(within(reviews).getByText("Diff review of #126")).toBeTruthy();
    expect(within(reviews).queryByText("Plain thread")).toBeNull();
    expect(within(reviews).queryByText("Address review on #128")).toBeNull();
    expect(screen.getAllByText("Diff review of #126")).toHaveLength(1);
    const mine = screen.getByText("Address review on #128").closest("button") as HTMLElement;
    expect(within(mine).getByTestId("pr-chip").textContent).toContain("#128");
  });

  it("moves a thread to another PR from its menu, keeping where it started", async () => {
    setup();
    const reviews = await screen.findByTestId("reviews-group");
    await userEvent.click(within(reviews).getByRole("button", { name: "Thread menu" }));
    await userEvent.click(await screen.findByRole("menuitem", { name: /Move to PR/ }));
    await userEvent.click(await screen.findByRole("button", { name: /#128/ }));

    await waitFor(() => expect(prLinks.byThread.diff?.prNumber).toBe(128));
    expect(prLinks.byThread.diff).toMatchObject({ mine: true, startSha: "6".repeat(40) });
    // Now my PR without a worktree: still under Reviews, with the new number.
    await waitFor(() =>
      expect(within(screen.getByTestId("reviews-group")).getByTestId("pr-chip").textContent).toContain("#128"),
    );
  });
});

describe("Sidebar agent reviews", () => {
  const prs = [
    inboxPr({ number: 126, title: "Native git worktree service", author: "octo-helper" }),
    inboxPr({ number: 128, title: "Add pull-request review view", author: "octo-helper" }),
  ];
  const worktree: Project = {
    path: "/wt/pr-126",
    name: "pr-126",
    kind: "worktree",
    workspaceId: null,
    archived: false,
    instructions: "",
    sources: [],
    pinned: false,
    expanded: true,
    threads: [],
    purpose: { kind: "managedPr", repoDir: repo, number: 126 },
  };

  beforeEach(() => {
    seedPreviewDesk({
      repositories: [deskRepository("ciaran/codex-custom", { repository: { path: repo }, prs })],
      links: [link("diff"), link("agent")],
      agentReviews: [
        agentReview(repo, "ciaran/codex-custom", prs[0], {
          id: "run",
          status: "running",
          threadId: "agent",
          startedAt: Date.now(),
          createdAt: 2,
        }),
        agentReview(repo, "ciaran/codex-custom", prs[1], { id: "wait", createdAt: 1 }),
      ],
    });
    resetPrLinks();
    resetAgentReviews();
    closeAllDialogs();
  });

  function withAgentThread(): Project {
    return {
      ...worktree,
      path: "/home/worktrees-review/codex-custom/run",
      name: "run",
      purpose: null,
      threads: [
        threadSummary({ id: "agent", title: "Review PR #126 …", cwd: "/home/worktrees-review/codex-custom/run" }),
      ],
    };
  }

  it("files each review under its PR's worktree, or the repository's Agent reviews group while queued", async () => {
    const onOpenReview = vi.fn();
    setup([worktree, withAgentThread()], onOpenReview);
    await waitFor(() => expect(screen.getAllByTestId("agent-reviews-group")).toHaveLength(2));
    const [inRepo, inWorktree] = screen.getAllByTestId("agent-reviews-group");

    const running = within(inWorktree).getByTestId("agent-review-row");
    expect(running.textContent).toContain("Review #126");
    expect(within(running).getByTestId("agent-review-status").textContent).toMatch(/Running/);
    // Filed once: not in Reviews, not under its throwaway worktree.
    expect(screen.queryByText("Review PR #126 …")).toBeNull();
    expect(within(screen.getByTestId("reviews-group")).queryAllByTestId("agent-review-row")).toHaveLength(0);

    const queued = within(inRepo).getByTestId("agent-review-row");
    expect(queued.textContent).toContain("Review #128");
    expect(within(queued).getByTestId("agent-review-status").textContent).toBe("Queued");
    await userEvent.click(within(queued).getByRole("button", { name: /Review #128/ }));
    expect(onOpenReview).toHaveBeenCalledWith(repo, 128);
    expect(screen.getAllByTestId("active-review-marker").length).toBeGreaterThan(0);
  });

  it("falls back to the repository when the PR has no worktree", async () => {
    setup([withAgentThread()]);
    await waitFor(() => expect(screen.getAllByTestId("agent-review-row")).toHaveLength(2));
    expect(screen.getAllByTestId("agent-reviews-group")).toHaveLength(1);
  });
});
