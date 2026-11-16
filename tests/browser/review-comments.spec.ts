// The file rail's Comments view jumps to a thread wherever it is: in a far
// file, folded, whose rows have never been drawn.

import { expect, type Page, test } from "@playwright/test";

const name = (index: number) => `file-${String(index).padStart(2, "0")}.ts`;
const fileAt = (index: number) => `[data-file="src/large/${name(index)}"]`;

async function openPr(page: Page) {
  await page.setViewportSize({ width: 1500, height: 800 });
  await page.goto("/?largeDiff=40x150");
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Add pull-request review view").first().click();
  const diffs = page.getByRole("region", { name: "Diffs" });
  await expect(diffs.locator(".ln").first()).toBeVisible();
  return { diffs, pane: page.locator("[data-diff-pane]") };
}

/** Put the page `into` pixels past the top of a file. */
async function scrollInto(page: Page, index: number, into: number) {
  await page.locator(fileAt(index)).evaluate((element, into) => {
    const pane = element.closest("[data-diff-pane]") as HTMLElement;
    pane.scrollTop += element.getBoundingClientRect().top - pane.getBoundingClientRect().top + into;
  }, into);
}

test("the Comments view jumps to a thread in a far, folded file", async ({ page }) => {
  const { diffs, pane } = await openPr(page);
  const far = page.locator(fileAt(36));

  // Leave a thread deep in a far file: a comment, submitted with the review.
  await scrollInto(page, 36, 2100);
  await far.getByRole("button", { name: "Select line 110", exact: true }).click();
  await page.keyboard.press("c");
  await page.getByRole("textbox", { name: /^Comment on line 110/ }).fill("Is this the far thread?");
  await page.getByRole("button", { name: "Add to review" }).click();
  await page.getByRole("button", { name: /^Submit review/ }).click();
  const thread = diffs.getByRole("group", { name: `Thread on src/large/${name(36)}:110` });
  await expect(thread).toBeVisible();

  // Fold every file and go back to the top: the far file's rows are gone.
  await page.getByRole("button", { name: "Collapse all", exact: true }).click();
  await pane.evaluate((element) => (element.scrollTop = 0));
  await expect(thread).toHaveCount(0);
  await expect(far.locator(".ln")).toHaveCount(0);

  const rail = page.getByRole("navigation", { name: "Changed files" });
  await rail.getByRole("radio", { name: /^Comments/ }).click({ force: true });
  await rail.getByTitle(`src/large/${name(36)}:110`).click();

  await expect(thread).toBeInViewport();
  await expect(thread).toBeFocused();
  await expect(page.getByRole("button", { name: `Toggle src/large/${name(36)}` })).toHaveAttribute(
    "aria-expanded",
    "true",
  );
});
