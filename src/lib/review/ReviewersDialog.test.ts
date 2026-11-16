import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import ReviewersDialog from "$lib/review/ReviewersDialog.svelte";
import type { GitHubPerson } from "$lib/types";

const person = (login: string, extra: Partial<GitHubPerson> = {}): GitHubPerson => ({
  login,
  name: null,
  avatarUrl: null,
  isTeam: false,
  ...extra,
});

const people = new Map(
  [person("ciaran"), person("jo-r", { name: "Jo Rivera" }), person("mira-k"), person("core", { isTeam: true })].map(
    (entry) => [entry.login, entry],
  ),
);

function setup(submit = vi.fn(async () => {})) {
  const close = vi.fn();
  render(ReviewersDialog, { number: 412, author: "ciaran", requested: ["jo-r", "core"], people, submit, close });
  return { user: userEvent.setup(), submit, close };
}

const asked = () => within(screen.getByRole("region", { name: "Asked to review" }));

describe("Reviewers", () => {
  it("lists who is asked, and removes one, a team as a team", async () => {
    const { user, submit, close } = setup();
    expect(asked().getByText("jo-r")).toBeInTheDocument();
    expect(asked().getByText("Team")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Remove core" }));
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(submit).toHaveBeenCalledWith([], [{ login: "core", isTeam: true }]);
    expect(close).toHaveBeenCalledWith(true);
  });

  it("adds someone the inbox knows from the picker, never the author", async () => {
    const { user, submit } = setup();
    await user.click(screen.getByRole("combobox", { name: "Add a reviewer" }));
    const options = screen.getAllByRole("option").map((option) => option.textContent?.trim());
    // Not the author, nor who is already asked.
    expect(options).toEqual([expect.stringContaining("mira-k")]);

    await user.click(screen.getByRole("option", { name: /mira-k/ }));
    expect(asked().getByText("mira-k")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(submit).toHaveBeenCalledWith([{ login: "mira-k", isTeam: false }], []);
  });

  it("adds a login typed in that the inbox doesn't know", async () => {
    const { user, submit } = setup();
    await user.type(screen.getByRole("combobox", { name: "Add a reviewer" }), "@octo-cat");
    await user.click(screen.getByRole("button", { name: "Add" }));

    expect(asked().getByText("octo-cat")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(submit).toHaveBeenCalledWith([{ login: "octo-cat", isTeam: false }], []);
  });

  it("stays open with GitHub's refusal", async () => {
    const { user, close } = setup(
      vi.fn(async () => {
        throw new Error("Reviews may only be requested from collaborators");
      }),
    );
    await user.click(screen.getByRole("button", { name: "Remove jo-r" }));
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Reviews may only be requested from collaborators");
    expect(close).not.toHaveBeenCalled();
  });
});
