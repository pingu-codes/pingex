import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import DialogHost from "$lib/components/DialogHost.svelte";
import { UPDATE_SETTLE } from "$lib/review/prManagement.svelte";
import ReviewView from "$lib/review/ReviewView.svelte";
import { commands } from "$lib/services/homeRouting";
import { previewCommands } from "$lib/services/preview/commands";
import { seedPreviewDesk } from "$lib/services/preview/desk";
import { addedFile, deskRepository, inboxPr, prCheckout, prDetail } from "$lib/services/preview/factories";

vi.mock("$lib/services/homeRouting", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/services/homeRouting")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      startTurn: vi.fn(async () => ({ id: "turn-1", items: [], status: "inProgress" })),
      reviewListPrs: vi.fn(actual.commands.reviewListPrs),
    },
  };
});

// In browser mode (isTauri() === false) the review API serves the preview
// desk, so the whole view renders without Tauri.
describe("ReviewView", () => {
  const pr = inboxPr({ number: 128, title: "Add pull-request review view" });
  const loader = ["import { readFileSync } from 'fs';", "", "export function load(path: string) {", "  if (!path) {"];
  const files = [addedFile("src/lib/loader.ts", [...loader, "    throw new Error('path is required');", "  }"])];
  const seed = (checkedOut: boolean, ahead = 0) =>
    seedPreviewDesk({
      repositories: [
        deskRepository("me/repo", {
          repository: { path: "/repo" },
          prs: [pr],
          details: [prDetail(pr, { files })],
          checkouts: checkedOut ? [prCheckout(128, { path: "/wt/pr-128", ahead })] : [],
        }),
      ],
    });
  beforeEach(() => seed(true));

  it("opened onto a PR, does not read the PR list", async () => {
    vi.mocked(commands.reviewListPrs).mockClear();
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });

    await screen.findByRole("heading", { name: "Add pull-request review view" });
    expect(commands.reviewListPrs).not.toHaveBeenCalled();
  });

  it("shows a PR's review page", async () => {
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });

    await screen.findByRole("heading", { name: "Add pull-request review view" });
    expect(screen.getByRole("region", { name: "src/lib/loader.ts" })).toBeInTheDocument();
    expect(screen.getByRole("complementary", { name: "Your review" })).toBeInTheDocument();
  });

  it("asks an agent about selected lines in a thread filed under the PR", async () => {
    const user = userEvent.setup();
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });

    const loader = within(await screen.findByRole("region", { name: "src/lib/loader.ts" }));
    await user.click(loader.getByRole("button", { name: "Select line 4" }));
    await user.click(
      within(screen.getByRole("toolbar", { name: "Line 4" })).getByRole("button", { name: "Ask agent" }),
    );

    await waitFor(() => expect(commands.startTurn).toHaveBeenCalledOnce());
    const [threadId, input, options] = vi.mocked(commands.startTurn).mock.calls[0];
    const prompt = (input as { text: string }[])[0].text;
    expect(prompt).toContain("src/lib/loader.ts:4");
    expect(prompt).toContain("if (!path) {");
    // Filed under the PR, in its worktree, where it may write.
    const link = (await commands.reviewPrLinks()).find((entry) => entry.threadId === threadId);
    expect(link).toMatchObject({ prNumber: 128, checkoutPath: "/wt/pr-128" });
    expect(options).toMatchObject({ sandboxMode: "workspace-write" });
  });

  it("asks nothing of an agent, nor runs locally, until the PR is checked out", async () => {
    seed(false);
    const user = userEvent.setup();
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });

    const loader = within(await screen.findByRole("region", { name: "src/lib/loader.ts" }));
    await user.click(loader.getByRole("button", { name: "Select line 4" }));
    const ask = within(screen.getByRole("toolbar", { name: "Line 4" })).getByRole("button", { name: "Ask agent" });
    await waitFor(() => expect(ask).toBeDisabled());
    expect(ask).toHaveAttribute("title", "Check out first");
    expect(screen.getByRole("button", { name: "Run locally" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Work on this PR" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Check out" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Run locally" })).toBeEnabled());
  });

  it("names where its way back leads", async () => {
    render(ReviewView, {
      repoDir: "/repo",
      initialPr: 128,
      onBack: vi.fn(),
      backLabel: "#99",
    });

    await screen.findByRole("heading", { name: "Add pull-request review view" });
    expect(screen.getByRole("button", { name: "#99" })).toBeInTheDocument();
  });

  it("goes back from a PR it opened on to wherever it was opened from", async () => {
    const user = userEvent.setup();
    const onBack = vi.fn();
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack });

    await screen.findByRole("heading", { name: "Add pull-request review view" });
    await user.click(screen.getByRole("button", { name: "Pull requests" }));
    expect(onBack).toHaveBeenCalledOnce();
  });

  it("shows no breadcrumb without a way back, as inside the Stack page", async () => {
    render(ReviewView, { repoDir: "/repo", initialPr: 128 });

    await screen.findByRole("heading", { name: "Add pull-request review view" });
    expect(screen.queryByRole("button", { name: "Pull requests" })).toBeNull();
  });

  it("pushes to the PR once however often Push to PR is clicked, and shows it pushing", async () => {
    seed(true, 2);
    render(DialogHost);
    const user = userEvent.setup();
    let finish = () => {};
    const push = vi
      .spyOn(previewCommands, "reviewPushToPr")
      .mockImplementation(() => new Promise((resolve) => (finish = () => resolve(null as never))) as never);
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });

    const button = await screen.findByRole("button", { name: "Push to PR" });
    fireEvent.click(button);
    fireEvent.click(button);
    // Not the viewer's PR: pushing to the author's branch is asked first, once.
    const dialogs = await screen.findAllByRole("dialog");
    expect(dialogs).toHaveLength(1);
    await user.click(within(dialogs[0]).getByRole("button", { name: "Push to their branch" }));

    await waitFor(() => expect(screen.getByRole("button", { name: "Pushing…" })).toBeDisabled());
    await waitFor(() => expect(push).toHaveBeenCalled());
    expect(push).toHaveBeenCalledOnce();
    finish();
    await waitFor(() => expect(screen.getByRole("button", { name: "Push to PR" })).toBeEnabled());
    push.mockRestore();
  });
});

