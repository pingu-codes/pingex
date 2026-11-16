import { expect, test } from "@playwright/test";
import { chooseTurnSettings } from "./turnSettings";

test.beforeEach(async ({ page }) => {
  await page.goto("/");
});

test("Enter steers the running turn and Tab queues for after it", async ({ page }) => {
  await page.getByRole("button", { name: "New thread", exact: true }).click();
  await chooseTurnSettings(page);
  const composer = page.getByRole("textbox", { name: /Message Codex/ });
  await composer.fill("Stream a preview response");
  await composer.press("Enter");
  await expect(page.getByText("Working…")).toBeVisible();
  await expect(page.getByRole("button", { name: "Steer" })).toBeVisible();

  // Steer once the turn has drawn some work, so where the steer lands shows.
  await expect(page.getByText(/Considering the request/).first()).toBeVisible();
  await composer.fill("Also check the tests");
  await composer.press("Enter");
  // The steer lands in the running turn's transcript, not in the queue.
  const steered = page.getByText("Also check the tests", { exact: true });
  await expect(steered).toBeVisible();
  await expect(page.getByText("Queued", { exact: true })).toHaveCount(0);
  // It is drawn where the turn took it, not up with the turn's prompt: the
  // work before it folds into a section above it.
  await expect(page.getByText("Steering", { exact: true })).toHaveCount(0);
  const workBefore = page.getByRole("button", { name: "Worked" }).first();
  await expect(workBefore).toBeVisible();
  expect((await steered.boundingBox())!.y).toBeGreaterThan((await workBefore.boundingBox())!.y);

  await composer.fill("Then write the changelog");
  await composer.press("Tab");
  await expect(page.getByText("Then write the changelog", { exact: true })).toBeVisible();
  await expect(composer).toBeFocused();

  // The answer that follows the steer is drawn below it.
  const answer = page.getByText(/can be developed without Tauri/);
  await expect(answer).toBeVisible({ timeout: 15_000 });
  expect((await answer.boundingBox())!.y).toBeGreaterThan((await steered.boundingBox())!.y);
});
