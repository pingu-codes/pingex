import { render, screen } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import LoadError from "$lib/components/LoadError.svelte";

describe("LoadError", () => {
  it("says what failed and why, with no buttons unless asked", () => {
    render(LoadError, { title: "Couldn't load this pull request", message: "gh timed out" });
    const alert = screen.getByRole("alert");
    expect(alert).toHaveTextContent("Couldn't load this pull request");
    expect(alert).toHaveTextContent("gh timed out");
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("retries once while a retry runs, then again after it settles", async () => {
    const user = userEvent.setup();
    let finish!: () => void;
    const onRetry = vi.fn(
      () =>
        new Promise<void>((done) => {
          finish = done;
        }),
    );
    render(LoadError, { title: "Couldn't load the checks", message: "502", onRetry });

    await user.click(screen.getByRole("button", { name: "Try again" }));
    const busy = screen.getByRole("button", { name: "Trying again…" });
    expect(busy).toBeDisabled();
    await user.click(busy);
    expect(onRetry).toHaveBeenCalledTimes(1);

    finish();
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(onRetry).toHaveBeenCalledTimes(2);
  });

  it("can be dismissed", async () => {
    const user = userEvent.setup();
    const onDismiss = vi.fn();
    render(LoadError, { title: "Couldn't post the reply", message: "Not found", onDismiss });
    await user.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(onDismiss).toHaveBeenCalledOnce();
  });
});
