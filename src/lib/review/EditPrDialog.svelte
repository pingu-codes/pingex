<!-- Edit a PR's title and description. Only what changed is sent; GitHub's
     refusal keeps the dialog open with its message. Resolves true once saved. -->
<script lang="ts">
  import type { DialogClose } from "$lib/app/dialogs.svelte";
  import DialogShell from "$lib/components/DialogShell.svelte";
  import { ACTION_LABELS } from "$lib/review/actions";
  import type { PrEdit } from "$lib/types";
  import { submitState } from "$lib/utils/actionState.svelte";

  let {
    number,
    title: initialTitle,
    body: initialBody,
    submit,
    close,
  }: {
    number: number;
    title: string;
    body: string;
    /** Saves the edit; rejecting keeps the dialog open with the error. */
    submit: (edit: PrEdit) => Promise<unknown>;
    close: DialogClose<boolean>;
  } = $props();

  // svelte-ignore state_referenced_locally -- starts from the PR as read.
  let title = $state(initialTitle);
  // svelte-ignore state_referenced_locally -- likewise.
  let body = $state(initialBody);
  const action = submitState();

  const edit = $derived<PrEdit>({
    ...(title.trim() !== initialTitle ? { title: title.trim() } : {}),
    ...(body !== initialBody ? { body } : {}),
  });
  const changed = $derived(Object.keys(edit).length > 0);
  const ready = $derived(changed && title.trim().length > 0 && !action.busy);

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!ready) return;
    if (await action.run(() => submit(edit))) close(true);
  }
</script>

<DialogShell title={ACTION_LABELS.editPr} subtitle="#{number}" width={560} onClose={() => close()}>
  <form id="edit-pr-form" class="mt-4 flex flex-col gap-3 text-xs" onsubmit={save}>
    <label class="flex flex-col gap-1">
      <span class="font-medium">Title</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="field text-xs" bind:value={title} data-autofocus>
    </label>
    <label class="flex flex-col gap-1">
      <span class="font-medium">Description</span>
      <textarea class="field min-h-48 resize-y font-mono text-xs leading-5" rows={12} bind:value={body}></textarea>
    </label>
    {#if !title.trim()}
      <p class="text-surface-500">A pull request needs a title.</p>
    {/if}
    {#if action.error}
      <div class="error-note" role="alert">{action.error}</div>
    {/if}
  </form>
  {#snippet footer()}
    <button type="button" class="btn btn-sm hover:preset-tonal" onclick={() => close()}>Cancel</button>
    <button type="submit" form="edit-pr-form" class="btn btn-sm preset-filled-primary-500" disabled={!ready}>
      {action.busy ? "Saving…" : "Save"}
    </button>
  {/snippet}
</DialogShell>
