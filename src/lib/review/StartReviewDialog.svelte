<script lang="ts" module>
  import type { AgentReviewRequest } from "$lib/types";

  /** Start an agent review as asked, or open the PR without one. */
  export type StartReviewResult = { kind: "start"; request: AgentReviewRequest } | { kind: "open" };
</script>

<script lang="ts">
  import type { DialogClose } from "$lib/app/dialogs.svelte";
  import DialogShell from "$lib/components/DialogShell.svelte";
  import Segmented from "$lib/components/Segmented.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { DEFAULT_FOCUS, defaultReviewHarness, installedHarnesses } from "$lib/review/agentReviews.svelte";
  import type { CheckoutTarget, FocusArea, HarnessKind, InboxPr } from "$lib/types";
  import { harnessLabel } from "$lib/utils/capabilities";

  /**
   * Start review on a checked-out PR, or on a whole stack as one run: the
   * harness, focus areas, what else the reviewer wants looked at, and how
   * Findings come back. The agent works in a throwaway worktree at the
   * head, so nothing has to be checked out and no worktree of the
   * reviewer's is touched.
   */

  let {
    prs,
    targets,
    harnesses = installedHarnesses(),
    close,
  }: {
    /** One PR, or a stack's open PRs bottom first. */
    prs: InboxPr[];
    /** The same PRs as what the review runs on. */
    targets: CheckoutTarget[];
    /** The harnesses to offer: what this Home has installed. */
    harnesses?: HarnessKind[];
    close: DialogClose<StartReviewResult>;
  } = $props();

  const FOCUS: { value: FocusArea; label: string }[] = [
    { value: "correctness", label: "Correctness" },
    { value: "tests", label: "Tests" },
    { value: "accessibility", label: "Accessibility" },
    { value: "performance", label: "Performance" },
    { value: "agentInstructions", label: "Follow the repo's agent instructions" },
    { value: "runTests", label: "Run tests" },
  ];

  // svelte-ignore state_referenced_locally -- the starting choice only.
  let harness = $state<HarnessKind>(defaultReviewHarness(harnesses));
  let focus = $state<FocusArea[]>([...DEFAULT_FOCUS]);
  let keepDrafts = $state(true);
  let rerun = $state(false);
  let instructions = $state("");

  const wholeStack = $derived(prs.length > 1);
  /** The PR the review is filed under: the top of a stack. */
  const filedUnder = $derived(prs[prs.length - 1]);
  const subtitle = $derived(
    wholeStack
      ? `${prs.map((pr) => `#${pr.number}`).join(", ")} · one review, bottom first`
      : `${filedUnder.author} · ${filedUnder.title} · +${filedUnder.additions} −${filedUnder.deletions}`,
  );

  function toggleFocus(area: FocusArea) {
    if (focus.includes(area)) {
      focus = focus.filter((entry) => entry !== area);
      return;
    }
    focus = FOCUS.map((option) => option.value).filter((value) => value === area || focus.includes(value));
  }

  function start() {
    close({
      kind: "start",
      request: {
        targets,
        harness,
        // A plain array: the request outlives the dialog's state.
        focus: [...focus],
        keepDrafts,
        rerunOnNewCommits: rerun,
        extraInstructions: instructions.trim(),
      },
    });
  }
</script>

<DialogShell
  title={wholeStack ? "Review whole stack" : `Review #${filedUnder.number}`}
  {subtitle}
  width={540}
  onClose={() => close()}
>
  <div class="mt-4 flex flex-col gap-4 text-xs">
    <p class="text-surface-500">
      Works in a temporary worktree at {wholeStack ? "the top PR's head" : "the PR's head"}, where the agent can build
      and measure. It is removed when the review ends, and your own worktrees are left alone.
      {#if focus.includes("runTests")}
        The repository's setup command runs there first.
      {/if}
    </p>

    <div class="flex flex-col gap-1.5">
      <div class="eyebrow">Agent review</div>
      <div class="flex flex-wrap items-center gap-2">
        <Segmented
          label="Harness"
          value={harness}
          options={harnesses.map((kind) => ({ value: kind, label: harnessLabel(kind) }))}
          onChange={(next) => (harness = next)}
        />
        <span class="text-surface-500">Runs as its own thread, filed under #{filedUnder.number}</span>
      </div>
      <div class="flex flex-wrap gap-1.5">
        {#each FOCUS as option (option.value)}
          <button
            type="button"
            class={focus.includes(option.value) ? "pill-active" : "pill"}
            aria-pressed={focus.includes(option.value)}
            onclick={() => toggleFocus(option.value)}
          >
            {option.label}
          </button>
        {/each}
      </div>
    </div>

    <label class="flex flex-col gap-1.5">
      <span class="eyebrow">Extra instructions</span>
      <textarea
        class="field resize-none text-[13px]"
        rows="3"
        placeholder="Anything else to look for or leave alone in this run"
        bind:value={instructions}
      ></textarea>
    </label>

    <div class="panel-card">
      <div class="flex items-center justify-between gap-4 px-3 py-2.5">
        <div>
          <div class="font-medium">Keep findings as drafts</div>
          <div class="text-surface-500">Nothing reaches GitHub until you add it to your review.</div>
        </div>
        <Toggle checked={keepDrafts} label="Keep findings as drafts" onChange={(on) => (keepDrafts = on)} />
      </div>
      <div class="h-px bg-surface-200-800"></div>
      <div class="flex items-center justify-between gap-4 px-3 py-2.5">
        <div>
          <div class="font-medium">Re-run when new commits land</div>
          <div class="text-surface-500">Reviews only the commits since the last run.</div>
        </div>
        <Toggle checked={rerun} label="Re-run when new commits land" onChange={(on) => (rerun = on)} />
      </div>
    </div>
  </div>

  {#snippet footer()}
    <button type="button" class="btn btn-sm hover:preset-tonal" onclick={() => close()}>Cancel</button>
    {#if !wholeStack}
      <button type="button" class="btn btn-sm preset-tonal" onclick={() => close({ kind: "open" })}>
        Open without agent
      </button>
    {/if}
    <button type="button" class="btn btn-sm preset-filled-primary-500" onclick={start}>Start review</button>
  {/snippet}
</DialogShell>
