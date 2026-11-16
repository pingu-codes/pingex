<script lang="ts">
  import RefreshIcon from "$lib/components/RefreshIcon.svelte";
  import { ACTION_LABELS } from "$lib/review/actions";
  import { behindLabel, canUpdate, hasNewCommits, newCommitsLabel, updateHint } from "$lib/review/checkoutSync";
  import { CHECK_OUT_FIRST } from "$lib/review/prOnDisk";
  import type { PrCheckout } from "$lib/types";
  /**
   * A PR page's worktree state and what to do with it: Check out until the PR
   * is checked out, then Work on this PR, whether it is up to date with the
   * PR and Update when it isn't, what the worktree holds that the PR
   * doesn't, and pushing it back. Agents can change things in the worktree;
   * nothing reaches the PR until someone pushes.
   */
  import { plural } from "$lib/utils/format";
  import { once } from "$lib/utils/once";

  let {
    checkout = null,
    known = true,
    mine,
    checkingOut = false,
    updating = false,
    onCheckOut,
    onUpdate,
    onWork,
    onPush,
  }: {
    checkout?: PrCheckout | null;
    /** `checkout` has been read: `null` then means it isn't checked out. */
    known?: boolean;
    mine: boolean;
    /** Check out is running: the button locks until it finishes. */
    checkingOut?: boolean;
    /** Update is running: the button locks until it finishes. */
    updating?: boolean;
    onCheckOut?: () => void;
    onUpdate?: () => void;
    onWork?: () => void;
    /** Push to PR. While a promise it returns is pending, the button shows
     *  the push running and takes no second click. */
    onPush?: () => unknown;
  } = $props();

  let pushing = $state(false);
  const push = once(async () => {
    pushing = true;
    try {
      await onPush?.();
    } finally {
      pushing = false;
    }
  });

  const ahead = $derived(checkout?.ahead ?? 0);
  const stale = $derived(checkout !== null && hasNewCommits(checkout));
</script>

{#if ahead > 0}
  <span class="status-badge preset-tonal">{plural(ahead, "local commit")}</span>
{/if}
{#if checkout?.dirty}
  <span class="status-badge preset-tonal">Uncommitted changes</span>
{/if}
{#if checkout && stale && onUpdate}
  <button
    type="button"
    class="btn btn-sm preset-tonal-warning text-xs"
    title={updateHint(checkout)}
    disabled={updating || !canUpdate(checkout)}
    aria-busy={updating}
    onclick={onUpdate}
  >
    {#if updating}
      <RefreshIcon spinning size={12} />Updating…
    {:else}
      Update · {newCommitsLabel(checkout)}
    {/if}
  </button>
{:else if checkout && stale}
  <span class="status-badge preset-tonal-warning">{behindLabel(checkout)}</span>
{:else if checkout?.sync === "upToDate"}
  <span class="status-badge preset-tonal text-surface-600-400" title={updateHint(checkout)}>Up to date</span>
{/if}
{#if ahead > 0 && onPush}
  <button
    type="button"
    class="btn btn-sm preset-tonal text-xs"
    disabled={pushing}
    aria-busy={pushing}
    onclick={() => void push().catch(() => {})}
  >
    {#if pushing}
      <RefreshIcon spinning size={12} />Pushing…
    {:else}
      {ACTION_LABELS.pushToPr}
    {/if}
  </button>
{/if}
{#if known && !checkout && onCheckOut}
  <button
    type="button"
    class="btn btn-sm preset-filled-primary-500 text-xs"
    disabled={checkingOut}
    aria-busy={checkingOut}
    onclick={onCheckOut}
  >
    {#if checkingOut}
      <RefreshIcon spinning size={12} />Checking out…
    {:else}
      Check out
    {/if}
  </button>
{/if}
{#if onWork}
  <button
    type="button"
    class="btn btn-sm text-xs {mine && checkout ? "preset-filled-primary-500" : "hover:preset-tonal"}"
    title={checkout?.path ?? CHECK_OUT_FIRST}
    disabled={!checkout}
    onclick={onWork}
  >
    {ACTION_LABELS.workOnPr}
  </button>
{/if}