describe("the PR menu", () => {
  const pr = inboxPr({ number: 128, title: "Add pull-request review view", author: "jo-r" });
  const seed = (fields: { checkedOut?: boolean; behind?: number; closed?: boolean } = {}) =>
    seedPreviewDesk({
      repositories: [
        deskRepository("me/repo", {
          repository: { path: "/repo" },
          prs: fields.closed ? [] : [pr],
          closed: fields.closed ? [pr] : [],
          checkouts: fields.checkedOut ? [prCheckout(128, { path: "/wt/pr-128" })] : [],
          behind: fields.behind ? { 128: fields.behind } : {},
        }),
      ],
    });

  async function openMenu(user: ReturnType<typeof userEvent.setup>) {
    await screen.findByRole("heading", { name: "Add pull-request review view" });
    const button = screen.getByRole("button", { name: "Pull request actions" });
    await waitFor(() => expect(button).toBeEnabled());
    await user.click(button);
    return screen.findByRole("menu", { name: "Pull request 128" });
  }

  function setup() {
    render(DialogHost);
    render(ReviewView, { repoDir: "/repo", initialPr: 128, onBack: vi.fn() });
    return userEvent.setup();
  }

  it("merges with a method the repository allows, then shows the PR merged with only its edit left", async () => {
    seed();
    const user = setup();
    const menu = await openMenu(user);
    await user.click(within(menu).getByRole("menuitem", { name: "Merge" }));
    await user.click(await screen.findByRole("menuitem", { name: "Squash and merge" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Merge #128?")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Squash and merge" }));

    expect(await screen.findByText("Merged")).toBeInTheDocument();
    const after = await openMenu(user);
    expect(
      within(after)
        .getAllByRole("menuitem")
        .map((item) => item.textContent?.trim()),
    ).toEqual(["Edit title and description…"]);
  });

  it("updates a lone PR's branch from its base, saying so while GitHub works", async () => {
    seed({ behind: 3 });
    UPDATE_SETTLE.ms = 0;
    const update = vi.spyOn(previewCommands, "reviewUpdateBranch");
    const user = setup();
    const menu = await openMenu(user);
    await user.click(within(menu).getByRole("menuitem", { name: "Update branch from main" }));

    await waitFor(() => expect(update).toHaveBeenCalledWith("/repo", 128, pr.headSha));
    update.mockRestore();
    UPDATE_SETTLE.ms = 4000;
  });

  it("reopens a closed PR", async () => {
    seed({ closed: true });
    const user = setup();
    expect(await screen.findByText("Closed")).toBeInTheDocument();
    const menu = await openMenu(user);
    expect(within(menu).queryByRole("menuitem", { name: /Close pull request/ })).toBeNull();
    await user.click(within(menu).getByRole("menuitem", { name: "Reopen pull request" }));

    await waitFor(() => expect(screen.queryByText("Closed")).toBeNull());
  });

  it("starts an agent review from the Start review dialog, once the PR is checked out", async () => {
    seed();
    const user = setup();
    let menu = await openMenu(user);
    expect(within(menu).getByRole("menuitem", { name: "Start agent review" })).toHaveAttribute("data-disabled");
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Check out" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Run locally" })).toBeEnabled());

    menu = await openMenu(user);
    await user.click(within(menu).getByRole("menuitem", { name: "Start agent review" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Review #128")).toBeInTheDocument();
  });
});
