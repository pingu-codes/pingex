<!--
  The review page's file rail: the changed files as a directory tree, each file
  with its counts and viewed mark, the current one highlighted and kept in
  view. Directories fold; the rail resizes from its right edge and folds to a
  strip, both remembered across PRs. Below the page's `@5xl/review` width it
  is hidden, and `overlay` shows it over the diffs until a file is picked.
-->
<script lang="ts">
  import { Check, ChevronRight, ChevronsDownUp, ChevronsUpDown, PanelLeftClose, PanelLeftOpen } from "@lucide/svelte";
  import { createTreeViewCollection, TreeView } from "@skeletonlabs/skeleton-svelte";
  import { type Snippet, untrack } from "svelte";
  import Segmented from "$lib/components/Segmented.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import { ancestorsOf, buildFileTree, directoryIds, type FileTreeNode } from "$lib/review/fileTree";
  import type { FileCounts } from "$lib/review/reviewPage";
  import { loadFileRailCollapsed, saveFileRailCollapsed } from "$lib/review/reviewPrefs";
  import type { PrFile } from "$lib/types";
  import { fileIconFor } from "$lib/utils/fileIcons";
  import { loadSize, resizeHandle } from "$lib/utils/resize";

  /** Room kept around the highlighted row: the row above it shows. */
  const RAIL_MARGIN = 32;
  const WIDTH_KEY = "layout.reviewRailWidth";
  const MIN_WIDTH = 160;
  const MAX_WIDTH = 520;

  let {
    files,
    currentPath,
    countsByPath,
    viewed,
    onJump,
    collapsedDirs = $bindable([]),
    overlay = $bindable(false),
    comments,
    commentCount = 0,
    unresolvedCount = 0,
    pendingCounts,
  }: {
    files: PrFile[];
    currentPath: string | null;
    countsByPath: ReadonlyMap<string, FileCounts>;
    viewed: ReadonlySet<string>;
    onJump: (path: string) => void;
    /** The folded directories' ids. Everything else is open. */
    collapsedDirs?: string[];
    /** Shown over the diffs below the rail's width; picking a file closes it. */
    overlay?: boolean;
    /** The Comments view (`CommentNavigator`); with it the rail switches
     *  between Files and Comments. */
    comments?: Snippet;
    /** Threads and pending entries, for the switch's label. */
    commentCount?: number;
    unresolvedCount?: number;
    /** Pending entries per path, marked on the file's row. */
    pendingCounts?: ReadonlyMap<string, number>;
  } = $props();

  let railView = $state<"files" | "comments">("files");
  const railViews = $derived([
    // Not "Files": the page's own tab is named that.
    { value: "files" as const, label: "File tree" },
    {
      value: "comments" as const,
      label: `Comments ${commentCount}`,
      badge:
        unresolvedCount > 0 ? { text: String(unresolvedCount), label: `${unresolvedCount} unresolved` } : undefined,
    },
  ]);

  let width = $state(loadSize(WIDTH_KEY, 240, MIN_WIDTH, MAX_WIDTH));
  let folded = $state(loadFileRailCollapsed());
  let list = $state<HTMLElement>();

  const tree = $derived(buildFileTree(files));
  const collection = $derived(
    createTreeViewCollection<FileTreeNode>({
      nodeToValue: (node) => node.id,
      nodeToString: (node) => node.name,
      rootNode: tree,
    }),
  );
  const dirs = $derived(directoryIds(tree));
  const expanded = $derived.by(() => {
    const shut = new Set(collapsedDirs);
    return dirs.filter((id) => !shut.has(id));
  });
  const anyFolded = $derived(expanded.length < dirs.length);

  function setFolded(value: boolean) {
    folded = value;
    overlay = false;
    saveFileRailCollapsed(value);
  }

  function jump(path: string) {
    overlay = false;
    onJump(path);
  }

  function onExpandedChange({ expandedValue }: { expandedValue: string[] }) {
    const open = new Set(expandedValue);
    collapsedDirs = dirs.filter((id) => !open.has(id));
  }

  function jumpFrom(event: KeyboardEvent, path: string) {
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    jump(path);
  }

  // The current file is never hidden: reading into a folded directory, or
  // jumping there with `]`, opens it.
  $effect(() => {
    const path = currentPath;
    if (!path) return;
    untrack(() => {
      const above = new Set(ancestorsOf(path));
      if (collapsedDirs.some((id) => above.has(id))) collapsedDirs = collapsedDirs.filter((id) => !above.has(id));
    });
  });

  // Keep the highlighted row in the rail's view as the current file changes.
  // Not on folding: the reader folding a directory elsewhere in the rail keeps
  // their place. By hand: `scrollIntoView` would also move the page.
  $effect(() => {
    void currentPath;
    const rail = list;
    if (!rail) return;
    const frame = requestAnimationFrame(() => {
      const row = rail.querySelector('[aria-current="true"]')?.getBoundingClientRect();
      if (!row) return;
      const box = rail.getBoundingClientRect();
      if (row.top - RAIL_MARGIN < box.top) rail.scrollTop -= box.top - row.top + RAIL_MARGIN;
      else if (row.bottom + RAIL_MARGIN > box.bottom) rail.scrollTop += row.bottom - box.bottom + RAIL_MARGIN;
    });
    return () => cancelAnimationFrame(frame);
  });

  /** A file's name tinted by what the PR does to it. */
  function statusClass(status: string) {
    if (status === "added") return "text-success-700-300";
    if (status === "removed") return "text-error-700-300 line-through";
    return "";
  }
