<!--
  One review thread inline in a file's diff: its comments, each with the
  comment menu (and a pencil on your own), and a reply box. "Reply now"
  posts at once (⌘↵); "Add to review" holds the reply in the pending review
  until Submit.
-->
<script lang="ts" module>
  /** A thread on the PR that "Hand to agent" can send a comment to. */
  export type HandTarget = { id: string; label: string; hint?: string };
</script>

<script lang="ts">
  import { Ellipsis, LoaderCircle, Pencil } from "@lucide/svelte";
  import ActionMenu from "$lib/components/ActionMenu.svelte";
  import type { MenuEntry } from "$lib/components/actionMenu";
  import TooltipAnchor from "$lib/components/TooltipAnchor.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import type { People } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";
  import { ACTION_LABELS } from "$lib/review/actions";
  import CommentBody from "$lib/review/CommentBody.svelte";
  import CommentEditor from "$lib/review/CommentEditor.svelte";
  import type { CommentThread } from "$lib/review/review";
  import type { PrComment } from "$lib/types";

  let {
    thread,
    viewer,
    people,
    prUrl,
    busy = false,
    paused = false,
    onReplyNow,
    onAddToReview,
    onResolve,
    onUnresolve,
    onEdit,
    onDelete,
    onHandToAgent,
    onCopy,
    onOpenUrl,
    agentThreads = [],
    startHint = null,
  }: {
    thread: CommentThread;
    viewer: string;
    people?: People;
    prUrl: string;
    /** A write to this thread is running: its spinner shows and its writes wait. */
    busy?: boolean;
    /** Its writes wait for something else (the review is submitting), with no spinner. */
    paused?: boolean;
    /** Post a reply at once; resolves whether it was posted. */
    onReplyNow: (commentId: number, body: string) => Promise<boolean>;
    /** Hold a reply in the pending review. */
    onAddToReview: (body: string) => void;
    onResolve: () => void;
    /** Open a resolved thread again; without it a resolved thread offers nothing. */
    onUnresolve?: () => void;
    onEdit: (comment: PrComment, body: string) => Promise<boolean>;
    onDelete: (comment: PrComment) => void;
    /** Hand one comment to an agent: a new thread (`askOnly` asks for no
     *  edits), or the existing thread `threadId`. */
    onHandToAgent: (comment: PrComment, askOnly: boolean, threadId?: string) => void;
    onCopy: (text: string) => void;
    onOpenUrl: (url: string) => void;
    /** Threads already on the PR, offered first under Hand to agent. */
    agentThreads?: HandTarget[];
    /** Why a new thread can't start yet (the PR isn't checked out). */
    startHint?: string | null;
  } = $props();

  let reply = $state("");
  let editing = $state<number | null>(null);
  let replyBox = $state<HTMLTextAreaElement | null>(null);

  const blocked = $derived(busy || paused);
  const location = $derived(`${thread.path}:${thread.line ?? "file"}`);
  const root = $derived(thread.comments[0]);
  const commentUrl = (comment: PrComment) => `${prUrl}#discussion_r${comment.id}`;

  function entries(comment: PrComment): MenuEntry[] {
    const own = comment.author === viewer;
    return [
      { id: "quote", label: "Quote reply", shortcut: "Q" },
      {
        kind: "submenu",
        id: "agent",
        label: "Hand to agent",
        entries: [
          ...agentThreads.map((target) => ({
            id: `agent-thread:${target.id}`,
            label: target.label,
            hint: target.hint,
          })),
          ...(agentThreads.length > 0 ? ([{ kind: "separator" }] satisfies MenuEntry[]) : []),
          {
            id: "agent-new",
            label: "New thread with this comment",
            disabled: !!startHint,
            title: startHint ?? undefined,
          },
          { id: "agent-ask", label: "Ask only, no edits", disabled: !!startHint, title: startHint ?? undefined },
        ],
      },
      thread.resolved && onUnresolve
        ? { id: "unresolve", label: "Unresolve thread", disabled: blocked }
        : { id: "resolve", label: "Resolve thread", shortcut: "CmdOrCtrl+Enter", disabled: thread.resolved || blocked },
      { id: "copy-link", label: "Copy link" },
      { id: "open", label: "Open on GitHub" },
      ...(own
        ? ([
            { kind: "separator" },
            { id: "edit", label: "Edit" },
            { id: "delete", label: "Delete", danger: true },
          ] satisfies MenuEntry[])
        : []),
    ];
  }

  function select(comment: PrComment, id: string) {
    if (id.startsWith("agent-thread:")) {
      onHandToAgent(comment, false, id.slice("agent-thread:".length));
      return;
    }
    switch (id) {
      case "quote":
        reply = `${comment.body
          .split("\n")
          .map((line) => `> ${line}`)
          .join("\n")}\n\n${reply}`;
        replyBox?.focus();
        break;
      case "agent-new":
        onHandToAgent(comment, false);
        break;
      case "agent-ask":
        onHandToAgent(comment, true);
        break;
      case "resolve":
        onResolve();
        break;
      case "unresolve":
        onUnresolve?.();
        break;
      case "copy-link":
        onCopy(commentUrl(comment));
        break;
      case "open":
        onOpenUrl(commentUrl(comment));
        break;
      case "edit":
        editing = comment.id;
        break;
      case "delete":
        onDelete(comment);
        break;
    }
  }

  async function replyNow() {
    const body = reply.trim();
    if (!body || !root || blocked) return;
    if (await onReplyNow(root.id, body)) reply = "";
  }

  function addToReview() {
    const body = reply.trim();
    if (!body) return;
    onAddToReview(body);
    reply = "";
  }

  /** ⌘↵ in a box sends that box, and never the whole review too. */
  function sendKey(event: KeyboardEvent, send: () => unknown) {
    if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey) || event.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    send();
  }
