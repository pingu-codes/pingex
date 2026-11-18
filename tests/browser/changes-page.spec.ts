import { expect, type Page, test } from "@playwright/test";

// The preview thread works in a Stack worktree of `api` (#41 below #42, which
// is checked out with staged and unstaged edits) and on a git branch of `web`.

async function openChanges(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: /Custom frontend skeleton/ }).click();
  await expect(page.getByRole("button", { name: "Worked for 24s" })).toBeVisible();
  await page.getByRole("button", { name: "Open Changes" }).click();
  await expect(page.getByRole("heading", { name: "Changes", exact: true })).toBeVisible();
}

function rail(page: Page) {
  return page.getByRole("navigation", { name: "Change segments" });
}

function diffs(page: Page) {
  return page.getByRole("region", { name: "Diffs" });
}

test("opens on what this thread changed, and the Git tab says what git does", async ({ page }) => {
  await openChanges(page);
  const segments = rail(page);
  await expect(segments.getByRole("region", { name: "api" })).toBeVisible();
  await expect(segments.getByRole("region", { name: "web" })).toBeVisible();

  // This thread: one segment against the thread's start.
  await expect(segments.getByRole("button", { name: /This thread/ })).toHaveAttribute("aria-current", "true");
  await expect(diffs(page).getByText("compared with")).toContainText("when this thread started");
  await expect(diffs(page).locator('[data-file="notes/plan.md"]')).toBeVisible();

  // Git → Working tree: staged and unstaged, never the PR's commits.
  await page.getByRole("radio", { name: "Git" }).check({ force: true });
  await expect(segments.getByRole("button", { name: /Staged/ })).toHaveAttribute("aria-current", "true");
  await expect(diffs(page).locator('[data-file="src/billing/charge.ts"]')).toBeVisible();
  await segments.getByRole("button", { name: /Unstaged/ }).click();
  await expect(diffs(page).locator('[data-file="notes/plan.md"]')).toBeVisible();
  await expect(segments.getByRole("button", { name: /#42/ })).toHaveCount(0);

  // Unpushed: what the upstream lacks.
  await page.getByRole("radio", { name: "Unpushed" }).check({ force: true });
  await expect(diffs(page).locator('[data-file="src/billing/charge.test.ts"]')).toBeVisible();
  await expect(diffs(page).getByText("compared with")).toContainText("origin/billing/charge");

  // Branch vs base: the checked-out PR against the one below it.
  await page.getByRole("radio", { name: "Branch vs base" }).check({ force: true });
  await expect(segments.getByRole("button", { name: /billing\/charge · #42/ })).toBeVisible();
  await expect(diffs(page).getByText("compared with")).toContainText("#41");
  await segments.getByRole("button", { name: /billing-ui/ }).click();
  await expect(diffs(page).locator('[data-file="src/routes/billing/+page.svelte"]')).toBeVisible();
});

test("sends notes on lines back to the agent as one message", async ({ page }) => {
  await openChanges(page);
  const file = diffs(page).locator('[data-file="src/billing/charge.ts"]');
  await file.getByRole("button", { name: "Select line 2", exact: true }).first().click();
  await page.keyboard.press("c");
  await page.getByPlaceholder("Leave a comment").fill("Guard against a negative amount.");
  await page.getByRole("button", { name: "Add note" }).click();
  await expect(file.getByText("Guard against a negative amount.")).toBeVisible();

  await page.getByRole("button", { name: "Send 1 note to agent" }).click();
  await expect(page.getByRole("button", { name: "Send notes to agent" })).toBeDisabled();

  await page.getByRole("button", { name: "Thread", exact: true }).click();
  await expect(page.getByText("I left a note on your changes:").first()).toBeVisible();
  await expect(page.getByText("Guard against a negative amount.").first()).toBeVisible();
});

test("] and v walk the files as on the review page: the rail follows, and a viewed file folds", async ({ page }) => {
  // Wide enough for the file rail beside the segments.
  await page.setViewportSize({ width: 1500, height: 800 });
  await openChanges(page);
  const current = page.getByRole("navigation", { name: "Changed files" }).locator('[aria-current="true"]');
  await expect(current).toHaveText("charge.ts");

  await page.keyboard.press("]");
  await expect(current).toHaveText("plan.md");

  await page.keyboard.press("v");
  await expect(page.getByRole("checkbox", { name: "Viewed notes/plan.md" })).toBeChecked();
  await expect(page.getByRole("button", { name: "Toggle notes/plan.md" })).toHaveAttribute("aria-expanded", "false");
});

test("opens on the file chosen in the overview, and Back returns to the thread", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: /Custom frontend skeleton/ }).click();
  await expect(page.getByRole("button", { name: "Worked for 24s" })).toBeVisible();
  const overview = page.getByRole("menu", { name: "Thread overview panel" });
  await overview.getByTitle("notes/plan.md").click();
  await expect(rail(page).getByRole("button", { name: /This thread/ })).toHaveAttribute("aria-current", "true");
  await page.getByRole("button", { name: "Thread", exact: true }).click();
  await expect(page.getByRole("button", { name: "Worked for 24s" })).toBeVisible();

  // The overview's Git toggle lists the working tree, and opens on it.
  await overview.getByRole("radio", { name: "Git" }).check({ force: true });
  await overview.getByTitle("src/billing/charge.ts").click();
  await expect(rail(page).getByRole("button", { name: /Staged/ })).toHaveAttribute("aria-current", "true");
  await page.getByRole("button", { name: "Thread", exact: true }).click();
  await expect(page.getByRole("button", { name: "Worked for 24s" })).toBeVisible();
});

test("Escape goes back to the thread, once nothing on the page is selected", async ({ page }) => {
  await openChanges(page);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("button", { name: "Worked for 24s" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Changes", exact: true })).toBeHidden();
});