</script>

{#snippet treeNode(node: FileTreeNode, indexPath: number[])}
  <TreeView.NodeProvider value={{ node, indexPath }}>
    {#if node.children}
      <TreeView.Branch class="gap-px">
        <TreeView.BranchControl
          class="menu-row gap-1 py-1 pr-2 pl-[calc(var(--depth)*12px-4px)] outline-none focus-visible:ring-1 focus-visible:ring-primary-500 focus-visible:ring-inset"
          title={node.id}
        >
          <TreeView.BranchIndicator class="shrink-0 text-surface-500 transition-transform">
            <ChevronRight size={12} />
          </TreeView.BranchIndicator>
          <TreeView.BranchText class="min-w-0 grow truncate font-mono text-[11px] text-surface-600-400">
            {node.name}
          </TreeView.BranchText>
        </TreeView.BranchControl>
        <TreeView.BranchContent class="gap-px">
          <TreeView.BranchIndentGuide
            class="absolute inset-y-0 left-[calc(var(--depth)*12px+2px)] w-px bg-surface-200-800"
          />
          {#each node.children as child, index (child.id)}
            {@render treeNode(child, [...indexPath, index])}
          {/each}
        </TreeView.BranchContent>
      </TreeView.Branch>
    {:else if node.file}
      {@const file = node.file}
      {@const counts = countsByPath.get(file.path)}
      {@const icon = fileIconFor(node.name)}
      {@const pendingHere = pendingCounts?.get(file.path) ?? 0}
      <TreeView.Item
        class="menu-row gap-1.5 py-1 pr-2 pl-[calc(var(--depth)*12px+4px)] outline-none focus-visible:ring-1 focus-visible:ring-primary-500 focus-visible:ring-inset data-selected:bg-surface-200-800 data-selected:text-inherit"
        title={file.oldPath ? `${file.oldPath} → ${file.path}` : file.path}
        onclick={() => jump(file.path)}
        onkeydown={(event: KeyboardEvent) => jumpFrom(event, file.path)}
      >
        <icon.icon size={12} class="shrink-0 {icon.class}" />
        <span class="min-w-0 grow truncate font-mono text-[11px] {statusClass(file.status)}">{node.name}</span>
        {#if counts?.findings}
          <span class="status-badge preset-tonal-primary" title="Agent findings">{counts.findings}</span>
        {/if}
        {#if counts?.comments}
          <span class="status-badge preset-tonal" title="Comments">{counts.comments}</span>
        {/if}
        {#if counts?.unresolved}
          <span
            class="status-badge preset-filled-warning-500"
            aria-label="{counts.unresolved} unresolved"
            title="{counts.unresolved} unresolved"
            >{counts.unresolved}</span
          >
        {/if}
        {#if pendingHere > 0}
          <span
            class="status-badge border border-dashed border-surface-400-600 text-surface-600-400"
            aria-label="{pendingHere} pending"
            title="{pendingHere} pending in your review"
            >{pendingHere}</span
          >
        {/if}
        {#if viewed.has(file.path)}
          <Check size={12} class="shrink-0 text-success-500" aria-label="Viewed" />
        {/if}
      </TreeView.Item>
    {/if}
  </TreeView.NodeProvider>
{/snippet}

{#if folded && !overlay}
  <div class="hidden w-10 shrink-0 border-r border-surface-200-800 bg-surface-100-900 @5xl/review:block">
    <div class="sticky top-0 flex flex-col items-center gap-2 py-3">
      <TooltipButton
        type="button"
        label="Expand files"
        class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
        aria-expanded={false}
        onclick={() => setFolded(false)}
      >
        <PanelLeftOpen size={14} aria-hidden="true" />
      </TooltipButton>
      <span class="status-badge preset-tonal" title="Changed files">{files.length}</span>
    </div>
  </div>
{:else}
  <div
    class="shrink-0 border-r border-surface-200-800 bg-surface-100-900 {overlay
      ? "absolute inset-y-0 left-0 z-10 block shadow-xl @5xl/review:relative @5xl/review:shadow-none"
      : "relative hidden @5xl/review:block"}"
    style="width: {width}px"
  >
    <nav aria-label="Changed files" class="sticky top-0 flex max-h-[100cqh] flex-col py-2">
      <div class="flex shrink-0 items-center gap-1 px-3 pb-1">
        {#if comments}
          <Segmented
            label="File tree or comments"
            value={railView}
            options={railViews}
            onChange={(value) => (railView = value)}
            fill
            class="min-w-0 grow"
          />
        {:else}
          <span class="eyebrow grow">Files <span class="text-surface-500">{files.length}</span></span>
        {/if}
        {#if railView === "files" && dirs.length > 0}
          <TooltipButton
            type="button"
            label={anyFolded ? "Expand all folders" : "Collapse all folders"}
            class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
            onclick={() => (collapsedDirs = anyFolded ? [] : [...dirs])}
          >
            {#if anyFolded}
              <ChevronsUpDown size={14} aria-hidden="true" />
            {:else}
              <ChevronsDownUp size={14} aria-hidden="true" />
            {/if}
          </TooltipButton>
        {/if}
        <TooltipButton
          type="button"
          label="Collapse files"
          class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
          aria-expanded={true}
          onclick={() => setFolded(true)}
        >
          <PanelLeftClose size={14} aria-hidden="true" />
        </TooltipButton>
      </div>
      {#if comments && railView === "comments"}
        <div data-comments-scroll class="min-h-0 flex-1 overflow-y-auto px-2">{@render comments()}</div>
      {/if}
      <div bind:this={list} data-rail-scroll hidden={railView !== "files"} class="min-h-0 flex-1 overflow-y-auto px-2">
        <TreeView
          {collection}
          expandedValue={expanded}
          {onExpandedChange}
          selectedValue={currentPath ? [currentPath] : []}
        >
          <TreeView.Tree aria-label="Changed files tree" class="w-full gap-px">
            {#each tree.children ?? [] as node, index (node.id)}
              {@render treeNode(node, [index])}
            {/each}
          </TreeView.Tree>
        </TreeView>
      </div>
      <div class="mx-2 mt-2 flex shrink-0 flex-col gap-1.5 border-t border-surface-200-800 p-2 text-surface-500">
        <div class="flex items-center gap-1.5">
          <kbd class="kbd">]</kbd><kbd class="kbd">[</kbd>Next / previous file
        </div>
        <div class="flex items-center gap-1.5"><kbd class="kbd">v</kbd>Mark viewed and collapse</div>
        {#if comments}
          <div class="flex items-center gap-1.5">
            <kbd class="kbd">n</kbd><kbd class="kbd">m</kbd>Next unresolved / comment
          </div>
        {/if}
      </div>
    </nav>
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize files"
      class="absolute inset-y-0 -right-1 z-20 w-2 cursor-col-resize transition-colors hover:bg-primary-500/30 active:bg-primary-500/40"
      use:resizeHandle={{
        axis: "x",
        direction: 1,
        min: MIN_WIDTH,
        max: MAX_WIDTH,
        storageKey: WIDTH_KEY,
        getSize: () => width,
        onResize: (size) => (width = size),
      }}
    ></div>
  </div>
{/if}
