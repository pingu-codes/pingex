<!--
  Editing a comment already on GitHub, in place of its body: a thread's
  comment, a conversation comment or a review's summary. ⌘↵ saves, Esc
  cancels; it closes once `onSave` says the edit is posted.
-->
<script lang="ts">
  import TooltipAnchor from "$lib/components/TooltipAnchor.svelte";

  let {
    id,
    label = "Edit comment",
    initial,
    busy = false,
    onSave,
    onCancel,
  }: {
    /** The textarea's id. */
    id: string;
    label?: string;
    initial: string;
    /** A write to it, or to what it sits in, is running. */
    busy?: boolean;
    /** Post the edit; resolves whether it was posted. */
    onSave: (body: string) => Promise<boolean>;
    onCancel: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally -- the edit starts from the comment once.
  let body = $state(initial);

  async function save() {
    const text = body.trim();
    if (!text || busy) return;
    if (await onSave(text)) onCancel();
  }

  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onCancel();
    } else if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      // ⌘↵ saves this edit; it must not also submit the whole review.
      event.preventDefault();
      event.stopPropagation();
      void save();
    }
  }
</script>

<label class="sr-only" for={id}>{label}</label>
<!-- svelte-ignore a11y_autofocus -->
<textarea
  {id}
  bind:value={body}
  rows="3"
  class="field w-full resize-y text-[13px]"
  autofocus
  onkeydown={keydown}
></textarea>
<div class="flex justify-end gap-1.5">
  <button type="button" class="btn btn-sm hover:preset-tonal text-[11px]" onclick={onCancel}>Cancel</button>
  <TooltipAnchor label="⌘↵" class="flex">
    <button type="button" class="btn btn-sm preset-tonal text-[11px]" disabled={busy || !body.trim()} onclick={save}>
      Save
    </button>
  </TooltipAnchor>
</div>
