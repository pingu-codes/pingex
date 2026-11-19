<!--
  One changed file on the review page: a header that toggles it, marks it
  viewed and opens the file menu, then its diff lines. Hover a line for +;
  click or drag down the line numbers (⇧-click extends) to select a range,
  which floats Comment / Suggest change / Ask agent. Review threads, pending
  entries and the composer sit under the line they anchor to, and
  `afterLine` lets a caller add its own cards there (agent Findings).
-->
<script lang="ts" module>
  /** Where a caller's per-line content goes. */
  export type LineSlot = { path: string; side: DiffSide; line: number };
</script>

<script lang="ts">
  import { ChevronDown, ChevronRight, ChevronsUpDown, ChevronUp, Ellipsis, Pencil, Plus, Sparkles, X } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import ActionMenu from "$lib/components/ActionMenu.svelte";
  import type { MenuEntry, RowArgs } from "$lib/components/actionMenu";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import CommentBody from "$lib/review/CommentBody.svelte";
  import DiffChunk from "$lib/review/DiffChunk.svelte";
  import { highlightFor } from "$lib/review/diffHighlighter.svelte";
  import type { Composer } from "$lib/review/diffReading.svelte";
  import LineComposer from "$lib/review/LineComposer.svelte";
  import { nearViewport, scrolling } from "$lib/review/nearViewport";
  import type { EntryEdit } from "$lib/review/pendingReview.svelte";
  import type { CommentThread } from "$lib/review/review";
  import { PATH_UNIT } from "$lib/review/reviewFind";
  import {
    chunkRows,
    type DiffRow,
    type DiffSide,
    diffRows,
    EXPAND_STEP,
    type Expansion,
    expandAll,
    expandedRows,
    entryLabel,
    entryLocation,
    type FileCounts,
    groupBy,
    inRange,
    type LineRange,
    rangeLabel,
    rangeText,
    threadLineKey,
  } from "$lib/review/reviewPage";
  import type { PendingEntry, PrFile } from "$lib/types";
  import { plural } from "$lib/utils/format";

  let {
    file,
    open,
    viewed,
    counts,
    threads,
    pending,
    selection,
    composer,
    canComment = true,
    addLabel,
    menuEntries,
    onMenu,
    onToggle,
    onViewed,
    onSelectLine,
    onCompose,
    onAskAgent,
    askHint = null,
    onAddEntry,
    onCancelComposer,
    onRemoveEntry,
    onUpdateEntry,
    thread,
    afterLine,
    annotated,
    revealRow = null,
    loadText,
  }: {
    file: PrFile;
    open: boolean;
    viewed: boolean;
    counts: FileCounts;
    /** This file's threads the current filter shows. */
    threads: CommentThread[];
    /** Pending entries in this file. */
    pending: PendingEntry[];
    selection: LineRange | null;
    composer: Composer | null;
    canComment?: boolean;
    /** The line composer's add button, when it is not "Add to review". */
    addLabel?: string;
    menuEntries: MenuEntry[];
    onMenu: (id: string) => void;
    /** The header toggle; ⌥-click collapses every other file. */
    onToggle: (event: MouseEvent) => void;
    onViewed: (viewed: boolean) => void;
    onSelectLine: (side: DiffSide, line: number, extend: boolean) => void;
    onCompose: (mode: Composer["mode"]) => void;
    /** Absent: no Ask agent beside a selection. */
    onAskAgent?: () => void;
    /** Why Ask agent can't run yet (the PR isn't checked out). */
    askHint?: string | null;
    onAddEntry: (body: string, replacement: string | null) => void;
    onCancelComposer: () => void;
    onRemoveEntry: (id: string) => void;
    /** Change a pending entry's text; without it the cards have no Edit. */
    onUpdateEntry?: (id: string, edit: EntryEdit) => void;
    /** How a review thread draws; only needed when `threads` has any. */
    thread?: Snippet<[CommentThread]>;
    afterLine?: Snippet<[LineSlot]>;
    /** The lines (`side:line`) `afterLine` renders something under. */
    annotated?: ReadonlySet<string>;
    /** A row (`DiffRow.key`) to keep mounted: Cmd+F's current match is in it. */
    revealRow?: string | null;
    /** Reads the file's new-side text, so unchanged lines can be expanded.
     *  Absent: the diff shows only its hunks. */
    loadText?: () => Promise<string | null>;
  } = $props();

  /** The new side's lines, once an expand first reads them. */
  let fileLines = $state<string[] | null>(null);
  let shown = $state<Expansion>(new Map());
  let expandError = $state<string | null>(null);
  $effect(() => {
    void file;
    fileLines = null;
    shown = new Map();
    expandError = null;
  });
  async function readLines(): Promise<string[] | null> {
    if (fileLines) return fileLines;
    try {
      const text = await loadText?.();
      if (text == null) {
        expandError = "This file's text can't be read.";
        return null;
      }
      const lines = text.split("\n");
      if (lines.at(-1) === "") lines.pop();
      fileLines = lines;
      return lines;
    } catch (error) {
      expandError = String(error);
      return null;
    }
  }
  /** Reveal more of gap `gap`: a step down, a step up, or all of it; ⇧ expands the whole file. */
  async function expand(event: MouseEvent, gap: number, direction: "down" | "up" | "all") {
    const whole = event.shiftKey;
    const lines = await readLines();
    if (!lines) return;
    if (whole) {
      shown = expandAll(file, lines.length);
      return;
    }
    const next = new Map(shown);
    const current = next.get(gap) ?? { down: 0, up: 0 };
    next.set(
      gap,
      direction === "all"
        ? { down: lines.length, up: 0 }
        : direction === "down"
          ? { ...current, down: current.down + EXPAND_STEP }
          : { ...current, up: current.up + EXPAND_STEP },
    );
    shown = next;
  }

  const rows = $derived(loadText ? expandedRows(file, diffRows(file), fileLines, shown) : diffRows(file));
  const chunks = $derived(chunkRows(rows));
  // Only mounted rows read it, so a file is highlighted as it nears the viewport.
  const highlighted = $derived(highlightFor(file));
  /** The chunk each line is in, by `side:line`. */
  const chunkOf = $derived.by(() => {
    const at = new Map<string, string>();
    for (const chunk of chunks) {
      for (const row of chunk.rows) if (row.kind === "line") at.set(`${row.side}:${row.number}`, chunk.key);
    }
    return at;
  });
  const threadsByLine = $derived(groupBy(threads, threadLineKey));
  const pendingByLine = $derived(
    groupBy(pending, (entry) => {
      const at = entryLocation(entry);
      return `${at.side}:${at.line}`;
    }),
  );
  // Most files have no threads: skip building their rows just to check.
  const outside = $derived(
    threads.length === 0 ? threads : threads.filter((candidate) => !chunkOf.has(threadLineKey(candidate))),
  );
  const mine = $derived(selection?.path === file.path ? selection : null);
  const composing = $derived(composer?.range.path === file.path ? composer : null);
  /** Chunks that stay mounted off screen: they hold something whose height a
   *  placeholder can't know, or a draft that must survive scrolling away. */
  const eagerChunks = $derived.by(() => {
    const keys = new Set<string>();
    const hold = (line: string) => {
      const chunk = chunkOf.get(line);
      if (chunk) keys.add(chunk);
    };
    for (const line of threadsByLine.keys()) hold(line);
    for (const line of pendingByLine.keys()) hold(line);
    for (const line of annotated ?? []) hold(line);
    if (mine) hold(`${mine.side}:${mine.end}`);
    if (composing) hold(`${composing.range.side}:${composing.range.end}`);
    // By row key, not line: the row may be a hunk header.
    const revealed = revealRow && chunks.find((chunk) => chunk.rows.some((row) => row.key === revealRow));
    if (revealed) keys.add(revealed.key);
    return keys;
  });
  const toggleLabel = $derived(`Toggle ${file.path}`);
  /** The pending entry whose card is open to edit. */
  let editingEntry = $state<string | null>(null);

  // A drag down the line numbers extends the selection row by row.
  let dragging = false;
  function startDrag(event: PointerEvent, side: DiffSide, line: number) {
    if (event.button !== 0 || !canComment) return;
    event.preventDefault();
    dragging = true;
    onSelectLine(side, line, event.shiftKey);
    window.addEventListener("pointerup", () => (dragging = false), { once: true });
  }

  // One listener for the whole diff, not one per line: it tracks the row
  // under the pointer for the hover + and extends a drag.
  type Hovered = { side: DiffSide; line: number; top: number };
  let hovered = $state<Hovered | null>(null);
  function pointerOver(event: PointerEvent) {
    // Rows slide under a still pointer as the pane scrolls: wait until it stops.
    if (!dragging && scrolling()) return;
    const row = (event.target as Element).closest<HTMLElement>(".ln[data-line]");
    if (!row) return;
    const side = row.dataset.side as DiffSide;
    const line = Number(row.dataset.line);
    if (hovered?.side === side && hovered.line === line) return;
    const body = event.currentTarget as HTMLElement;
    hovered = { side, line, top: row.getBoundingClientRect().top - body.getBoundingClientRect().top - body.clientTop };
    if (dragging) onSelectLine(side, line, true);
  }
  const lineLabel = (side: DiffSide, line: number) => (side === "LEFT" ? `removed line ${line}` : `line ${line}`);
  function keySelect(event: MouseEvent, side: DiffSide, line: number) {
    // Pointer clicks already selected on pointerdown; this is Enter or Space.
    if (event.detail === 0) onSelectLine(side, line, event.shiftKey);
  }

  // A long PR's far-off files go without their row chunks until they first
  // near the viewport, then keep them. A file with threads or cards builds
  // its rows at once, so jumping to one works.
  let seen = $state(false);
  const rowsReady = $derived(
    seen ||
      threads.length > 0 ||
      pending.length > 0 ||
      (annotated?.size ?? 0) > 0 ||
      !!mine ||
      !!composing ||
      !!revealRow,
  );
  /** `rows.length` without building them: a hunk header and its lines. */
  const rowCount = $derived(file.hunks.reduce((sum, hunk) => sum + 1 + hunk.lines.length, 0));
  // The menu mounts when the header is first pointed at or focused, never on
  // scroll: mounting it while rows swap in near the end of the pane forces a
  // layout mid-update that clamps the scroll (a WebKit jump). The header
  // keeps its node throughout; the menu's props spread onto it.
  let menuReady = $state(false);
  let menuProps = $state.raw<RowArgs>({ rowProps: {}, buttonProps: {} });
  function wakeMenu(event: Event) {
    // Rows sliding under a still pointer move it too: not while scrolling.
    if (event.type === "pointermove" && scrolling()) return;
    menuReady = true;
  }
