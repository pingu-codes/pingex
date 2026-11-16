<!--
  The file rail's Comments view: every review thread and pending entry on the
  PR, unresolved first, then pending, then resolved (folded under a count).
  Each row names where it is, who wrote it and how it starts; a click jumps
  to it in the diff.
-->
<script lang="ts">
  import { ChevronRight } from "@lucide/svelte";
  import type { People } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";
  import { type CommentStop, splitPath, stopGroups } from "$lib/review/commentNavigator";

  let {
    stops,
    people,
    currentKey = null,
    onJump,
  }: {
    /** Every stop, in page order (`commentStops`). */
    stops: readonly CommentStop[];
    people: People;
    /** The stop last jumped to. */
    currentKey?: string | null;
    onJump: (stop: CommentStop) => void;
  } = $props();

  const groups = $derived(stopGroups(stops));
  let resolvedOpen = $state(false);
</script>

{#snippet row(stop: CommentStop)}
  {@const at = splitPath(stop.path)}
  <li>
    <button
      type="button"
      class="menu-row flex-col items-stretch gap-0.5 outline-none focus-visible:ring-1 focus-visible:ring-primary-500 focus-visible:ring-inset {currentKey ===
      stop.key
        ? "bg-surface-200-800"
        : ""}"
      aria-current={currentKey === stop.key ? "true" : undefined}
      title="{stop.path}{stop.line === null ? "" : `:${stop.line}`}"
      onclick={() => onJump(stop)}
    >
      <span class="flex min-w-0 items-center gap-1 font-mono text-[11px] text-surface-500">
        <span class="min-w-0 truncate">{at.dir}</span
        ><span class="shrink-0 text-surface-700-300">{at.name}{stop.line === null ? "" : `:${stop.line}`}</span>
        <span class="grow"></span>
        {#if stop.outdated}
          <span class="status-badge preset-tonal-warning">Outdated</span>
        {/if}
        {#if stop.state === "unresolved"}
          <span class="status-badge preset-filled-warning-500">Unresolved</span>
        {:else if stop.state === "pending"}
          <span class="status-badge border border-dashed border-surface-400-600">Pending</span>
        {:else}
          <span class="status-badge preset-tonal-success">Resolved</span>
        {/if}
      </span>
      <span class="flex min-w-0 items-center gap-1.5">
        {#if stop.author}
          <LoginAvatar login={stop.author} person={people.get(stop.author)} plain />
          <b class="shrink-0 font-medium">{stop.author}</b>
        {/if}
        <span class="min-w-0 truncate text-surface-600-400">{stop.excerpt}</span>
      </span>
      {#if stop.replies > 0}
        <span class="text-[11px] text-surface-500">{stop.replies === 1 ? "1 reply" : `${stop.replies} replies`}</span>
      {/if}
    </button>
  </li>
{/snippet}

{#if stops.length === 0}
  <p class="empty-state mx-1 mt-1">No comments yet</p>
{:else}
  <div class="flex flex-col gap-2 pb-2">
    {#if groups.unresolved.length > 0}
      <section aria-label="Unresolved threads">
        <div class="eyebrow px-2 py-1">Unresolved <span class="text-surface-500">{groups.unresolved.length}</span></div>
        <ul class="flex flex-col gap-px">
          {#each groups.unresolved as stop (stop.key)}
            {@render row(stop)}
          {/each}
        </ul>
      </section>
    {/if}
    {#if groups.pending.length > 0}
      <section aria-label="Pending in your review">
        <div class="eyebrow px-2 py-1">Pending <span class="text-surface-500">{groups.pending.length}</span></div>
        <ul class="flex flex-col gap-px">
          {#each groups.pending as stop (stop.key)}
            {@render row(stop)}
          {/each}
        </ul>
      </section>
    {/if}
    {#if groups.resolved.length > 0}
      <section aria-label="Resolved threads">
        <button
          type="button"
          class="menu-row eyebrow outline-none focus-visible:ring-1 focus-visible:ring-primary-500 focus-visible:ring-inset"
          aria-expanded={resolvedOpen}
          onclick={() => (resolvedOpen = !resolvedOpen)}
        >
          <ChevronRight
            size={12}
            class="shrink-0 transition-transform motion-reduce:transition-none {resolvedOpen ? "rotate-90" : ""}"
            aria-hidden="true"
          />
          Resolved <span class="text-surface-500">{groups.resolved.length}</span>
        </button>
        {#if resolvedOpen}
          <ul class="flex flex-col gap-px">
            {#each groups.resolved as stop (stop.key)}
              {@render row(stop)}
            {/each}
          </ul>
        {/if}
      </section>
    {/if}
  </div>
{/if}
