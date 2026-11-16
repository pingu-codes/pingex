<script lang="ts">
  import { Upload } from "@lucide/svelte";
  import { projects } from "$lib/app/appData.svelte";
  import { openDialog } from "$lib/app/dialogs.svelte";
  import { newThreadInDir, type PrMove } from "$lib/app/navigation.svelte";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import { inboxes } from "$lib/inbox/inboxStore.svelte";
  import AgentReviewPage from "$lib/review/AgentReviewPage.svelte";
  import { checkOut, switchToPr } from "$lib/review/prOnDisk";
  import { commands } from "$lib/services/homeRouting";
  import { toaster, toastFailure } from "$lib/toaster";
  import type { PrDetail } from "$lib/types";
  import { once } from "$lib/utils/once";

  let {
    repoDir,
    initialPr,
    onBack,
    backLabel,
    onOpenPr,
  }: {
    repoDir: string;
    /** The PR whose review page to show. */
    initialPr: number;
    /** Leaves the view. Without it (the Stack page) the PR shows no breadcrumb. */
    onBack?: () => void;
    /** Names where `onBack` leads. */
    backLabel?: string;
    /** Go to another PR: Up next or j/k. */
    onOpenPr?: (number: number, move?: PrMove) => void;
  } = $props();

  /** Run locally / Open in editor / Work on this PR: in the PR's worktree,
   *  on its own branch (a stack's worktree switches first). The buttons wait
   *  for Check out. */
  async function inWorktree(detail: PrDetail): Promise<string | null> {
    const checkout = await switchToPr(repoDir, detail.summary.number, projects);
    return checkout?.path ?? null;
  }

  async function runLocally(detail: PrDetail, action: "runLocally" | "openInEditor") {
    const path = await inWorktree(detail);
    if (!path) return;
    if (action === "openInEditor") await commands.openInZed(path).catch(toastFailure);
    else newThreadInDir(path);
  }

  /** Work on this PR: a draft thread in its worktree. */
  async function startWork(detail: PrDetail) {
    const path = await inWorktree(detail);
    if (path) newThreadInDir(path);
  }

  /** Push to PR: the worktree's commits go to the PR's branch, without forcing.
   *  Pushing to someone else's branch is asked every time. A second click
   *  while it asks or pushes starts nothing. */
  const pushToPr = once(async (detail: PrDetail) => {
    const number = detail.summary.number;
    const mine = inboxes[repoDir]?.inbox?.triage.find((entry) => entry.number === number)?.mine ?? false;
    if (
      !mine &&
      !(await openDialog(ConfirmDialog, {
        title: `Push to ${detail.summary.headRef}?`,
        body: `${detail.summary.headRef} belongs to the author of #${number}. Pushing changes their pull request.`,
        confirmLabel: "Push to their branch",
        tone: "warning" as const,
        icon: Upload,
      }))
    )
      return;
    try {
      await commands.reviewPushToPr(repoDir, number);
      toaster.success({ title: `Pushed to #${number}` });
    } catch (cause) {
      toastFailure(cause);
    }
  });
</script>

{#key initialPr}
  <AgentReviewPage
    {repoDir}
    number={initialPr}
    {onBack}
    {backLabel}
    {onOpenPr}
    viewer={inboxes[repoDir]?.inbox?.viewer ?? null}
    inbox={inboxes[repoDir]?.inbox ?? null}
    onRunLocally={runLocally}
    onWorkOnPr={startWork}
    onCheckOut={() => void checkOut(repoDir, { pr: initialPr })}
    onPushToPr={pushToPr}
  />
{/key}
