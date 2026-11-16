<!--
  A read that failed, said in place of what it would have shown: what could
  not be read, why, and a way to try again or put the note away. Built on
  the `error-note` recipe; Skeleton has no inline alert. A retry that returns
  a promise disables the button until it settles, so it can't fire twice.
-->
<script lang="ts">
  import { X } from "@lucide/svelte";
  import { once } from "$lib/utils/once";

  let {
    title,
    message,
    onRetry,
    onDismiss,
    class: className = "",
  }: {
    /** What could not be read, e.g. "Couldn't load this pull request". */
    title: string;
    /** Why, as the backend said it. */
    message: string;
    onRetry?: () => unknown;
    onDismiss?: () => void;
    class?: string;
  } = $props();

  let retrying = $state(false);
  const retry = once(async () => {
    retrying = true;
    try {
      await onRetry?.();
    } finally {
      retrying = false;
    }
  });
</script>

<div role="alert" class="error-note flex items-start gap-2 {className}">
  <div class="flex min-w-0 grow flex-col items-start gap-1">
    <span class="font-medium">{title}</span>
    <span class="break-words">{message}</span>
    {#if onRetry}
      <button
        type="button"
        class="btn btn-sm hover:preset-tonal text-[11px]"
        disabled={retrying}
        onclick={() => void retry().catch(() => {})}
      >
        {retrying ? "Trying again…" : "Try again"}
      </button>
    {/if}
  </div>
  {#if onDismiss}
    <button
      type="button"
      class="btn-icon btn-icon-sm hover:preset-tonal -m-1 shrink-0"
      aria-label="Dismiss"
      onclick={onDismiss}
    >
      <X size={12} aria-hidden="true" />
    </button>
  {/if}
</div>
