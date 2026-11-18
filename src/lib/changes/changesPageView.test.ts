import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { place } from "$lib/app/places";
import ChangesPage from "$lib/changes/ChangesPage.svelte";
import type { ChangeNote } from "$lib/changes/notes";
import DialogHost from "$lib/components/DialogHost.svelte";
import { previewCommands } from "$lib/services/preview/commands";

// The preview's thread works in a Stack worktree of `api` and on a git branch
// of `web`. Most tests open on Git → Working tree, whose patches are read from
// the working tree.
const THREAD = "1";

function note(extra: Partial<ChangeNote> = {}): ChangeNote {
  return {
    id: "n1",
    root: "/repos/api",
    repoLabel: "api",
    segmentId: "staged",
    segmentLabel: "staged changes",
    path: "src/charge.ts",
    side: "RIGHT",
    startLine: null,
    line: 2,
    excerpt: "",
    body: "Check the amount first.",
    replacement: null,
    ...extra,
  };
}

function setup(notes: ChangeNote[] = [], tab: "thread" | "git" = "git") {
  place(`changes:${THREAD}`, () => ({
    tab,
    gitMode: "status" as const,
    segment: null,
    collapsedDirs: [],
    viewed: [],
    collapsed: [],
    notes,
  }));
  render(DialogHost);
  render(ChangesPage, {
    threadId: THREAD,
    cwd: "/repos/api",
    title: "Custom frontend skeleton",
    onBack: vi.fn(),
    backLabel: "Thread",
    onOpenThread: vi.fn(),
  });
  return userEvent.setup();
}

afterEach(() => vi.restoreAllMocks());

describe("Changes page", () => {
  it("opens on what this thread changed, and switches to what git says", async () => {
    const user = setup([], "thread");
    // The rail is drawn again for each scope's read.
    const rail = () => screen.getByRole("navigation", { name: "Change segments" });
    await waitFor(() => expect(within(rail()).getByText("This thread")).toBeInTheDocument());
    expect(within(rail()).queryByText("Staged")).toBeNull();

    await user.click(screen.getByRole("radio", { name: "Git" }));
    await waitFor(() => expect(within(rail()).getByText("Staged")).toBeInTheDocument());
    expect(within(rail()).getByText("Unstaged")).toBeInTheDocument();
    expect(within(rail()).queryByText("This thread")).toBeNull();

    await user.click(screen.getByRole("radio", { name: "Branch vs base" }));
    await waitFor(() => expect(within(rail()).getByText("billing/charge · #42")).toBeInTheDocument());
    expect(within(rail()).getByText("vs #41")).toBeInTheDocument();
  });

  it("asks before discarding notes that haven't been sent", async () => {
    const user = setup([note()]);
    const discard = await screen.findByRole("button", { name: "Discard" });

    await user.click(discard);
    let dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Discard 1 note?")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByText(/1 note\s+waiting/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Discard" }));
    dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(screen.queryByText(/waiting/)).toBeNull());
    expect(screen.queryByRole("button", { name: "Discard" })).toBeNull();
  });

  it("holds the diffs' place while their patches are read, rather than drawing empty files", async () => {
    const waiting: (() => void)[] = [];
    const original = previewCommands.gitWorkingDiff;
    const read = vi
      .spyOn(previewCommands, "gitWorkingDiff")
      .mockImplementation(
        (...args) => new Promise((resolve) => waiting.push(() => resolve(original?.(...args)))) as never,
      );
    setup();

    expect(await screen.findByLabelText("Loading the diff")).toBeInTheDocument();
    read.mockRestore();
    for (const finish of waiting) finish();
    await waitFor(() => expect(screen.queryByLabelText("Loading the diff")).toBeNull());
  });

  it("says when the diff can't be read, and reads it again", async () => {
    vi.spyOn(previewCommands, "gitWorkingDiff").mockRejectedValueOnce(new Error("git: index.lock exists"));
    const user = setup();

    const alert = await screen.findByRole("alert");
    expect(within(alert).getByText("Couldn't read the diff")).toBeInTheDocument();
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });
});
