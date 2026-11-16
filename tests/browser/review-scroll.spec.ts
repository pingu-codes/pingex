// The review page scrolls as one page: the topbar leaves with the code, the
// rails stay, and Your review folds to a strip that keeps its draft.

import { expect, type Page, test } from "@playwright/test";

async function openPr(page: Page, shape = "40x150") {
  await page.setViewportSize({ width: 1500, height: 800 });
  await page.goto(`/?largeDiff=${shape}`);
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Add pull-request review view").first().click();
  const diffs = page.getByRole("region", { name: "Diffs" });
  await expect(diffs.locator(".ln").first()).toBeVisible();
  return { diffs, pane: page.locator("[data-diff-pane]") };
}

test("the topbar scrolls away, and Back to top brings it back", async ({ page }) => {
  const { pane } = await openPr(page);
  const topbar = page.getByRole("button", { name: "Pull requests", exact: true }).last();
  const backToTop = page.getByRole("button", { name: "Back to top" });
  const yourReview = page.getByRole("complementary", { name: "Your review" });
  const tree = page.getByRole("navigation", { name: "Changed files" });

  await expect(topbar).toBeInViewport();
  await expect(backToTop).toBeHidden();

  await pane.evaluate((element) => (element.scrollTop = 3000));
  await expect(topbar).not.toBeInViewport();
  await expect(backToTop).toBeVisible();
  // The rails stay on screen, pinned to the top of the page.
  await expect(yourReview).toBeInViewport();
  await expect(tree).toBeInViewport();
  const paneTop = (await pane.boundingBox())!.y;
  expect((await tree.boundingBox())!.y).toBe(paneTop);

  await backToTop.click();
  expect(await pane.evaluate((element) => element.scrollTop)).toBe(0);
  await expect(topbar).toBeInViewport();
  await expect(backToTop).toBeHidden();
});

test("a partly scrolled topbar has no Back to top", async ({ page }) => {
  const { pane } = await openPr(page);
  await pane.evaluate((element) => (element.scrollTop = 10));
  await page.waitForTimeout(100);
  await expect(page.getByRole("button", { name: "Back to top" })).toBeHidden();
});

test("Your review collapses, keeps its draft, and stays collapsed on the next PR open", async ({ page }) => {
  const { diffs } = await openPr(page);
  const summary = page.getByRole("textbox", { name: "Summary" });
  const collapse = page.getByRole("button", { name: "Collapse Your review" });
  const expand = page.getByRole("button", { name: "Expand Your review" });
  await summary.fill("half written");
  const narrow = (await diffs.boundingBox())!.width;

  await collapse.click();
  await expect(summary).toBeHidden();
  await expect(expand).toBeVisible();
  expect((await diffs.boundingBox())!.width).toBeGreaterThan(narrow + 200);

  await expand.click();
  await expect(summary).toHaveValue("half written");
  await expect(expand).toBeHidden();

  await collapse.click();
  await page.reload();
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Add pull-request review view").first().click();
  await expect(expand).toBeVisible();
  await expect(summary).toBeHidden();
});

test("the shortcuts card shows wherever the page is scrolled", async ({ page }) => {
  const { pane } = await openPr(page);
  await pane.evaluate((element) => (element.scrollTop = 3000));
  await expect(page.getByRole("button", { name: "Back to top" })).toBeVisible();
  await page.keyboard.press("?");
  await expect(page.getByRole("dialog", { name: "Shortcuts" })).toBeInViewport();
});

