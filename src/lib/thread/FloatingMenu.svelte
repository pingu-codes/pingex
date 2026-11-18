<script lang="ts">
  import {
    Bot,
    ChevronDown,
    Code2,
    FileDiff,
    Folder,
    FolderTree,
    Gauge,
    Globe,
    Lightbulb,
    ListTree,
    MessageCircleQuestion,
    Plus,
    ScrollText,
    Square,
    SquareTerminal,
  } from "@lucide/svelte";
  import { Menu, Portal, ToggleGroup } from "@skeletonlabs/skeleton-svelte";
  import { untrack } from "svelte";
  import { allSegments, totals } from "$lib/changes/changesPage";
  import { messageLog } from "$lib/layout/messageLogPrefs.svelte";
  import UsageMeter from "$lib/layout/UsageMeter.svelte";
  import { accountUsage } from "$lib/services/accountUsage.svelte";
  import { elapsedLabel, processClock, type RunningProcess } from "$lib/services/processes.svelte";
  import { type StatusBucket, statusBucket, statusTone } from "$lib/thread/agentStatus";
  import type { ContextStats } from "$lib/thread/contextUsage";
  import { changeLabel } from "$lib/thread/fileChanges";
  import type { MenuChangesScope } from "$lib/thread/menuChanges";
  import { formatCost } from "$lib/thread/usageCost";
  import type { FileUpdateChange, SubagentDetail, ThreadChanges } from "$lib/types";
  import { fileIconFor } from "$lib/utils/fileIcons";
  import { formatTokensShort } from "$lib/utils/format";
  import { basename } from "$lib/utils/path";

  let {
    plan,
    outputs,
    changes = null,
    changesScope = "thread",
    onChangesScope = () => {},
    sources,
    sideQuestionCount,
    subagents = [],
    processes = [],
    currentThreadId = null,
    contextStats = null,
    costUsd = null,
    onOpenFinder,
    onOpenZed,
    onShowPlan,
    onShowSources,
    onShowSideQuestions,
    onShowChanges = () => {},
    onShowFiles,
    onShowMessageLog,
    onShowStatus = () => {},
    onShowBrowser,
    onOpenSubagent = () => {},
    onOpenProcess = () => {},
    onStopProcess,
    onStopAllBackground,
    onPanelOpen,
  }: {
    plan: string | null;
    /** Every file the thread's edits touched: what the menu lists when the
     *  thread works outside any Git repository. */
    outputs: FileUpdateChange[];
    /** The thread's repositories, split by segment, in `changesScope`. */
    changes?: ThreadChanges | null;
    /** What the Changes section lists: this thread's changes, or the
     *  working tree as git status shows it. */
    changesScope?: MenuChangesScope;
    onChangesScope?: (scope: MenuChangesScope) => void;
    sources: string[];
    sideQuestionCount: number;
    subagents?: SubagentDetail[];
    /** Commands Codex is running (or ran), across all threads. */
    processes?: RunningProcess[];
    /** Marks which processes belong to this thread vs another one. */
    currentThreadId?: string | null;
    contextStats?: ContextStats | null;
    /** Estimated API-equivalent spend for this thread, when a model is known. */
    costUsd?: number | null;
    onOpenFinder: () => void;
    onOpenZed: () => void;
    onShowPlan: () => void;
    onShowSources: () => void;
    onShowSideQuestions: () => void;
    /** Open the Changes page, on `path` when given. */
    onShowChanges?: (path: string | null) => void;
    onShowFiles: () => void;
    onShowMessageLog: () => void;
    /** Open the status panel: context composition, spend and account limits. */
    onShowStatus?: () => void;
    /** Open the Browser panel; absent when the harness has no browser use. */
    onShowBrowser?: () => void;
    onOpenSubagent?: (agent: SubagentDetail) => void;
    onOpenProcess?: (process: RunningProcess) => void;
    /** Stop a command that has a PTY session; absent when the harness keeps
     *  no background terminals. */
    onStopProcess?: (process: RunningProcess) => void;
    /** Stop every background terminal of this thread. */
    onStopAllBackground?: () => void;
    /** The overview panel opened: a moment to refresh what it shows. */
    onPanelOpen?: () => void;
  } = $props();

  /** Each changed file once, across the segments in reading order. */
  const changeRows = $derived.by(() => {
    const segments = allSegments(changes);
    const seen = new Set<string>();
    const rows: { key: string; path: string; additions: number; deletions: number }[] = [];
    for (const { repo, segment } of segments) {
      for (const file of segment.files) {
        const key = `${repo.root}\u0000${file.path}`;
        if (seen.has(key)) continue;
        seen.add(key);
        rows.push({ key, path: file.path, additions: file.additions, deletions: file.deletions });
      }
    }
    return rows;
  });
  const changeTotals = $derived(totals(changes));
  /** No repository behind the thread: the edits it reported stand in. */
  const reportedOnly = $derived(!!changes && changes.repos.length === 0);
  /** Why there is nothing to list, when a repository says (no Start snapshot yet). */
  const changesNote = $derived(changes?.repos.find((repo) => repo.note)?.note ?? null);
  const changeScopes: { value: MenuChangesScope; label: string; title: string }[] = [
    { value: "thread", label: "This thread", title: "What changed since this thread started" },
    { value: "status", label: "Git", title: "Staged and unstaged changes, as git status shows them" },
  ];
  // The overview panel is persistent: it starts open and only the toggle
  // button closes it, so opening plan/sources/side questions keeps it around.
  let panel = $state(true);
  $effect(() => {
    if (panel) untrack(() => onPanelOpen?.());
  });

  const cost = $derived(formatCost(costUsd));
  // Named per-model buckets (e.g. Spark) sit alongside the account-wide limit.
  const extraLimits = $derived(
    Object.values(accountUsage.byLimitId).filter(
      (bucket) => bucket.limitName && bucket.limitId !== accountUsage.snapshot?.limitId,
    ),
  );
  const subagentById = $derived(new Map(subagents.map((agent) => [agent.id, agent])));
  const orderedSubagents = $derived.by(() => {
    const children = new Map<string, SubagentDetail[]>();
    for (const agent of subagents) {
      const group = children.get(agent.parentThreadId) ?? [];
      group.push(agent);
      children.set(agent.parentThreadId, group);
    }
    const ordered: SubagentDetail[] = [];
    const seen = new Set<string>();
    const visit = (agent: SubagentDetail) => {
      if (seen.has(agent.id)) return;
      seen.add(agent.id);
      ordered.push(agent);
      for (const child of children.get(agent.id) ?? []) visit(child);
    };
    for (const agent of subagents.filter((candidate) => !subagentById.has(candidate.parentThreadId))) visit(agent);
    for (const agent of subagents) visit(agent);
    return ordered;
  });
  const subagentDepth = (agent: SubagentDetail) => {
    let depth = 0;
    let parent = subagentById.get(agent.parentThreadId);
    const seen = new Set<string>();
    while (parent && !seen.has(parent.id)) {
      seen.add(parent.id);
      depth += 1;
      parent = subagentById.get(parent.parentThreadId);
    }
    return depth;
  };
  const subagentLabel = (agent: SubagentDetail) => agent.agentNickname ?? agent.agentRole ?? agent.title;

  // Running first, then newest; the current thread's ahead of other threads'.
  const orderedProcesses = $derived(
    [...processes].sort((a, b) => {
      const running = Number(b.status === "running") - Number(a.status === "running");
      if (running !== 0) return running;
      const local = Number(b.threadId === currentThreadId) - Number(a.threadId === currentThreadId);
      if (local !== 0) return local;
      return b.startedAt - a.startedAt;
    }),
  );

  // Chips filter the process list; only Active is on by default so a long
  // history of finished commands doesn't bury the ones still running.
  const processFilterOptions: StatusBucket[] = ["Active", "Finished", "Failed"];
  let processFilters = $state<string[]>(["Active"]);
  const backgroundHere = $derived(
    processes.filter(
      (process) => process.threadId === currentThreadId && process.background && process.status === "running",
    ).length,
  );
  // Stopped (interrupted) commands are done running, so they live under Finished.
  const processFilterBucket = (status: string): StatusBucket => {
    const bucket = statusBucket(status);
    return bucket === "Stopped" ? "Finished" : bucket;
  };
  const visibleProcesses = $derived(
    orderedProcesses.filter((process) => processFilters.includes(processFilterBucket(process.status))),
  );
