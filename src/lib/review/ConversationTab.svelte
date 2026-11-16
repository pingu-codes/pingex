<!--
  The review page's Conversation tab: the PR's description, its comments,
  reviews and threads in order, and its commits. `threadCard` is the page's
  thread card, the same one the Files tab shows. Your own comments and
  review summaries carry a pencil to edit them in place; your comments also
  a bin to delete them.
-->
<script lang="ts">
  import { Pencil, Trash2 } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import type { People } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";
  import CommentBody from "$lib/review/CommentBody.svelte";
  import CommentEditor from "$lib/review/CommentEditor.svelte";
  import { type CommentThread, type conversationTimeline, reviewVerb } from "$lib/review/review";
  import ThreadContext from "$lib/review/ThreadContext.svelte";
  import type { PrComment, PrDetail, PrReview } from "$lib/types";

  let {
    pr,
    conversation,
    people,
    viewer = "",
    onJump,
    threadCard,
    isBusy = () => false,
    onEditComment,
    onDeleteComment,
    onEditReview,
  }: {
    pr: PrDetail;
    conversation: ReturnType<typeof conversationTimeline>;
    people: People;
    /** Who is reviewing: their own comments and reviews can be edited. */
    viewer?: string;
    /** Go to a thread on the Files tab. */
    onJump: (thread: CommentThread) => void;
    threadCard: Snippet<[CommentThread]>;
    /** A write is running under this key (`comment:<id>`, `review:<id>`). */
    isBusy?: (key: string) => boolean;
    /** Edit a conversation comment; resolves whether it was posted. */
    onEditComment?: (comment: PrComment, body: string) => Promise<boolean>;
    /** Delete a conversation comment, after asking. */
    onDeleteComment?: (comment: PrComment) => void;
    /** Edit a submitted review's summary; resolves whether it was posted. */
    onEditReview?: (review: PrReview, body: string) => Promise<boolean>;
  } = $props();

  /** The comment (`comment:<id>`) or review (`review:<id>`) being edited. */
  let editing = $state<string | null>(null);

  // A comment without a REST id (0) can't be addressed to edit.
  const ownComment = (comment: PrComment) => !!viewer && comment.author === viewer && comment.id !== 0;
  const ownReview = (review: PrReview) => !!onEditReview && !!viewer && review.author === viewer;
  /** A card's own actions, shown while it is pointed at or focused. */
  const CARD_ACTION =
    "btn-icon btn-icon-sm hover:preset-tonal -my-1 text-surface-500 opacity-0 group-hover/card:opacity-100 group-focus-within/card:opacity-100 focus-visible:opacity-100";
</script>

{#snippet editButton(key: string, label: string)}
  <TooltipButton type="button" {label} class={CARD_ACTION} onclick={() => (editing = key)}>
    <Pencil size={12} aria-hidden="true" />
  </TooltipButton>
{/snippet}

{#snippet conversationThread(found: CommentThread)}
  <!-- Away from the diff, a thread shows where it is and the lines it is about. -->
  <div class="flex flex-col gap-1">
    <ThreadContext thread={found} {onJump} />
    {@render threadCard(found)}
  </div>
{/snippet}

<div class="flex max-w-3xl flex-col gap-3">
  {#if pr.body.trim()}
    <CommentBody class="panel-card p-3" body={pr.body} />
  {/if}
  {#each conversation as entry (entry.key)}
    {#if entry.kind === "comment"}
      {@const comment = entry.comment}
      {@const key = `comment:${comment.id}`}
      <div class="group/card panel-card flex flex-col gap-1 p-2.5">
        <div class="flex items-center gap-1.5">
          <LoginAvatar login={comment.author} person={people.get(comment.author)} />
          <b class="font-medium">{comment.author}</b>
          <span class="text-surface-500">{new Date(comment.createdAt).toLocaleString()}</span>
          <span class="grow"></span>
          {#if ownComment(comment) && editing !== key}
            {#if onEditComment}
              {@render editButton(key, "Edit comment")}
            {/if}
            {#if onDeleteComment}
              <TooltipButton
                type="button"
                label="Delete comment"
                class={CARD_ACTION}
                disabled={isBusy(key)}
                onclick={() => onDeleteComment(comment)}
              >
                <Trash2 size={12} aria-hidden="true" />
              </TooltipButton>
            {/if}
          {/if}
        </div>
        {#if editing === key && onEditComment}
          <CommentEditor
            id="edit-{key}"
            initial={comment.body}
            busy={isBusy(key)}
            onSave={(body) => onEditComment(comment, body)}
            onCancel={() => (editing = null)}
          />
        {:else}
          <CommentBody class="pl-6" body={comment.body} />
        {/if}
      </div>
    {:else if entry.kind === "review"}
      {@const review = entry.review}
      {@const key = `review:${review.id}`}
      <div class="group/card panel-card flex flex-col gap-2 p-2.5">
        <div class="flex items-center gap-1.5">
          <LoginAvatar login={review.author} person={people.get(review.author)} />
          <b class="font-medium">{review.author}</b>
          {#if review.state === "APPROVED"}
            <span class="status-badge preset-tonal-success">{reviewVerb(review.state)}</span>
          {:else if review.state === "CHANGES_REQUESTED"}
            <span class="status-badge preset-tonal-warning">{reviewVerb(review.state)}</span>
          {:else}
            <span class="text-surface-500">{reviewVerb(review.state)}</span>
          {/if}
          <span class="text-surface-500">{new Date(review.submittedAt).toLocaleString()}</span>
          <span class="grow"></span>
          {#if ownReview(review) && editing !== key}
            {@render editButton(key, review.body.trim() ? "Edit review summary" : "Add a review summary")}
          {/if}
        </div>
        {#if editing === key && onEditReview}
          <CommentEditor
            id="edit-{key}"
            label="Review summary"
            initial={review.body}
            busy={isBusy(key)}
            onSave={(body) => onEditReview(review, body)}
            onCancel={() => (editing = null)}
          />
        {:else if review.body.trim()}
          <CommentBody class="pl-6" body={review.body} />
        {/if}
        {#each entry.threads as found (found.key)}
          {@render conversationThread(found)}
        {/each}
      </div>
    {:else}
      {@render conversationThread(entry.thread)}
    {/if}
  {:else}
    <p class="empty-state">No conversation yet.</p>
  {/each}
  {#if pr.commits.length > 0}
    <div class="eyebrow mt-2">Commits</div>
    <div class="panel-card flex flex-col p-1.5">
      {#each pr.commits as commit (commit.oid)}
        <div class="flex min-w-0 items-center gap-2 px-2 py-1.5 text-xs">
          <span class="shrink-0 font-mono text-[11px] text-surface-500">{commit.shortOid}</span>
          <span class="min-w-0 truncate" title={commit.headline}>{commit.headline}</span>
        </div>
      {/each}
    </div>
  {/if}
</div>
