<!--
  The review page's Checks tab: how the head's checks stand, every check by
  workflow, and, when some fail, their logs and a re-run. The page holds the
  logs, which outlive the tab.
-->
<script lang="ts" module>
  import type { PrCheck } from "$lib/types";

  /** The order buckets list in: what needs attention first. */
  const BUCKET_ORDER = ["fail", "pending", "pass", "skipping", "cancel"];

  function rank(check: PrCheck): number {
    const index = BUCKET_ORDER.indexOf(check.bucket);
    return index === -1 ? BUCKET_ORDER.length : index;
  }

  export type CheckGroup = { workflow: string | null; checks: PrCheck[] };

  /** Checks grouped by workflow, worst first within each group; groups by
   *  their worst check, then name, with checks outside a workflow last. */
  export function groupChecks(checks: readonly PrCheck[]): CheckGroup[] {
    const groups = new Map<string | null, PrCheck[]>();
    for (const check of checks) {
      const key = check.workflow || null;
      const group = groups.get(key);
      if (group) group.push(check);
      else groups.set(key, [check]);
    }
    const sorted = [...groups].map(([workflow, list]) => ({
      workflow,
      checks: [...list].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name)),
    }));
    const worst = (group: CheckGroup) => rank(group.checks[0]);
    return sorted.sort((a, b) => {
      if ((a.workflow === null) !== (b.workflow === null)) return a.workflow === null ? 1 : -1;
      return worst(a) - worst(b) || (a.workflow ?? "").localeCompare(b.workflow ?? "");
    });
  }
</script>

<script lang="ts">
  import { CircleCheck, CircleMinus, CircleSlash, CircleX, Clock, ExternalLink } from "@lucide/svelte";
  import { untrack } from "svelte";
  import LoadError from "$lib/components/LoadError.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import CheckLogList from "$lib/inbox/CheckLogList.svelte";
  import { checksFailing, checksLabel } from "$lib/review/review";
  import { commands } from "$lib/services/homeRouting";
  import { elapsedLabel } from "$lib/services/processes.svelte";
  import { query } from "$lib/services/queryCache.svelte";
  import { toastFailure } from "$lib/toaster";
  import type { CheckLog, PrDetail } from "$lib/types";

  let {
    repoDir,
    number,
    headSha,
    checks,
    logs,
    busy,
    onLoadLogs,
    onRerun,
  }: {
    repoDir: string;
    number: number;
    /** The PR's head; a new one re-reads the list. */
    headSha: string;
    checks: PrDetail["checks"];
    logs: CheckLog[] | null;
    busy: boolean;
    onLoadLogs: () => void;
    onRerun: () => unknown;
  } = $props();

  const list = query("reviewChecks", () => [repoDir, number]);
  const groups = $derived(list.value ? groupChecks(list.value) : []);
  const named = $derived(groups.some((group) => group.workflow !== null));

  // A new head, or a rollup that moved, means the list may have too.
  let seen: string | null = null;
  $effect(() => {
    const marker = `${headSha}:${JSON.stringify(checks)}`;
    if (seen !== null && seen !== marker) void untrack(() => list.reload());
    seen = marker;
  });

  // Running checks show how long they have been going, so the clock ticks
  // while any are pending.
  let now = $state(Date.now());
  const anyPending = $derived(list.value?.some((check) => check.bucket === "pending") ?? false);
  $effect(() => {
    if (!anyPending) return;
    now = Date.now();
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });

  function duration(check: PrCheck, at: number): string | null {
    const started = check.startedAt ? Date.parse(check.startedAt) : Number.NaN;
    if (Number.isNaN(started)) return null;
    if (check.bucket === "pending") return `running for ${elapsedLabel(started, at)}`;
    const completed = check.completedAt ? Date.parse(check.completedAt) : Number.NaN;
    return Number.isNaN(completed) ? null : elapsedLabel(started, completed);
  }

  const STATUS: Record<string, { label: string; icon: typeof CircleCheck; tone: string }> = {
    pass: { label: "Passed", icon: CircleCheck, tone: "text-success-500" },
    fail: { label: "Failed", icon: CircleX, tone: "text-error-500" },
    pending: { label: "Running", icon: Clock, tone: "text-surface-500" },
    skipping: { label: "Skipped", icon: CircleMinus, tone: "text-surface-400-600" },
    cancel: { label: "Cancelled", icon: CircleSlash, tone: "text-surface-400-600" },
  };
  const status = (check: PrCheck) => STATUS[check.bucket] ?? STATUS.pending;

  async function rerun() {
    try {
      await onRerun();
    } finally {
      void list.reload();
    }
  }

  function open(link: string) {
    void commands.openExternalUrl(link).catch(toastFailure);
  }
</script>

<div class="flex max-w-3xl flex-col gap-3">
  <div class="flex items-center gap-2">
    <span class={checksFailing(checks) ? "text-error-500" : "text-surface-500"}>
      {checksLabel(checks) ?? "No checks on this head."}
    </span>
    <span class="grow"></span>
    {#if checksFailing(checks)}
      <button type="button" class="btn btn-sm hover:preset-tonal text-[11px]" disabled={busy} onclick={onLoadLogs}>
        View failing logs
      </button>
      <button type="button" class="btn btn-sm preset-tonal text-[11px]" disabled={busy} onclick={() => void rerun()}>
        Re-run failed checks
      </button>
    {/if}
  </div>
  {#if logs}
    <CheckLogList {logs} />
  {/if}

  {#if list.loading}
    <div class="flex flex-col gap-1.5" role="status" aria-label="Loading checks">
      {#each [0, 1, 2] as row (row)}
        <div class="placeholder h-7 animate-pulse rounded-lg"></div>
      {/each}
    </div>
  {:else if list.error && !list.value}
    <LoadError title="Couldn't load the checks" message={list.error} onRetry={() => list.reload()} />
  {:else if groups.length === 0}
    <p class="empty-state">No checks on this pull request</p>
  {:else}
    {#each groups as group (group.workflow)}
      {@const title = group.workflow ?? (named ? "Other checks" : "Checks")}
      <section class="panel-card overflow-hidden" aria-label={title}>
        <h3 class="file-head px-2 text-[11px] font-semibold">{title}</h3>
        <ul class="divide-y divide-surface-200-800">
          {#each group.checks as check, index (`${check.name}:${index}`)}
            {@const shown = status(check)}
            {@const took = duration(check, now)}
            <li class="flex items-center gap-2 px-2 py-1.5 text-xs" aria-label={`${check.name}: ${shown.label}`}>
              <shown.icon size={14} class="shrink-0 {shown.tone}" aria-label={shown.label} role="img" />
              <span class="shrink-0 font-medium">{check.name}</span>
              {#if check.description}
                <span class="min-w-0 truncate text-surface-500" title={check.description}>{check.description}</span>
              {/if}
              <span class="grow"></span>
              {#if took}
                <span class="shrink-0 text-[11px] text-surface-500 tabular-nums">{took}</span>
              {/if}
              {#if check.link}
                {@const link = check.link}
                <TooltipButton
                  type="button"
                  label={`Open ${check.name}`}
                  class="btn-icon btn-icon-sm hover:preset-tonal shrink-0 text-surface-500"
                  onclick={() => open(link)}
                >
                  <ExternalLink size={12} aria-hidden="true" />
                </TooltipButton>
              {/if}
            </li>
          {/each}
        </ul>
      </section>
    {/each}
    {#if list.error}
      <LoadError title="Couldn't refresh the checks" message={list.error} onRetry={() => list.reload()} />
    {/if}
  {/if}
</div>