</script>

{#snippet section(title: string, count = 0, first = false)}
  <div
    class="flex items-center px-1 pb-1 eyebrow text-[10px] {first ? "" : "mt-2 border-t border-surface-200-800 pt-2"}"
  >
    <span class="flex-1">{title}</span>
    {#if count > 0}
      <span class="tabular-nums">{count}</span>
    {/if}
  </div>
{/snippet}

{#snippet empty(text: string)}
  <p class="px-2 py-1 text-xs text-surface-500">{text}</p>
{/snippet}

<div class="pointer-events-none absolute inset-0 z-30 select-none">
  <!-- backdrop-blur makes this a stacking context, so it needs its own z-index
       to paint above the overview panel below it. -->
  <div
    class="pointer-events-auto absolute right-4 top-2 z-50 flex items-center gap-1 rounded-full border border-surface-200-800 bg-surface-50-950/95 p-1 shadow-md backdrop-blur"
  >
    <!-- The menu claims Escape while open, so the composer never reads it as
         "interrupt the running turn". -->
    <Menu
      positioning={{ placement: "bottom-end" }}
      onSelect={({ value }) => (value === "finder" ? onOpenFinder() : onOpenZed())}
    >
      <Menu.Trigger
        class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium hover:preset-tonal"
      >
        Open in
        <ChevronDown size={12} class="text-surface-500" />
      </Menu.Trigger>
      <Portal>
        <Menu.Positioner>
          <Menu.Content class="popover-card z-50 w-[160px] min-w-0 gap-0 p-1">
            <Menu.Item value="finder" class="menu-row">
              <Folder size={13} class="text-surface-500" />
              <Menu.ItemText class="flex-1">Finder</Menu.ItemText>
            </Menu.Item>
            <Menu.Item value="zed" class="menu-row">
              <Code2 size={13} class="text-surface-500" />
              <Menu.ItemText class="flex-1">Zed</Menu.ItemText>
            </Menu.Item>
          </Menu.Content>
        </Menu.Positioner>
      </Portal>
    </Menu>
    <button
      aria-label="Thread overview"
      onclick={() => (panel = !panel)}
      class="btn-icon btn-icon-sm hover:preset-tonal text-surface-600-400"
    >
      <ListTree size={14} />
    </button>
  </div>

  {#if panel}
    <!-- The full-height overlay makes this panel's bottom inset relative to the
         thread view, so long content scrolls inside the visible viewport. -->
    <div
      class="popover-card pointer-events-auto absolute right-4 top-[52px] bottom-4 z-40 w-[270px] overflow-y-auto p-2"
      role="menu"
      aria-label="Thread overview panel"
    >
      {@render section("Usage", 0, true)}
      <!-- The figures themselves live in the status panel; this row is the way in. -->
      <button type="button" onclick={onShowStatus} class="menu-row" aria-label="Show usage">
        <Gauge size={13} class="shrink-0 text-surface-500" />
        {#if contextStats}
          <span class="min-w-0 flex-1 truncate font-mono text-[11px]">
            {formatTokensShort(contextStats.usedTokens)}{contextStats.contextWindow
              ? ` / ${formatTokensShort(contextStats.contextWindow)}`
              : ""}{contextStats.percentUsed !== null ? ` · ${contextStats.percentUsed}%` : ""}
          </span>
          <span class="shrink-0 font-mono text-[11px] text-surface-500">
            {formatTokensShort(contextStats.sessionTotalTokens)}{cost ? ` · ≈${cost}` : ""}
          </span>
        {:else}
          <span class="min-w-0 flex-1 truncate text-surface-500">No tokens used yet</span>
        {/if}
      </button>
      <div class="space-y-2 px-2 pb-1 pt-1">
        <UsageMeter snapshot={accountUsage.snapshot} />
        {#each extraLimits as bucket (bucket.limitId)}
          <UsageMeter snapshot={bucket} namePrefix={bucket.limitName} />
        {/each}
      </div>

      {@render section("Plan")}
      {#if plan}
        <button onclick={onShowPlan} class="menu-row">
          <Lightbulb size={13} class="shrink-0 text-warning-500" />
          <span class="min-w-0 flex-1 truncate">{plan.split("\n")[0].replace(/^#+\s*/, "")}</span>
        </button>
      {:else}
        {@render empty("No plan in this thread.")}
      {/if}

      {@render section("Changes", reportedOnly ? outputs.length : changeTotals.files)}
      {#if !reportedOnly}
        <ToggleGroup
          value={[changesScope]}
          onValueChange={(details) => {
            const next = details.value[0] as MenuChangesScope | undefined;
            if (next && next !== changesScope) onChangesScope(next);
          }}
          aria-label="Which changes"
          class="flex gap-1 overflow-visible rounded-none border-0 px-1 pb-1.5"
        >
          {#each changeScopes as option (option.value)}
            <ToggleGroup.Item
              value={option.value}
              title={option.title}
              class="h-auto rounded-full border border-surface-200-800 px-2 py-0.5 text-[10px] leading-normal font-medium text-surface-500 transition-colors hover:preset-tonal data-[state=on]:border-primary-500/40 data-[state=on]:bg-primary-500/15 data-[state=on]:text-primary-500"
            >
              {option.label}
            </ToggleGroup.Item>
          {/each}
        </ToggleGroup>
      {/if}
      {#if !changes}
        {@render empty("Reading changes…")}
      {:else if reportedOnly}
        {#if outputs.length === 0}
          {@render empty("No files changed yet.")}
        {:else}
          <div class="max-h-56 overflow-y-auto">
            {#each outputs as change (change.path)}
              {@const icon = fileIconFor(basename(change.path))}
              <button onclick={() => onShowChanges(change.path)} title={change.path} class="menu-row">
                <icon.icon size={13} class="shrink-0 {icon.class}" />
                <span class="min-w-0 flex-1 truncate">{basename(change.path)}</span>
                <span class="shrink-0 text-[10px] uppercase tracking-wide text-surface-500">
                  {changeLabel(change.kind.type)}
                </span>
              </button>
            {/each}
          </div>
        {/if}
      {:else if changeRows.length === 0}
        {@render empty(
          changesNote ??
            (changesScope === "thread" ? "Nothing changed since this thread started." : "The working tree is clean."),
        )}
      {:else}
        <div class="max-h-56 overflow-y-auto">
          <!-- The first rows only; the Changes page has the rest. -->
          {#each changeRows.slice(0, 50) as file (file.key)}
            {@const icon = fileIconFor(basename(file.path))}
            <button onclick={() => onShowChanges(file.path)} title={file.path} class="menu-row">
              <icon.icon size={13} class="shrink-0 {icon.class}" />
              <span class="min-w-0 flex-1 truncate">{basename(file.path)}</span>
              <span class="shrink-0 text-[10px] tabular-nums text-success-500">+{file.additions}</span>
              <span class="shrink-0 text-[10px] tabular-nums text-error-500">−{file.deletions}</span>
            </button>
          {/each}
        </div>
      {/if}
      {#if changes}
        <button onclick={() => onShowChanges(null)} class="menu-row text-surface-500">
          <FileDiff size={13} class="shrink-0" />
          <span class="min-w-0 flex-1 truncate">Open Changes</span>
          {#if !reportedOnly && changeTotals.files > 0}
            <span class="shrink-0 text-[10px] tabular-nums">
              <span class="text-success-500">+{changeTotals.additions}</span>
              <span class="text-error-500">−{changeTotals.deletions}</span>
            </span>
          {/if}
        </button>
      {/if}

      {@render section("Sources")}
      {#if sources.length === 0}
        {@render empty("No web searches.")}
      {:else}
        <button onclick={onShowSources} class="menu-row">
          <Globe size={13} class="shrink-0 text-surface-500" />
          <span class="min-w-0 flex-1 truncate">Web search</span>
          <span class="text-[10px] text-surface-500">{sources.length}</span>
        </button>
      {/if}

      {@render section("Subagents", subagents.length)}
      {#if subagents.length === 0}
        {@render empty("No subagents in this thread.")}
      {:else}
        <div class="max-h-52 overflow-y-auto">
          {#each orderedSubagents as agent (agent.id)}
            {@const state = statusBucket(agent.status)}
            <div class="flex w-full items-start rounded hover:preset-tonal">
              <button
                onclick={() => onOpenSubagent(agent)}
                style={`padding-left: ${8 + subagentDepth(agent) * 14}px`}
                class="flex min-w-0 flex-1 items-start gap-2 py-1.5 pr-2 text-left"
                aria-label={`Open subagent ${subagentLabel(agent)}`}
              >
                <Bot size={13} class="mt-0.5 shrink-0 {statusTone(agent.status)}" />
                <span class="min-w-0 flex-1">
                  <span class="flex items-center gap-1.5">
                    <span class="min-w-0 flex-1 truncate text-xs">{subagentLabel(agent)}</span>
                    <span class="text-[9px] {statusTone(agent.status)}">{state}</span>
                  </span>
                  <span class="mt-0.5 flex flex-wrap gap-1 text-[9px] text-surface-500">
                    <span>{agent.model ?? "Default model"}</span>
                    <span>·</span>
                    <span class="capitalize">{agent.reasoningEffort ?? "Default effort"}</span>
                  </span>
                </span>
              </button>
            </div>
          {/each}
        </div>
      {/if}

      {@render section("Processes", processes.length)}
      {#if processes.length === 0}
        {@render empty("No commands run yet.")}
      {:else}
        <ToggleGroup
          multiple
          value={processFilters}
          onValueChange={(details) => (processFilters = details.value)}
          aria-label="Filter processes"
          class="flex gap-1 overflow-visible rounded-none border-0 px-1 pb-1.5"
        >
          {#each processFilterOptions as filter (filter)}
            <ToggleGroup.Item
              value={filter}
              class="h-auto rounded-full border border-surface-200-800 px-2 py-0.5 text-[10px] leading-normal font-medium text-surface-500 transition-colors hover:preset-tonal data-[state=on]:border-primary-500/40 data-[state=on]:bg-primary-500/15 data-[state=on]:text-primary-500"
            >
              {filter}
            </ToggleGroup.Item>
          {/each}
        </ToggleGroup>
        {#if visibleProcesses.length === 0}
          {@render empty("No matching processes.")}
        {/if}
        {#if onStopAllBackground && backgroundHere > 0}
          <button
            onclick={onStopAllBackground}
            class="menu-row text-error-500"
            aria-label="Stop all background processes"
          >
            <Square size={12} class="shrink-0" />
            <span class="min-w-0 flex-1 truncate">
              Stop {backgroundHere === 1 ? "the background process" : `all ${backgroundHere} background processes`}
            </span>
          </button>
        {/if}
        <div class="max-h-52 overflow-y-auto">
          {#each visibleProcesses as process (process.key)}
            {@const state = statusBucket(process.status)}
            {@const stoppable = onStopProcess && process.status === "running" && process.processId}
            <div class="group flex items-start rounded hover:preset-tonal">
              <button
                onclick={() => onOpenProcess(process)}
                class="flex min-w-0 flex-1 items-start gap-2 px-2 py-1.5 text-left"
                aria-label={`Open process ${process.command}`}
              >
                <SquareTerminal size={13} class="mt-0.5 shrink-0 {statusTone(process.status)}" />
                <span class="min-w-0 flex-1">
                  <span class="flex items-center gap-1.5">
                    <span class="min-w-0 flex-1 truncate font-mono text-xs">{process.command || "(command)"}</span>
                    <span class="text-[9px] {statusTone(process.status)}">{state}</span>
                  </span>
                  <span class="mt-0.5 flex flex-wrap gap-1 text-[9px] text-surface-500">
                    {#if process.status === "running"}
                      <span class="tabular-nums">{elapsedLabel(process.startedAt, processClock.now)}</span>
                    {:else if process.exitCode != null}
                      <span>exit {process.exitCode}</span>
                    {/if}
                    {#if process.background && process.status === "running"}
                      <span>·</span>
                      <span class="text-primary-500">background</span>
                    {/if}
                    {#if process.threadId !== currentThreadId}
                      <span>·</span>
                      <span>other thread</span>
                    {/if}
                  </span>
                </span>
              </button>
              {#if stoppable}
                <button
                  onclick={() => onStopProcess?.(process)}
                  class="btn-icon btn-icon-sm mt-1 mr-1 shrink-0 rounded-md text-surface-500 transition hover:text-error-500"
                  aria-label={`Stop process ${process.command}`}
                  title="Stop this process"
                >
                  <Square size={11} />
                </button>
              {/if}
            </div>
          {/each}
        </div>
      {/if}

      <div class="mt-2 border-t border-surface-200-800 pt-1.5">
        <button onclick={onShowSideQuestions} class="menu-row">
          <MessageCircleQuestion size={13} class="shrink-0 text-primary-500" />
          <span class="flex-1">Side questions</span>
          {#if sideQuestionCount > 0}
            <span class="rounded-full bg-primary-500/15 px-1.5 py-0.5 text-[10px] font-medium text-primary-500"
              >{sideQuestionCount}</span
            >
          {:else}
            <Plus size={12} class="text-surface-500" />
          {/if}
        </button>
        <button onclick={onShowFiles} class="menu-row">
          <FolderTree size={13} class="shrink-0 text-surface-500" />
          <span class="flex-1">Files</span>
        </button>
        {#if onShowBrowser}
          <button onclick={onShowBrowser} class="menu-row">
            <Globe size={13} class="shrink-0 text-surface-500" />
            <span class="flex-1">Browser</span>
          </button>
        {/if}
        {#if messageLog.enabled}
          <button onclick={onShowMessageLog} class="menu-row">
            <ScrollText size={13} class="shrink-0 text-surface-500" />
            <span class="flex-1">Message log</span>
          </button>
        {/if}
      </div>
    </div>
  {/if}
</div>