</script>

<div
  role="group"
  aria-label="Thread on {location}"
  id="thread-{thread.key}"
  tabindex="-1"
  class="diff-inset overflow-hidden rounded-container border border-surface-200-800 bg-surface-100-900 text-xs outline-none focus-visible:ring-2 focus-visible:ring-primary-500"
>
  {#each thread.comments as comment (comment.id)}
    <ActionMenu
      entries={entries(comment)}
      label="Comment by {comment.author}"
      onSelect={(id) => select(comment, id)}
      buttonLabel="Comment actions"
    >
      {#snippet row({ rowProps, buttonProps })}
        <div
          {...rowProps}
          class="group/comment flex flex-col gap-1 border-surface-200-800 p-2.5 outline-none not-first:border-t focus-visible:bg-surface-200-800/40"
        >
          <div class="flex items-center gap-1.5">
            <LoginAvatar login={comment.author} person={people?.get(comment.author)} plain />
            <b class="font-medium">{comment.author}</b>
            {#if thread.resolved}
              <span class="status-badge preset-tonal-success">Resolved</span>
            {/if}
            <span class="grow"></span>
            {#if comment.author === viewer && editing !== comment.id}
              <!-- Shown on hover or focus: the menu's Edit, one click away. -->
              <TooltipButton
                type="button"
                label="Edit comment"
                class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500 opacity-0 group-hover/comment:opacity-100 group-focus-within/comment:opacity-100 focus-visible:opacity-100"
                onclick={() => (editing = comment.id)}
              >
                <Pencil size={12} aria-hidden="true" />
              </TooltipButton>
            {/if}
            <button {...buttonProps} type="button" class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500">
              <Ellipsis size={14} aria-hidden="true" />
            </button>
          </div>
          {#if editing === comment.id}
            <CommentEditor
              id="edit-{comment.id}"
              initial={comment.body}
              busy={blocked}
              onSave={(body) => onEdit(comment, body)}
              onCancel={() => (editing = null)}
            />
          {:else}
            <CommentBody class="pl-6" body={comment.body} findId="comment:{comment.id}" />
          {/if}
        </div>
      {/snippet}
    </ActionMenu>
  {/each}
  <div class="flex flex-col gap-2 border-t border-surface-200-800 px-2.5 py-2">
    <label class="sr-only" for="reply-{thread.key}">Reply</label>
    <textarea
      id="reply-{thread.key}"
      bind:this={replyBox}
      bind:value={reply}
      rows="2"
      placeholder="Reply…"
      class="field w-full resize-none text-[13px]"
      onkeydown={(event) => sendKey(event, replyNow)}
    ></textarea>
    <div class="flex flex-wrap items-center gap-1.5">
      {#if !thread.resolved}
        <button type="button" class="btn btn-sm hover:preset-tonal text-[11px]" disabled={blocked} onclick={onResolve}>
          Resolve
        </button>
      {:else if onUnresolve}
        <button
          type="button"
          class="btn btn-sm hover:preset-tonal text-[11px]"
          disabled={blocked}
          onclick={onUnresolve}
        >
          Unresolve
        </button>
      {/if}
      {#if busy}
        <span role="status" class="inline-flex items-center gap-1 text-surface-500">
          <LoaderCircle size={12} class="animate-spin" aria-hidden="true" />Saving…
        </span>
      {/if}
      <span class="grow"></span>
      <TooltipAnchor label="⌘↵" class="flex">
        <button
          type="button"
          class="btn btn-sm hover:preset-tonal text-[11px]"
          disabled={blocked || !reply.trim()}
          onclick={replyNow}
        >
          Reply now
        </button>
      </TooltipAnchor>
      <button type="button" class="btn btn-sm preset-tonal text-[11px]" disabled={!reply.trim()} onclick={addToReview}>
        {ACTION_LABELS.addToReview}
      </button>
    </div>
  </div>
</div>