test.describe("the file rail", () => {
  const rail = (page: Page) => page.getByRole("navigation", { name: "Changed files" });
  const highlighted = (page: Page) => rail(page).locator('[aria-current="true"]');
  /** The rail's scrolling list, under its header. */
  const railScroll = (page: Page) => rail(page).locator("[data-rail-scroll]");
  /** The fixture pads its numbers. */
  const name = (index: number) => `file-${String(index).padStart(2, "0")}.ts`;
  const fileAt = (index: number) => `[data-file="src/large/${name(index)}"]`;

  /** Put the page `into` pixels past the top of a file. */
  async function scrollInto(page: Page, index: number, into: number) {
    await page.locator(fileAt(index)).evaluate((element, into) => {
      const pane = element.closest("[data-diff-pane]")!;
      pane.scrollTop += element.getBoundingClientRect().top - pane.getBoundingClientRect().top + into;
    }, into);
  }

  /** How far a file's top sits from the top of the page's view. */
  const offset = (page: Page, index: number) =>
    page.locator(fileAt(index)).evaluate((element) => {
      const pane = element.closest("[data-diff-pane]")!;
      return Math.round(element.getBoundingClientRect().top - pane.getBoundingClientRect().top);
    });

  test("the highlight follows the scroll, and the rail keeps it in view", async ({ page }) => {
    await openPr(page);
    await expect(highlighted(page)).toHaveText(name(0));

    await scrollInto(page, 30, 500);
    await expect(highlighted(page)).toHaveText(name(30));
    await expect.poll(() => railScroll(page).evaluate((list) => list.scrollTop)).toBeGreaterThan(0);
    const box = (await railScroll(page).boundingBox())!;
    const row = (await highlighted(page).boundingBox())!;
    expect(row.y).toBeGreaterThanOrEqual(box.y);
    expect(row.y + row.height).toBeLessThanOrEqual(box.y + box.height);

    await scrollInto(page, 2, 500);
    await expect(highlighted(page)).toHaveText(name(2));
    await expect(highlighted(page)).toBeInViewport();
    await expect.poll(() => railScroll(page).evaluate((list) => list.scrollTop)).toBeLessThan(100);
  });

  test("v walks down the files, each staying in place as it collapses", async ({ page }) => {
    await openPr(page);
    await scrollInto(page, 3, 1000);
    await expect(highlighted(page)).toHaveText(name(3));

    await page.keyboard.press("v");
    await expect(page.getByRole("checkbox", { name: `Viewed src/large/${name(3)}` })).toBeChecked();
    // Its header comes back to the top, rather than the next files going past.
    await expect.poll(() => offset(page, 3)).toBe(0);
    await expect(highlighted(page)).toHaveText(name(4));

    await page.keyboard.press("v");
    await expect(page.getByRole("checkbox", { name: `Viewed src/large/${name(4)}` })).toBeChecked();
    await expect(highlighted(page)).toHaveText(name(5));
    await expect.poll(() => offset(page, 3)).toBe(0);
  });

  test("collapsing the files above keeps the file being read still", async ({ page }) => {
    await openPr(page);
    await scrollInto(page, 7, -300);
    await expect(highlighted(page)).toHaveText(name(6));

    // Alt-click collapses every other file.
    await page.getByRole("button", { name: `Toggle src/large/${name(7)}` }).click({ modifiers: ["Alt"] });

    await expect(highlighted(page)).toHaveText(name(7));
    await expect.poll(() => offset(page, 7)).toBe(300);
  });

  test("collapsing the file at the top moves the highlight to the next", async ({ page }) => {
    await openPr(page);
    await rail(page)
      .getByRole("treeitem", { name: name(2) })
      .click();
    await expect(highlighted(page)).toHaveText(name(2));
    await page.getByRole("button", { name: `Toggle src/large/${name(2)}` }).click();
    await expect(highlighted(page)).toHaveText(name(3));
  });

  test("short files at the end of the page still get the highlight", async ({ page }) => {
    await openPr(page, "40x3");
    const pane = page.locator("[data-diff-pane]");

    // A file that can't reach the top of the view keeps a click's highlight.
    await rail(page)
      .getByRole("treeitem", { name: name(37) })
      .click();
    await page.waitForTimeout(100);
    await expect(highlighted(page)).toHaveText(name(37));

    // Scrolling up lets go of it, and scrolling back down reaches the last file.
    await pane.evaluate((element) => (element.scrollTop -= 1000));
    await expect(highlighted(page)).not.toHaveText(name(37));
    await pane.evaluate((element) => (element.scrollTop = element.scrollHeight));
    await expect(highlighted(page)).toHaveText(name(39));

    await pane.evaluate((element) => (element.scrollTop -= 400));
    await expect(highlighted(page)).not.toHaveText(name(39));
  });

  test("a folder folds and opens again, and reading into it opens it", async ({ page }) => {
    await openPr(page);
    const folder = rail(page).getByRole("treeitem", { name: "src/large" });
    const file = rail(page).getByRole("treeitem", { name: name(1) });
    await expect(file).toBeVisible();

    await folder.locator("[data-part=branch-control]").click();
    await expect(file).toBeHidden();
    await expect(folder).toHaveAttribute("aria-expanded", "false");

    // The diff moving to another file reveals it in the tree.
    await scrollInto(page, 5, 200);
    await expect(highlighted(page)).toHaveText(name(5));
    await expect(folder).toHaveAttribute("aria-expanded", "true");
  });

  test("the rail resizes from its edge and keeps the width on the next open", async ({ page }) => {
    const { diffs } = await openPr(page);
    const handle = page.getByRole("separator", { name: "Resize files" });
    const before = (await rail(page).boundingBox())!.width;
    const diffsBefore = (await diffs.boundingBox())!.width;
    const grip = (await handle.boundingBox())!;
    await page.mouse.move(grip.x + grip.width / 2, grip.y + 100);
    await page.mouse.down();
    await page.mouse.move(grip.x + grip.width / 2 + 120, grip.y + 100, { steps: 5 });
    await page.mouse.up();
    await expect.poll(async () => (await rail(page).boundingBox())!.width).toBeGreaterThan(before + 100);
    expect((await diffs.boundingBox())!.width).toBeLessThan(diffsBefore - 100);

    await page.reload();
    await openPr(page);
    expect((await rail(page).boundingBox())!.width).toBeGreaterThan(before + 100);
  });

  test("the rail folds to a strip and opens again", async ({ page }) => {
    const { diffs } = await openPr(page);
    const wide = (await diffs.boundingBox())!.width;
    await page.getByRole("button", { name: "Collapse files" }).click();
    await expect(rail(page)).toBeHidden();
    expect((await diffs.boundingBox())!.width).toBeGreaterThan(wide + 150);
    await page.getByRole("button", { name: "Expand files" }).click();
    await expect(rail(page)).toBeVisible();
  });
});

