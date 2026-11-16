import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import EditPrDialog from "$lib/review/EditPrDialog.svelte";

function setup(submit = vi.fn(async () => {})) {
  const close = vi.fn();
  render(EditPrDialog, { number: 412, title: "Harness driver trait", body: "Adds the trait.", submit, close });
  return { user: userEvent.setup(), submit, close };
}

describe("Edit title and description", () => {
  it("sends only what changed, and closes once saved", async () => {
    const { user, submit, close } = setup();
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();

    const title = screen.getByRole("textbox", { name: "Title" });
    await user.clear(title);
    await user.type(title, "Harness driver trait, take two ");
    await user.click(save);

    expect(submit).toHaveBeenCalledWith({ title: "Harness driver trait, take two" });
    expect(close).toHaveBeenCalledWith(true);
  });

  it("sends a new description as typed, in a plain text box", async () => {
    const { user, submit } = setup();
    await user.type(screen.getByRole("textbox", { name: "Description" }), "\n\nCloses #400.");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(submit).toHaveBeenCalledWith({ body: "Adds the trait.\n\nCloses #400." });
  });

  it("won't save an empty title", async () => {
    const { user } = setup();
    await user.clear(screen.getByRole("textbox", { name: "Title" }));

    expect(screen.getByText("A pull request needs a title.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
  });

  it("stays open with GitHub's refusal", async () => {
    const { user, close } = setup(
      vi.fn(async () => {
        throw new Error("Validation Failed: title is too long");
      }),
    );
    await user.type(screen.getByRole("textbox", { name: "Title" }), "!");
    await user.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Validation Failed: title is too long");
    expect(close).not.toHaveBeenCalled();
  });
});
