// The PR page's header and menu follow the PR's state: an open PR offers
// Update branch from its base and the repository's merge methods; once merged
// the header says so and the menu leaves only the edit.

import { expect, test } from "@playwright/test";

test("a merged PR's header says Merged, and its menu offers neither Merge nor Close", async ({ page }) => {
  await page.setViewportSize({ width: 1500, height: 800 });
  await page.goto("/");
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Add pull-request review view").first().click();
  await expect(page.getByRole("heading", { name: "Add pull-request review view" })).toBeVisible();

  const actions = page.getByRole("button", { name: "Pull request actions" });
  await actions.click();
  const menu = page.getByRole("menu", { name: /^Pull request \d+$/ });
  // #128 is alone and behind main: GitHub can bring main in.
  await expect(menu.getByRole("menuitem", { name: "Update branch from main" })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Merge", exact: true }).click();
  await page.getByRole("menuitem", { name: "Squash and merge" }).click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toHaveAccessibleName(/^Merge #\d+\?$/);
  await dialog.getByRole("button", { name: "Squash and merge" }).click();

  await expect(page.locator("header").getByText("Merged", { exact: true })).toBeVisible();
  await actions.click();
  await expect(menu.getByRole("menuitem")).toHaveText(["Edit title and description…"]);
});
