<!--
  A stack as one card: its name, base and PRs bottom first, numbered from the
  base and joined by a rail, so it is plain which PR builds on which. Every
  stack says where it is on disk, with Check out stack when it isn't. My stacks
  add their thread count and Restack, and a click on the header opens the Stack
  page when it is wired; another author's stack shows who wrote it, and sits in
  its section's list without a card of its own.
-->
<script lang="ts">
  import { GitBranch } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import ActionMenu from "$lib/components/ActionMenu.svelte";
  import RefreshIcon from "$lib/components/RefreshIcon.svelte";
  import type { InboxRow, People, PersonFacet, StackGroup } from "$lib/inbox/inbox";
  import { isRowControl } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";
  import { canUpdate, newCommitsLabel, updateHint } from "$lib/review/checkoutSync";
  import { CHECK_OUT_FIRST } from "$lib/review/prOnDisk";
  import WorktreeBadge from "$lib/review/WorktreeBadge.svelte";
  import { behindLabel } from "$lib/stack/stack";
  import type { PrCheckout } from "$lib/types";
  import { plural } from "$lib/utils/format";

  let {
    group,
    people = new Map(),
    mine,
    checkout = null,
    checkoutKnown = false,
    checkingOut = false,
    stale = [],
    updating = false,
    onUpdate,
    threadCount = 0,
    onOpenStack,
    onRestack,
    onCheckOut,
    behind = null,
    onCompare,
    authorChosen = false,
    onPerson,
    row,
  }: {
    group: StackGroup;
    people?: People;
    mine: boolean;
    /** Where the stack is on disk: one of its PRs, at the stack's worktree. */
    checkout?: PrCheckout | null;
    /** `checkout` has been read: `null` then means no worktree. */
    checkoutKnown?: boolean;
    /** Check out stack is running: the button locks until it finishes. */
    checkingOut?: boolean;
    /** The stack's checked-out PRs GitHub has commits for that aren't here. */
    stale?: PrCheckout[];
    /** Update is running: the button locks until it finishes. */
    updating?: boolean;
    /** Fast-forward every branch of the stack that GitHub has moved. */
    onUpdate?: () => void;
    threadCount?: number;
    onOpenStack?: () => void;
    onRestack?: () => void;
    /** A worktree for the stack, and a local git branch for each PR. */
    onCheckOut?: () => void;
    /** Commits the base has that the stack doesn't; `null` when unknown. */
    behind?: number | null;
    /** What the base gained since the stack forked. */
    onCompare?: () => void;
    /** The Author picker has this stack's author ticked. */
    authorChosen?: boolean;
    /** A click on the author: filter the inbox by them. */
    onPerson?: (facet: PersonFacet, login: string) => void;
    row: Snippet<[InboxRow, number]>;
  } = $props();

  const count = $derived(group.stack.prs.filter((entry) => entry.state === "open").length);
  const behindText = $derived(behindLabel(group.stack.baseRef, behind));
  const opens = $derived(mine && !!onOpenStack);
  const updatable = $derived(stale.some(canUpdate));
  const staleText = $derived(stale.length === 1 ? newCommitsLabel(stale[0]) : `${stale.length} PRs behind GitHub`);
  const updateTitle = $derived(
    updatable
      ? "Fast-forward each git branch GitHub has moved"
      : stale.length > 0
        ? `#${stale[0].number}: ${updateHint(stale[0])}`
        : undefined,
  );

  function onclick(event: MouseEvent) {
    if (opens && !isRowControl(event.target)) onOpenStack?.();
  }

  function onkeydown(event: KeyboardEvent) {
    if (!opens || event.target !== event.currentTarget) return;
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    onOpenStack?.();
  }
</script>

{#snippet onDisk()}
  <WorktreeBadge variant="chip" {checkout} known={checkoutKnown} noneHint="Check out stack creates one." />
  {#if stale.length > 0 && onUpdate}
    <button
      type="button"
      class="btn btn-sm preset-tonal-warning text-xs"
      title={updateTitle}
      disabled={updating || !updatable}
      aria-busy={updating}
      onclick={onUpdate}
    >
      {#if updating}
        <RefreshIcon spinning size={12} />Updating…
      {:else}
        Update · {staleText}
      {/if}
    </button>
  {/if}
  {#if checkoutKnown && !checkout && onCheckOut}
    <button
      type="button"
      class="btn btn-sm text-xs hover:preset-tonal"
      disabled={checkingOut}
      aria-busy={checkingOut}
      onclick={onCheckOut}
    >
      {#if checkingOut}
        <RefreshIcon spinning size={12} />Checking out…
      {:else}
        Check out stack
      {/if}
    </button>
  {/if}
{/snippet}

<section class={mine ? "panel-card overflow-hidden" : ""} aria-label="Stack {group.name}">
  <!-- The role is dynamic, so the a11y checks cannot see it is a button. -->
  <!-- svelte-ignore a11y_no_static_element_interactions, a11y_no_noninteractive_tabindex -->
  <div
    class={[
      "flex flex-wrap items-center gap-2 border-b border-surface-200-800 px-3 py-2.5 text-xs",
      opens &&
        "cursor-pointer outline-none hover:bg-surface-500/10 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-primary-500",
    ]}
    role={opens ? "button" : undefined}
    tabindex={opens ? 0 : undefined}
    aria-label={opens ? `Open stack ${group.name}` : undefined}
    {onclick}
    {onkeydown}
  >
    <GitBranch size={mine ? 14 : 12} class="text-surface-500" aria-hidden="true" />
    <span class="min-w-0 truncate font-semibold" title={group.name}>{group.name}</span>
    {#if mine}
      <span class="shrink-0 text-surface-500">{plural(count, "PR")} onto</span>
      <span class="status-badge preset-tonal min-w-0 max-w-48 font-mono" title={group.stack.baseRef}
        ><span class="truncate">{group.stack.baseRef}</span></span
      >
      {#if behindText}
        <ActionMenu
          entries={[
            {
              id: "restack",
              label: "Restack",
              disabled: !onRestack || (checkoutKnown && !checkout),
              title: checkoutKnown && !checkout ? CHECK_OUT_FIRST : undefined,
            },
            { id: "compare", label: "Compare", disabled: !onCompare },
          ]}
          label={behindText}
          buttonLabel={behindText}
          onSelect={(id) => (id === "restack" ? onRestack?.() : onCompare?.())}
        >
          {#snippet row({ buttonProps })}
            <button {...buttonProps} type="button" class="status-badge preset-tonal-warning">{behindText}</button>
          {/snippet}
        </ActionMenu>
      {/if}
      <span class="grow"></span>
      {@render onDisk()}
      {#if checkout}
        <span class="text-surface-500">{plural(threadCount, "thread")}</span>
      {/if}
      {#if onRestack}
        <button
          type="button"
          class="btn btn-sm text-xs hover:preset-tonal"
          disabled={checkoutKnown && !checkout}
          title={checkoutKnown && !checkout ? CHECK_OUT_FIRST : undefined}
          onclick={onRestack}
        >
          Restack
        </button>
      {/if}
    {:else}
      <LoginAvatar
        login={group.author}
        person={people.get(group.author)}
        role="Author"
        onclick={onPerson ? () => onPerson("authors", group.author) : undefined}
        pressed={authorChosen}
      />
      <span class="text-surface-500">{group.author} · {plural(count, "PR")}</span>
      <span class="grow"></span>
      {@render onDisk()}
    {/if}
  </div>
  <div role="list" class="divide-y divide-surface-200-800">
    {#each group.rows as entry, index (entry.pr.number)}
      {@render row(entry, index)}
    {/each}
  </div>
</section>
