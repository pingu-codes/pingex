<script lang="ts">
  import { Target } from "@lucide/svelte";
  import type { GoalChange, ThreadGoal } from "$lib/types";
  import { getGoalMarkerContext, goalChangeLabel, isPastGoal } from "./goalHistory";

  /** One change to the thread's goal, drawn where it happened in the transcript. */
  let { change, goal }: { change: GoalChange; goal: ThreadGoal } = $props();

  const context = getGoalMarkerContext();
  const past = $derived(context ? isPastGoal(goal, context.current()) : false);
  const live = $derived(!past && change !== "cleared" && goal.status === "active");
</script>

<div class="group flex items-center gap-2 text-[11px] text-surface-500" data-testid="goal-marker" data-change={change}>
  <hr class="min-w-4 flex-1 border-surface-200-800">
  <Target size={12} class="shrink-0 {live ? "text-primary-500" : ""}" />
  <span class="shrink-0 font-medium">{goalChangeLabel(change, goal)}</span>
  <span class="min-w-0 max-w-md truncate text-surface-700-300" title={goal.objective}>{goal.objective}</span>
  {#if past && context}
    <!-- Revealed on hover: a past goal can have several markers, and a button on
         each would crowd the transcript. -->
    <button
      type="button"
      class="btn btn-sm preset-tonal h-5 shrink-0 px-2 text-[11px] opacity-0 transition group-hover:opacity-100 focus-visible:opacity-100"
      onclick={() => context.restore(goal)}
    >
      Set again
    </button>
  {/if}
  <hr class="min-w-4 flex-1 border-surface-200-800">
</div>