</script>

<section
  class="panel-card shrink-0 overflow-hidden bg-surface-50-950"
  aria-label={file.path}
  data-file={file.path}
  {@attach nearViewport((near) => {
    if (near) seen = true;
  })}
>
  {#if menuReady}
    <ActionMenu
      entries={menuEntries}
      label="File {file.path}"
      onSelect={onMenu}
      buttonLabel="File actions"
      onProps={(props) => (menuProps = props)}
    />
  {/if}
  {@render head(menuProps)}

  {#snippet head({ rowProps, buttonProps }: RowArgs)}
    <div
      onpointermove={menuReady ? undefined : wakeMenu}
      onpointerdown={menuReady ? undefined : wakeMenu}
      onfocusin={menuReady ? undefined : wakeMenu}
      {...rowProps}
      class="file-head outline-none focus-visible:ring-1 focus-visible:ring-primary-500"
    >
      <button
        type="button"
        class="flex h-5 w-6 items-center justify-center rounded-base hover:preset-tonal"
        aria-label={toggleLabel}
        aria-expanded={open}
        onclick={onToggle}
      >
        {#if open}
          <ChevronDown size={14} aria-hidden="true" />
        {:else}
          <ChevronRight size={14} aria-hidden="true" />
        {/if}
      </button>
      <span class="min-w-0 truncate font-mono text-[11px] font-semibold" title={file.path} data-find={PATH_UNIT}
        >{file.path}</span
      >
      <span class="text-success-600-400">+{file.additions}</span
      ><span class="text-error-600-400">−{file.deletions}</span>
      {#if counts.findings > 0}
        <span class="status-badge preset-tonal-primary">{plural(counts.findings, "finding")}</span>
      {/if}
      {#if counts.comments > 0}
        <span class="status-badge preset-tonal">{plural(counts.comments, "comment")}</span>
      {/if}
      <!-- Viewed and the menu wrap together, never apart. -->
      <span class="ml-auto flex items-center gap-2">
        <label class="inline-flex items-center gap-1.5 text-surface-500">
          <input
            type="checkbox"
            class="checkbox checkbox-sm"
            checked={viewed}
            aria-label="Viewed {file.path}"
            onchange={(event) => onViewed(event.currentTarget.checked)}
          >
          Viewed
        </label>
        <button {...buttonProps} type="button" class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500">
          <Ellipsis size={14} aria-hidden="true" />
        </button>
      </span>
    </div>
  {/snippet}

  {#if open}
    <!-- Rows mount in chunks near the viewport (`DiffChunk`), so long PRs
         scroll smoothly and keep a few screens of rows in the DOM. A long
         line scrolls this body sideways, never the card or the page: rows
         widen to the longest line (`w-max`) so their tints span it, and
         cards under a line (`diff-inset`) and the + stay in view. -->
    <div
      class="diff-scroll relative overflow-x-auto border-t border-surface-200-800"
      role="presentation"
      onpointerover={pointerOver}
      onpointerleave={() => (hovered = null)}
    >
      <!-- Holds the hover +, pinned to the left edge as the rows scroll sideways. -->
      <div class="sticky left-0 z-[1] h-0">
        {#if canComment && hovered}
          {@const at = hovered}
          <button
            type="button"
            tabindex="-1"
            class="absolute left-1 grid size-4 place-items-center rounded preset-filled-primary-500"
            style:top="{at.top + 2}px"
            aria-label="Comment on {lineLabel(at.side, at.line)}"
            onclick={() => {
              onSelectLine(at.side, at.line, false);
              onCompose("comment");
            }}
          >
            <Plus size={11} aria-hidden="true" />
          </button>
        {/if}
      </div>
      {#if file.patchTruncated}
        <div class="p-4 text-center text-xs text-surface-500">No text diff for this file (binary, or too large).</div>
      {/if}
      <!-- One stable wrapper: WebKit jumps the scroll when a node near the
           viewport is replaced, but not when what is inside one changes. -->
      <div class="w-max min-w-full">
        {#if rowsReady}
          {#each chunks as chunk (chunk.key)}
            <DiffChunk rows={chunk.rows.length} columns={chunk.columns} eager={eagerChunks.has(chunk.key)}>
              {#each chunk.rows as row (row.key)}
                {@render diffRow(row)}
              {/each}
            </DiffChunk>
          {/each}
        {:else}
          <div style:height="{rowCount * 20}px"></div>
        {/if}
      </div>
      {#if outside.length > 0}
        <div class="eyebrow sticky left-0 px-3 pt-2">Outside the diff</div>
        {#each outside as found (found.key)}
          {@render thread?.(found)}
        {/each}
      {/if}
    </div>
  {/if}
</section>

{#snippet diffRow(row: DiffRow)}
  {#if row.kind === "gap"}
    {@const last = row.gap === file.hunks.length}
    {@const small = row.hidden !== null && row.hidden <= EXPAND_STEP}
    <div class="ln bg-surface-100-900 text-surface-500">
      <span class="col-span-3 flex! items-center justify-end gap-0.5 pr-1!">
        {#if small}
          <TooltipButton
            label="Expand {plural(row.hidden ?? 0, "line")} (⇧-click: whole file)"
            class="flex h-5 w-6 items-center justify-center rounded-base hover:preset-tonal"
            onclick={(event: MouseEvent) => expand(event, row.gap, "all")}
          >
            <ChevronsUpDown size={14} />
          </TooltipButton>
        {:else}
          {#if row.gap > 0}
            <TooltipButton
              label="Expand down (⇧-click: whole file)"
              class="flex h-5 w-6 items-center justify-center rounded-base hover:preset-tonal"
              onclick={(event: MouseEvent) => expand(event, row.gap, "down")}
            >
              <ChevronDown size={14} />
            </TooltipButton>
          {/if}
          {#if !last}
            <TooltipButton
              label="Expand up (⇧-click: whole file)"
              class="flex h-5 w-6 items-center justify-center rounded-base hover:preset-tonal"
              onclick={(event: MouseEvent) => expand(event, row.gap, "up")}
            >
              <ChevronUp size={14} />
            </TooltipButton>
          {/if}
        {/if}
      </span>
      <span class="text-xs">
        {#if expandError}
          {expandError}
        {:else if row.hidden !== null}
          {plural(row.hidden, "unchanged line")}
        {/if}
      </span>
    </div>
  {:else if row.kind === "hunk"}
    <div class="ln bg-surface-100-900 text-surface-500">
      <span></span><span></span><span></span><span data-find={row.key}>{row.header}</span>
    </div>
  {:else}
    {@const selected = inRange(mine, file.path, row.side, row.number)}
    {@const html = highlighted?.get(row.key)}
    <div
      data-side={row.side}
      data-line={row.number}
      class="ln {selected ? "ln-sel" : row.line.kind === "add" ? "ln-add" : row.line.kind === "del" ? "ln-del" : ""}"
    >
      {#if row.side === "LEFT"}
        {@render lineNumber(row, selected)}<span>{row.line.newLine ?? ""}</span>
      {:else}
        <span>{row.line.oldLine ?? ""}</span>{@render lineNumber(row, selected)}
      {/if}
      <span>{row.line.kind === "add" ? "+" : row.line.kind === "del" ? "−" : ""}</span>
      <span data-find={row.key}
        >{#if html !== undefined}
          {@html html}
        {:else}
          {row.line.content}
        {/if}</span
      >
    </div>

    {#if mine && !composing && mine.side === row.side && mine.end === row.number}
      <div class="diff-pinned z-10 h-0">
        <div
          role="toolbar"
          aria-label={rangeLabel(mine)}
          class="popover-card absolute -top-1 right-3 z-10 flex gap-0.5 p-1"
        >
          <button type="button" class="btn btn-sm hover:preset-tonal text-[11px]" onclick={() => onCompose("comment")}>
            Comment <kbd class="kbd">C</kbd>
          </button>
          <button
            type="button"
            class="btn btn-sm hover:preset-tonal text-[11px]"
            onclick={() => onCompose("suggestion")}
          >
            Suggest change
          </button>
          {#if onAskAgent}
            <button
              type="button"
              class="btn btn-sm hover:preset-tonal text-[11px] text-primary-500"
              disabled={!!askHint}
              title={askHint ?? undefined}
              onclick={onAskAgent}
            >
              <Sparkles size={12} aria-hidden="true" />Ask agent
            </button>
          {/if}
        </div>
      </div>
    {/if}

    {#each threadsByLine.get(`${row.side}:${row.number}`) ?? [] as found (found.key)}
      {@render thread?.(found)}
    {/each}
    {#each pendingByLine.get(`${row.side}:${row.number}`) ?? [] as entry (entry.id)}
      {@render pendingCard(entry)}
    {/each}
    {#if composing && composing.range.side === row.side && composing.range.end === row.number}
      {#key `${composing.range.start}-${composing.range.end}-${composing.mode}`}
        <LineComposer
          label={rangeLabel(composing.range)}
          mode={composing.mode}
          initialReplacement={composing.mode === "suggestion" ? rangeText(file, composing.range) : ""}
          {addLabel}
          onAdd={onAddEntry}
          onCancel={onCancelComposer}
        />
      {/key}
    {/if}
    {@render afterLine?.({ path: file.path, side: row.side, line: row.number })}
  {/if}
{/snippet}

{#snippet lineNumber(row: Extract<DiffRow, { kind: "line" }>, selected: boolean)}
  {#if row.extra}
    <span>{row.number}</span>
  {:else}
  <button
    type="button"
    class="text-right {selected ? "font-semibold text-surface-900-100" : ""}"
    aria-label="Select {lineLabel(row.side, row.number)}"
    aria-pressed={selected}
    disabled={!canComment}
    onpointerdown={(event) => startDrag(event, row.side, row.number)}
    onclick={(event) => keySelect(event, row.side, row.number)}
  >
    {row.side === "LEFT" ? row.line.oldLine : row.line.newLine}
  </button>
{/if}
{/snippet}

{#snippet pendingCard(entry: PendingEntry)}
  {#if editingEntry === entry.id && onUpdateEntry}
    {@const at = entryLocation(entry)}
    <LineComposer
      label={entry.kind === "reply" || at.line === null
        ? entryLabel(entry)
        : rangeLabel({ start: entry.anchor.startLine ?? at.line, end: at.line })}
      mode={entry.kind === "suggestion" ? "suggestion" : "comment"}
      editing
      initialBody={entry.body}
      initialReplacement={entry.kind === "suggestion" ? entry.replacement : ""}
      onAdd={(body, replacement) => {
        onUpdateEntry(entry.id, replacement === null ? { body } : { body, replacement });
        editingEntry = null;
      }}
      onCancel={() => (editingEntry = null)}
    />
  {:else}
    {@render pendingView(entry)}
  {/if}
{/snippet}

{#snippet pendingView(entry: PendingEntry)}
  <!-- Focusable from script only: a jump to it lands focus here. -->
  <div
    id="pending-{entry.id}"
    tabindex="-1"
    class="diff-inset flex items-start gap-2 rounded-container border border-dashed border-surface-300-700 p-2.5 text-xs outline-none focus-visible:ring-2 focus-visible:ring-primary-500"
  >
    <span class="status-badge preset-tonal">Pending</span>
    <div class="min-w-0 grow">
      <div class="font-mono text-[11px] text-surface-500">{entryLabel(entry)}</div>
      <CommentBody body={entry.body} findId="pending:{entry.id}" />
      {#if entry.kind === "suggestion"}
        <pre
          class="mt-1 rounded bg-surface-100-900 p-1.5 font-mono text-[11px] whitespace-pre-wrap"
          data-find="pending:{entry.id}:replacement"
        >{entry.replacement}</pre>
      {/if}
    </div>
    {#if onUpdateEntry}
      <TooltipButton
        type="button"
        label="Edit pending {entry.kind === "reply" ? "reply" : "comment"}"
        class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
        onclick={() => (editingEntry = entry.id)}
      >
        <Pencil size={12} aria-hidden="true" />
      </TooltipButton>
    {/if}
    <TooltipButton
      type="button"
      label="Remove pending {entry.kind === "reply" ? "reply" : "comment"}"
      class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
      onclick={() => onRemoveEntry(entry.id)}
    >
      <X size={13} aria-hidden="true" />
    </TooltipButton>
  </div>
{/snippet}