test("? shows the shortcuts once the topbar has gone, and Escape stays where the reviewer was", async ({ page }) => {
  const { pane } = await openPr(page);
  await pane.evaluate((element) => (element.scrollTop = 3000));
  await expect(page.getByRole("button", { name: "Back to top" })).toBeVisible();

  await page.keyboard.press("?");
  const shortcuts = page.getByRole("dialog", { name: "Shortcuts" });
  await expect(shortcuts).toBeInViewport();

  await page.keyboard.press("Escape");
  await expect(shortcuts).toBeHidden();
  expect(await pane.evaluate((element) => element.scrollTop)).toBe(3000);
});

test("a long line scrolls its file sideways, and the threads stay in view", async ({ page }) => {
  await page.setViewportSize({ width: 1180, height: 760 });
  await page.goto("/");
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Retry the app-server handshake").first().click();
  const file = page.locator('[data-file="src/lib/loader.ts"]');
  const body = file.locator(":scope > .overflow-x-auto");
  const thread = page.getByRole("group", { name: "Thread on src/lib/loader.ts:4" }).first();
  await expect(thread).toBeVisible();

  // The page and the file card keep their width; the file's body scrolls.
  const page_ = await page.evaluate(() => [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
  expect(page_[0]).toBe(page_[1]);
  const { scrollWidth, clientWidth } = await body.evaluate((element) => ({
    scrollWidth: element.scrollWidth,
    clientWidth: element.clientWidth,
  }));
  expect(scrollWidth).toBeGreaterThan(clientWidth + 200);
  expect((await file.boundingBox())!.width).toBeLessThanOrEqual((await body.boundingBox())!.width + 2);

  await body.evaluate((element) => (element.scrollLeft = element.scrollWidth));
  const pane = (await body.boundingBox())!;
  const card = (await thread.boundingBox())!;
  expect(card.x).toBeGreaterThanOrEqual(pane.x);
  expect(card.x + card.width).toBeLessThanOrEqual(pane.x + pane.width);
  // Every row's tint reaches the end of the longest line.
  const added = await file.locator(".ln-add").first().boundingBox();
  expect(added!.x + added!.width).toBeGreaterThanOrEqual(pane.x + pane.width - 1);
});
