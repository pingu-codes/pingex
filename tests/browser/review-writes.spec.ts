// Writes on the review page in a real browser, where keys reach the window's
// handler as well as the field they are typed into.

import { expect, test } from "@playwright/test";

test("⌘↵ in a reply posts the reply and leaves the pending review alone", async ({ page }) => {
  await page.setViewportSize({ width: 1500, height: 900 });
  await page.goto("/");
  await page.getByRole("button", { name: "Pull requests" }).first().click();
  await page.getByText("Retry the app-server handshake").first().click();
  await expect(page.getByRole("heading", { name: "Retry the app-server handshake" })).toBeVisible();

  // Something to post, so a stray ⌘↵ would submit it and clear the summary.
  const summary = page.getByRole("complementary", { name: "Your review" }).getByRole("textbox", { name: "Summary" });
  await summary.fill("Nearly there");

  const thread = page.getByRole("group", { name: "Thread on src/lib/loader.ts:4" }).first();
  const reply = thread.getByRole("textbox", { name: "Reply" });
  await reply.fill("Fine as is");
  await reply.press("ControlOrMeta+Enter");

  await expect(thread.getByText("Fine as is")).toBeVisible();
  await expect(reply).toHaveValue("");
  await expect(summary).toHaveValue("Nearly there");
});
