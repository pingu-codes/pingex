<!--
  The review page for one PR: every changed file on one scrolling page, each
  collapsible and marked viewed (per profile, by blob id); a file tree with
  comment counts; inline review threads; line and range comments and
  suggestions; and the pending review, submitted once as one GitHub review.

  Slots for agent reviews: `findingCounts` (per path) shows the Agent
  findings filter and the finding counts, `lineAnnotations` renders under
  each diff line (finding cards) and `annotatedLines` says which lines it
  fills, `agentReview` goes in the Your review
  panel, and Findings join the review through `PendingReviewStore.add`.

  What is read when, and in which order, is the PR under review's
  (`prUnderReview.svelte.ts`); reading its files (the current file, folds,
  selected lines, keys, keeping the reader's place) is `diffReading.svelte.ts`'s.
  The page lays them out.
-->
<script lang="ts">
  import { AlertTriangle, ArrowUp, ChevronLeft, PanelRightOpen, X } from "@lucide/svelte";
  import { type Snippet, tick, untrack } from "svelte";
  import { openDialog } from "$lib/app/dialogs.svelte";
  import type { PrMove } from "$lib/app/navigation.svelte";
  import type { MenuEntry } from "$lib/components/actionMenu";
  import ConfirmDialog from "$lib/components/ConfirmDialog.svelte";
  import LoadError from "$lib/components/LoadError.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import { peopleByLogin } from "$lib/inbox/inbox";
  import ChecksTab from "$lib/review/ChecksTab.svelte";
  import CommentNavigator from "$lib/review/CommentNavigator.svelte";
  import ConversationTab from "$lib/review/ConversationTab.svelte";
  import { type CommentStop, commentStops, lineInDiff, stepStop } from "$lib/review/commentNavigator";
  import { DiffReading, type PageKeys } from "$lib/review/diffReading.svelte";
  import FileDiff, { type LineSlot } from "$lib/review/FileDiff.svelte";
  import FileRail from "$lib/review/FileRail.svelte";
  import FindBar from "$lib/review/FindBar.svelte";
  import type { PendingReviewStore } from "$lib/review/pendingReview.svelte";
  import { PrManagement } from "$lib/review/prManagement.svelte";
  import { CHECK_OUT_FIRST } from "$lib/review/prOnDisk";
  import { PrUnderReview } from "$lib/review/prUnderReview.svelte";
  import ReviewHeader from "$lib/review/ReviewHeader.svelte";
  import ReviewThread, { type HandTarget } from "$lib/review/ReviewThread.svelte";
  import { type CommentThread, commentThreads, conversationTimeline } from "$lib/review/review";
  import { type FindMatch, type FindText, type FindUnit, fileFindUnits, PATH_UNIT } from "$lib/review/reviewFind";
  import {
    type AskAgentRequest,
    type DiffSide,
    entryLabel,
    entryLocation,
    type FileCounts,
    fileCounts,
    groupBy,
    prPlace,
    queueNeighbour,
    type ReviewFilter,
    rangeAnchor,
    rangeText,
    reuseUnchanged,
    sameFields,
    sameItems,
    sameThreads,
    threadShown,
    upNext,
  } from "$lib/review/reviewPage";
  import { loadReviewCollapsed, saveReviewCollapsed } from "$lib/review/reviewPrefs";
  import WholeFileDialog from "$lib/review/WholeFileDialog.svelte";
  import WorktreeBadge from "$lib/review/WorktreeBadge.svelte";
  import YourReview from "$lib/review/YourReview.svelte";
  import { commands } from "$lib/services/homeRouting";
  import { prefetch, query } from "$lib/services/queryCache.svelte";
  import { baseInput, driftLabel } from "$lib/stack/stack";
  import { toaster } from "$lib/toaster";
  import type {
    CheckLog,
    GitHubPerson,
    Inbox,
    PendingEntry,
    PrCheckout,
    PrComment,
    PrDetail,
    PrFile,
    PrReview,
  } from "$lib/types";
  import { submitState } from "$lib/utils/actionState.svelte";
  import { shortSha } from "$lib/utils/format";
  import { basename } from "$lib/utils/path";

  let {
    repoDir,
    number,
    onBack,
    backLabel = "Pull requests",
    inbox = null,
    onOpenPr,
    onAskAgent,
    onRunLocally,
    headerActions,
    checkout = null,
    checkoutKnown = false,
    findingCounts,
    lineAnnotations,
    annotatedLines,
    annotationText,
    agentReview,
    threadsTab,
    pending,
    prThreads = [],
  }: {
    repoDir: string;
    number: number;
    /** The breadcrumb's way back; without it (inside the Stack page, which
     *  has its own) there is no breadcrumb. */
    onBack?: () => void;
    /** Names where `onBack` leads. */
    backLabel?: string;
    /** The repository's last inbox sync: the viewer, Up next and j/k. */
    inbox?: Inbox | null;
    onOpenPr?: (number: number, move?: PrMove) => void;
    onAskAgent?: (request: AskAgentRequest) => void;
    /** Run locally or Open in editor, in the PR's worktree. Without it, or
     *  until the PR is checked out, both are unavailable. */
    onRunLocally?: (detail: PrDetail, action: "runLocally" | "openInEditor") => void;
    /** More of the header's actions, beside Run locally. */
    headerActions?: Snippet;
    /** Where the PR is on disk, for the header's badge and what needs it. */
    checkout?: PrCheckout | null;
    /** `checkout` has been read: `null` then means no worktree. */
    checkoutKnown?: boolean;
    /** Agent Findings per path; shows the Agent findings filter. */
    findingCounts?: Record<string, number>;
    lineAnnotations?: Snippet<[LineSlot]>;
    /** Per path, the lines (`side:line`) `lineAnnotations` fills. */
    annotatedLines?: ReadonlyMap<string, ReadonlySet<string>>;
    /** The text `lineAnnotations` shows at a line, for Cmd+F. */
    annotationText?: (slot: LineSlot) => FindText[];
    agentReview?: Snippet;
    /** The Threads tab: the threads started on this PR. */
    threadsTab?: Snippet;
    /** The pending review, which the caller adds to as well (agent Findings). */
    pending: PendingReviewStore;
    /** Threads already on this PR: "Hand to agent" offers them. */
    prThreads?: HandTarget[];
  } = $props();

  /** Why what works in the PR's worktree is unavailable: it isn't checked out. */
  const checkoutHint = $derived(checkoutKnown && !checkout ? CHECK_OUT_FIRST : null);

  const NO_THREADS: CommentThread[] = [];
  const NO_PENDING: PendingEntry[] = [];
  const NO_COUNTS: FileCounts = { comments: 0, unresolved: 0, findings: 0 };

  /** A changed file's whole text at the head, for expanding unchanged lines. */
  async function headText(path: string): Promise<string | null> {
    const sha = detail?.headSha;
    if (!sha) return null;
    const contents = await commands.reviewFile(repoDir, sha, path);
    return contents.truncated ? null : contents.text;
  }
  // svelte-ignore state_referenced_locally -- the page is keyed by PR.
  const review = new PrUnderReview({ repoDir, number, pending, viewer: () => viewer });
  const { viewed } = review.files;
  // svelte-ignore state_referenced_locally -- likewise.
  const manage = new PrManagement({ review, people: () => people });
  const detail = $derived(review.detail);
  // How far GitHub's head is behind GitHub's base tip, for the header badge.
  const behindQuery = query("reviewPrsBehind", () =>
    detail
      ? [
          repoDir,
          [baseInput({ number, headSha: detail.headSha, baseRef: detail.summary.baseRef, baseSha: detail.baseSha })],
        ]
      : null,
  );
  const drift = $derived(
    detail ? driftLabel({ number, baseRef: detail.summary.baseRef }, behindQuery.value?.[0]?.behind, inbox) : null,
  );
  // svelte-ignore state_referenced_locally -- the page is keyed by PR.
  const left = prPlace(repoDir, number);
  /** Where to land: the scroll position recorded as the page loads may be clamped. */
  const landAt = left.scrollTop;
  let tab = $state(left.tab);
  let filter = $state(left.filter);
  let collapsedDirs = $state(left.collapsedDirs);
  $effect(() => {
    left.tab = tab;
    left.filter = filter;
    left.collapsedDirs = collapsedDirs;
  });
  let helpOpen = $state(false);
  /** Below the rail's width the Your review panel is an overlay, shown on demand. */
  let reviewOpen = $state(false);
  /** Below its width the file tree is an overlay too. */
  let filesOpen = $state(false);
  /** At the rail's width, the Your review panel folded to a thin strip. The
   *  page remounts per PR, so the choice is stored to carry between them. */
  let reviewCollapsed = $state(loadReviewCollapsed());
  let scroller = $state<HTMLElement>();
  /** The topbar has scrolled fully out of the page. */
  let topbarHidden = $state(false);
  let topbarHeight = $state(0);
  const changes = $derived(review.changes);
  const since = $derived(review.since);
  let checkLogs = $state<CheckLog[] | null>(null);
  /** Reading check logs: the PR's own reads and writes are `review`'s. */
  const logs = submitState();
  const busy = $derived(review.busy || logs.busy);
  const failure = $derived(review.error ?? logs.error);
  /** The comment last jumped to: the Comments view marks it, and n and m walk on from it. */
  let lastStop = $state<string | null>(null);

  const viewer = $derived(inbox?.viewer ?? "");
  const queue = $derived(upNext(inbox, number));
  const people = $derived(inbox ? peopleByLogin(inbox) : new Map<string, GitHubPerson>());
  const files = $derived<PrFile[]>(review.shownFiles);
  // Viewed marks are GitHub's; a note on lines joins the pending review.
  const reading = new DiffReading({
    files: () => files,
    folds: review.files.collapsed,
    viewed: { has: (path) => viewed.has(path), set: (targets, value) => review.setViewed(targets, value) },
    addEntry(range, body, replacement) {
      const add = () => {
        const anchor = rangeAnchor(range);
        if (replacement !== null) pending.add({ kind: "suggestion", anchor, body, replacement });
        else pending.add({ kind: "comment", anchor, body });
        return true;
      };
      const ready = readyToAdd();
      return ready === true ? add() : ready.then((confirmed) => confirmed && add());
    },
    showFiles: () => (tab = "files"),
  });
  const threads = $derived(commentThreads(detail?.comments ?? []));
  const shownThreads = $derived(threads.filter((thread) => threadShown(thread, filter)));
  // Shares `threads` with the Files tab, so a reply or resolve shows in both.
  const conversation = $derived(conversationTimeline(detail?.comments ?? [], detail?.reviews ?? [], threads));
  // Per path, keeping a path's array or counts when they did not change, so a
  // comment or pending entry re-renders only its own file's rows.
  let lastThreads = new Map<string, CommentThread[]>();
  const threadsByPath = $derived.by(
    () =>
      (lastThreads = reuseUnchanged(
        lastThreads,
        groupBy(shownThreads, (thread) => thread.path),
        sameThreads,
      )),
  );
  let lastPending = new Map<string, PendingEntry[]>();
  const pendingByPath = $derived.by(() => {
    // With finding cards in the diff, an added Finding shows on its card.
    const inline = pending.entries.filter((entry) => !(lineAnnotations && entry.kind === "acceptedFinding"));
    lastPending = reuseUnchanged(
      lastPending,
      groupBy(inline, (entry) => entryLocation(entry).path),
      sameItems,
    );
    return lastPending;
  });
  let lastCounts = new Map<string, FileCounts>();
  const countsByPath = $derived.by(() => {
    const own = groupBy(threads, (thread) => thread.path);
    const next = new Map(
      files.map((file) => [
        file.path,
        fileCounts(own.get(file.path) ?? [], file.path, findingCounts?.[file.path] ?? 0),
      ]),
    );
    lastCounts = reuseUnchanged(lastCounts, next, sameFields);
    return lastCounts;
  });
  const viewedCount = $derived(files.filter((file) => viewed.has(file.path)).length);
  const unresolvedCount = $derived(threads.filter((thread) => !thread.resolved).length);
  /** Every thread and pending entry in page order: the rail's Comments view, n and m. */
  const stops = $derived(
    commentStops(
      threads,
      pending.entries,
      files.map((file) => file.path),
      viewer,
    ),
  );
  const pendingCounts = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const entry of pending.entries) {
      const path = entryLocation(entry).path;
      counts.set(path, (counts.get(path) ?? 0) + 1);
    }
    return counts;
  });

  let opened = false;
  // Each time the detail lands; the first time, back to where the page was left.
  $effect(() => {
    const next = detail;
    if (!next) return;
    untrack(() => {
      if (opened) return;
      opened = true;
      if (!review.opensOnSince) land();
      prefetchNext();
    });
  });
  // The pending review's cards and the folds change the page's height.
  $effect(() => {
    if (review.ready && !review.opensOnSince) untrack(land);
  });

  /** The ? key opens the shortcuts wherever the page is scrolled: under their
   *  button, or at the page's corner once the topbar has gone. */
  function shortcutsAnchor(
    button: { getBoundingClientRect(): { x: number; y: number; width: number; height: number } } | null,
  ) {
    if (button && !topbarHidden) return button.getBoundingClientRect();
    const page = scroller?.getBoundingClientRect();
    return page ? { x: page.right - 20, y: page.top + 2, width: 0, height: 0 } : null;
  }

  /** Back to where the page was left. */
  function land() {
    if (scroller && landAt > 0) scroller.scrollTop = landAt;
  }

  /** Warm the next PR in the queue, so j/k opens it at once. Only one: each
   *  read is several GitHub calls. */
  function prefetchNext() {
    const next = queueNeighbour(queue, number, 1);
    if (next) prefetch("reviewPrDetail", repoDir, next.number);
  }

  // --- scrolling and the Your review panel ---------------------------------

  /** From the scroll event and a height kept by a ResizeObserver, so nothing
   *  forces layout. Not a second IntersectionObserver on this scroller: in
   *  WebKit that splits `nearViewport`'s row swap across frames, a layout lands
   *  on the half-swapped page, and the scroll position clamps upward. */
  function onPageScroll() {
    if (!scroller) return;
    topbarHidden = topbarHeight > 0 && scroller.scrollTop >= topbarHeight;
    // "Changes since" is a different, shorter page and doesn't come back.
    if (changes === "all") left.scrollTop = scroller.scrollTop;
  }

  // Another tab's page leaves no files to measure: measure again on coming back.
  $effect(() => {
    void tab;
    reading.measure();
  });

  /** At once, not smoothly: a smooth scroll would mount every file it passes. */
  function scrollToTop() {
    if (scroller) scroller.scrollTop = 0;
  }

  function setReviewCollapsed(value: boolean) {
    reviewCollapsed = value;
    reviewOpen = false;
    saveReviewCollapsed(value);
  }

  // --- files ---------------------------------------------------------------

  // Every file's menu is one of two, so marking one file viewed rebuilds none.
  const fileMenus = $derived({ viewed: fileMenu(true), unviewed: fileMenu(false) });

  function fileMenu(isViewed: boolean): MenuEntry[] {
    return [
      {
        id: "ask",
        label: "Ask agent about this file",
        disabled: !onAskAgent || !!checkoutHint,
        title: checkoutHint ?? undefined,
      },
      { kind: "separator" },
      { id: "viewed", label: isViewed ? "Mark not viewed" : "Mark viewed", shortcut: "V" },
      { id: "above", label: "Mark this and above viewed", shortcut: "Shift+V" },
      { id: "others", label: "Collapse all others", hint: "⌥click" },
      { kind: "separator" },
      { id: "whole", label: "View whole file" },
      {
        id: "editor",
        label: "Open in editor",
        shortcut: "CmdOrCtrl+E",
        disabled: !onRunLocally || !!checkoutHint,
        title: checkoutHint ?? undefined,
      },
      { id: "copy", label: "Copy path" },
    ];
  }

  function onFileMenu(file: PrFile, id: string) {
    reading.hold(file.path);
    const index = files.indexOf(file);
    switch (id) {
      case "ask":
        askAgent({ path: file.path, side: null, startLine: null, line: null, text: file.patch, askOnly: false });
        break;
      case "viewed":
        reading.setViewed([file], !viewed.has(file.path));
        break;
      case "above":
        reading.setViewed(files.slice(0, index + 1), true);
        break;
      case "others":
        reading.toggle(file.path, true);
        break;
      case "whole":
        if (detail) {
          void openDialog(WholeFileDialog, {
            review,
            path: file.path,
            headSha: detail.headSha,
            commits: detail.commits,
          });
        }
        break;
      case "editor":
        if (detail) onRunLocally?.(detail, "openInEditor");
        break;
      case "copy":
        void commands.copyText(file.path);
        break;
    }
  }

  // --- lines and the pending review ----------------------------------------

  /** Whether a new entry on a line can join the pending review. The line is
   *  on the head the page shows: a review left on an older head moves up to
   *  it first, or the reviewer says to mix them. The caller's agent Findings
   *  ask too. */
  export function readyToAdd(): true | Promise<boolean> {
    return !review.stale || review.moveToHead() ? true : confirmMixedHeads();
  }

  /** A new comment on a review that can't move to the PR's head: it would
   *  post against the older commit too, where its line may differ. */
  async function confirmMixedHeads(): Promise<boolean> {
    const blockers = review.staleBlockers;
    const confirmed = await openDialog(ConfirmDialog, {
      title: "Add to a review on an older commit?",
      body: [
        `Your pending review is on ${shortSha(pending.headSha)}, and the PR has new commits. It can't move to the latest commit: the comments below are on lines that are not in its diff.`,
        "This comment would post against the older commit too, where its line may hold something else.",
      ],
      detail: blockers.map(entryLabel),
      confirmLabel: "Add anyway",
      tone: "warning" as const,
    });
    return confirmed === true;
  }

  function askAgent(request: Omit<AskAgentRequest, "number" | "title">) {
    onAskAgent?.({ ...request, number, title: detail?.summary.title ?? "" });
  }

  function askAboutSelection(file: PrFile) {
    const selection = reading.selection;
    if (!selection) return;
    askAgent({
      path: selection.path,
      side: selection.side,
      startLine: selection.start,
      line: selection.end,
      text: rangeText(file, selection),
      askOnly: false,
    });
  }

  // --- threads -------------------------------------------------------------

  /** What a write to one thread runs under, so only that thread shows it. */
  const threadKey = (thread: CommentThread) => `thread:${thread.key}`;

  async function replyNow(thread: CommentThread, commentId: number, body: string): Promise<boolean> {
    return review.write(() => commands.reviewReply(repoDir, number, commentId, body), threadKey(thread));
  }

  function holdReply(thread: (typeof threads)[number], body: string) {
    const root = thread.comments[0];
    if (!root) return;
    pending.add({
      kind: "reply",
      threadId: thread.key,
      commentId: root.id,
      path: thread.path,
      line: thread.line,
      body,
    });
  }

  async function resolve(thread: CommentThread) {
    await review.setThreadResolved(thread.key, true, threadKey(thread));
  }

  async function unresolve(thread: CommentThread) {
    await review.setThreadResolved(thread.key, false, threadKey(thread));
  }

  async function editReviewBody(target: PrReview, body: string): Promise<boolean> {
    return review.write(() => commands.reviewEditReviewBody(repoDir, target.id, body), `review:${target.id}`);
  }

  /** A conversation comment's writes; a thread's comments write under its `threadKey`. */
  const commentKey = (comment: PrComment) => `comment:${comment.id}`;

  async function editComment(comment: PrComment, body: string, key = commentKey(comment)): Promise<boolean> {
    return review.write(
      () =>
        commands.reviewEditComment(repoDir, { kind: comment.path ? "review" : "conversation", id: comment.id }, body),
      key,
    );
  }

  async function deleteComment(comment: PrComment, key = commentKey(comment)) {
    const confirmed = await openDialog(ConfirmDialog, {
      title: "Delete this comment?",
      body: "It is removed from the pull request on GitHub.",
      confirmLabel: "Delete",
    });
    if (!confirmed) return;
    await review.write(
      () => commands.reviewDeleteComment(repoDir, { kind: comment.path ? "review" : "conversation", id: comment.id }),
      key,
    );
  }

  // --- the PR itself -------------------------------------------------------

  /** Put the sticky failure away once read. */
  function dismissFailure() {
    review.dismissError();
    logs.error = null;
  }

  async function loadCheckLogs() {
    await logs.run(async () => {
      checkLogs = await commands.reviewCheckLogs(repoDir, number);
    });
  }

  // --- find on this tab -----------------------------------------------------

  let findOpen = $state(false);
  let findQuery = $state("");
  let findBar = $state<FindBar>();
  /** The row Cmd+F's current match is in, kept mounted. */
  let findRow = $state<{ path: string; row: string } | null>(null);
  /** Where focus goes back to when the bar closes. */
  let findReturnFocus: Element | null = null;

  /** What the bar searches. Files lists its text, including rows that aren't
   *  mounted; the other tabs are all in the DOM, so `null` has it read that. */
  const findUnits = $derived.by<FindUnit[] | null>(() => {
    if (tab === "threads") return [];
    if (tab !== "files") return null;
    return files.flatMap((file) => {
      const lines = annotatedLines?.get(file.path);
      return fileFindUnits(
        file,
        threadsByPath.get(file.path) ?? NO_THREADS,
        pendingByPath.get(file.path) ?? NO_PENDING,
        annotationText &&
          ((side, line) => (lines?.has(`${side}:${line}`) ? annotationText({ path: file.path, side, line }) : [])),
      );
    });
  });

  function openFind() {
    const selected = window.getSelection()?.toString() ?? "";
    if (selected && selected.length <= 200 && !selected.includes("\n")) findQuery = selected;
    helpOpen = false;
    if (findOpen) {
      findBar?.focus();
      return;
    }
    findReturnFocus = document.activeElement;
    findOpen = true;
  }

  function closeFind() {
    findOpen = false;
    findRow = null;
    if (findReturnFocus instanceof HTMLElement && findReturnFocus.isConnected) findReturnFocus.focus();
    findReturnFocus = null;
  }

  /** Reaching a match opens its file, without touching its viewed mark. A match
   *  on the path shows in the header, so that one needn't. */
  function revealFindMatch(match: FindMatch) {
    const { path, id, row } = match.unit;
    if (!path) return;
    reading.hold(path, { open: id !== PATH_UNIT });
    findRow = row ? { path, row } : null;
  }

  // --- jumping to a comment ------------------------------------------------

  /** Room kept above a card a jump lands on: the sticky failure note covers the view's top. */
  const JUMP_MARGIN = 56;

  function jumpToStop(stop: CommentStop): Promise<void> {
    return stop.target.kind === "thread" ? jumpToThread(stop.target.thread) : jumpToEntry(stop.target.entry);
  }

  /** Go to a review thread on the Files tab: its file opened, the thread in
   *  view, focused and flashed. One whose lines left the diff shows under its
   *  file, and the page says so. */
  async function jumpToThread(thread: CommentThread) {
    lastStop = `thread:${thread.key}`;
    if (!threadShown(thread, filter)) filter = "all";
    const file = files.find((candidate) => candidate.path === thread.path);
    const offDiff = !!file && !lineInDiff(file, (thread.side as DiffSide | null) ?? "RIGHT", thread.line);
    const landed = await reveal(thread.path, [`thread-${thread.key}`]);
    if (landed && offDiff) {
      toaster.info({
        title: "Outdated thread",
        description: `Its lines are no longer in the diff of ${basename(thread.path)}, so it shows under the file.`,
      });
    }
  }

  /** Go to a pending entry's card, as `jumpToThread` does. A held reply's
   *  card sits under its thread's line; without one, the thread. */
  async function jumpToEntry(entry: PendingEntry) {
    lastStop = `pending:${entry.id}`;
    const at = entryLocation(entry);
    const ids = [`pending-${entry.id}`];
    if (entry.kind === "reply") {
      ids.push(`thread-${entry.threadId}`);
      const thread = threads.find((candidate) => candidate.key === entry.threadId);
      if (thread && !threadShown(thread, filter)) filter = "all";
    }
    await reveal(at.path, ids, at.line === null ? null : { side: at.side, line: at.line });
  }

  /** Open `path` on the Files tab and bring the first of the cards `ids` that
   *  is drawn into view, or else the diff line `line`. Whether it got there;
   *  when it didn't, the page says why. */
  async function reveal(path: string, ids: string[], line: { side: DiffSide; line: number } | null = null) {
    if (!files.some((file) => file.path === path)) {
      toaster.info({
        title: "Not on this page",
        description:
          changes === "since"
            ? `${path} has no changes since your review. Show all changes to reach it.`
            : `${path} is not among the files shown.`,
      });
      return false;
    }
    // Opens the file, drawing its rows: a file's chunks with cards render at once.
    reading.jumpTo(path);
    await tick();
    const within = scroller?.querySelector<HTMLElement>(`[data-file="${CSS.escape(path)}"]`);
    const card = ids.map((id) => within?.querySelector<HTMLElement>(`#${CSS.escape(id)}`)).find(Boolean);
    const target =
      card ??
      (line ? within?.querySelector<HTMLElement>(`.ln[data-side="${line.side}"][data-line="${line.line}"]`) : null);
    if (!target) {
      toaster.info({ title: "Not in the diff", description: `That comment isn't on the diff of ${basename(path)}.` });
      return false;
    }
    scrollToCard(target);
    target.focus({ preventScroll: true });
    flash(target);
    reading.hold(path);
    return true;
  }

  /** Centred when it fits, else its top just under the top of the view. By
   *  hand: `scrollIntoView` would also move the page around the scroller. */
  function scrollToCard(target: HTMLElement) {
    if (!scroller) return;
    const view = scroller.getBoundingClientRect();
    const box = target.getBoundingClientRect();
    scroller.scrollTop += box.top - view.top - Math.max(JUMP_MARGIN, (view.height - box.height) / 2);
  }

  /** A ring that fades, so the eye finds the card; held still, then gone, with reduced motion. */
  function flash(target: HTMLElement) {
    const still = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
    target.animate?.([{ boxShadow: "0 0 0 3px var(--color-primary-500)" }, { boxShadow: "0 0 0 3px transparent" }], {
      duration: 1500,
      easing: still ? "step-end" : "ease-out",
    });
  }

  // --- the keyboard --------------------------------------------------------

  /** Walk the unresolved threads, or every comment the filter shows and the
   *  pending entries, from the one last jumped to, in page order. */
  function stepComments(step: 1 | -1, unresolvedOnly: boolean) {
    const onPage = new Set(files.map((file) => file.path));
    const walk = stops.filter(
      (stop) =>
        onPage.has(stop.path) &&
        (unresolvedOnly
          ? stop.state === "unresolved"
          : stop.target.kind === "pending" || threadShown(stop.target.thread, filter)),
    );
    const next = stepStop(walk, stops, lastStop, step);
    if (next) void jumpToStop(next);
  }

  // The keys reading the files doesn't take.
  const pageKeys: PageKeys = {
    nextPr: () => walkQueue(1),
    previousPr: () => walkQueue(-1),
    nextUnresolved: () => stepComments(1, true),
    previousUnresolved: () => stepComments(-1, true),
    nextComment: () => stepComments(1, false),
    previousComment: () => stepComments(-1, false),
    submit: () => void review.submit(),
    find: openFind,
    findNext: () => findBar?.next(),
    findPrevious: () => findBar?.previous(),
    help: () => (helpOpen = !helpOpen),
  };

  function walkQueue(step: 1 | -1) {
    const next = queueNeighbour(queue, number, step);
    if (next) onOpenPr?.(next.number, "walk");
  }

  const TABS = $derived([
    { value: "conversation" as const, label: `Conversation ${conversation.length}` },
    { value: "files" as const, label: `Files ${detail?.files.length ?? 0}` },
    { value: "checks" as const, label: "Checks" },
    { value: "threads" as const, label: "Threads" },
  ]);
  const FILTERS = $derived<{ value: ReviewFilter; label: string }[]>([
    { value: "all", label: "All comments" },
    { value: "unresolved", label: `Unresolved ${unresolvedCount}` },
    ...(findingCounts ? [{ value: "findings" as const, label: "Agent findings" }] : []),
  ]);
</script>

<svelte:window onkeydown={(event) => reading.onKeydown(event, pageKeys)} />

<!-- A size container: the page lays out by its own width, so it also fits beside the Stack page's
     tree, and the sticky rails measure the page's height (100cqh). -->
<div class="relative h-full min-h-0 text-xs [container:review/size]">
  <!-- One scroller for the topbar and the panes, so the topbar scrolls away with the code. -->
  <div
    bind:this={scroller}
    {@attach reading.attach}
    data-diff-pane
    onscroll={onPageScroll}
    class="flex h-full flex-col overflow-x-hidden overflow-y-auto"
  >
    <ReviewHeader
      bind:height={topbarHeight}
      bind:helpOpen
      {onBack}
      {backLabel}
      repoName={basename(repoDir)}
      {detail}
      {number}
      {people}
      {drift}
      prMenu={manage.entries}
      onPrMenu={(id) => void manage.run(id)}
      {tab}
      tabs={TABS}
      onTabChange={(value) => {
        tab = value;
        scrollToTop();
      }}
      {filter}
      filters={FILTERS}
      onFilterChange={(value) => (filter = value)}
      {changes}
      onShowChanges={(value) => review.showChanges(value)}
      {viewedCount}
      fileCount={files.length}
      onExpandAll={() => reading.foldAll(false)}
      onCollapseAll={() => reading.foldAll(true)}
      {reviewOpen}
      onToggleReview={() => (reviewOpen = !reviewOpen)}
      {filesOpen}
      onToggleFiles={() => (filesOpen = !filesOpen)}
      pendingCount={pending.entries.length}
      {shortcutsAnchor}
    >
      {#snippet actions()}
        <WorktreeBadge variant="chip" {checkout} known={checkoutKnown} />
        {@render headerActions?.()}
        <button
          type="button"
          class="btn btn-sm hover:preset-tonal text-xs"
          title={checkoutHint ?? "Run locally"}
          disabled={!onRunLocally || !!checkoutHint}
          onclick={() => detail && onRunLocally?.(detail, "runLocally")}
        >
          Run locally
        </button>
      {/snippet}
    </ReviewHeader>

    {#if failure}
      <!-- Sticky: a failed write must show even with the topbar scrolled away. -->
      <div class="sticky top-0 z-20 shrink-0 bg-surface-50-950 px-5 pt-2">
        <div role="alert" class="error-note flex items-start gap-2 rounded-md">
          <span class="min-w-0 grow break-words">{failure}</span>
          <TooltipButton
            type="button"
            label="Dismiss"
            class="btn-icon btn-icon-sm hover:preset-tonal -m-1 shrink-0"
            onclick={dismissFailure}
          >
            <X size={12} aria-hidden="true" />
          </TooltipButton>
        </div>
      </div>
    {/if}

    {#if detail && (detail.filesTruncated || detail.readWarnings.length > 0)}
      <div class="flex flex-col gap-1.5 px-5 pt-2">
        {#if detail.filesTruncated}
          <div role="status" class="flex items-start gap-1.5 rounded-md preset-tonal-warning p-2">
            <AlertTriangle size={13} class="mt-px shrink-0" aria-hidden="true" />
            <span class="min-w-0 grow">
              Showing the first {detail.files.length} files. GitHub lists no more than that here, so the rest are only
              on GitHub.
            </span>
            {#if detail.summary.url}
              <button
                type="button"
                class="btn btn-sm hover:preset-tonal -my-1 shrink-0 text-[11px]"
                onclick={() => void commands.openExternalUrl(`${detail.summary.url}/files`)}
              >
                All files on GitHub
              </button>
            {/if}
          </div>
        {/if}
        {#each detail.readWarnings as warning, index (index)}
          <div role="status" class="flex items-start gap-1.5 rounded-md preset-tonal-warning p-2">
            <AlertTriangle size={13} class="mt-px shrink-0" aria-hidden="true" />
            <span class="min-w-0 grow break-words">{warning}</span>
          </div>
        {/each}
      </div>
    {/if}

    {#if review.loadError}
      <div class="grid flex-1 place-items-center p-8">
        <LoadError
          class="max-w-md"
          title="Couldn't load this pull request"
          message={review.loadError}
          onRetry={() => review.retryLoad()}
        />
      </div>
    {:else}
      <div class="relative flex flex-1">
        {#if tab === "files"}
          <FileRail
            {files}
            currentPath={reading.currentPath}
            {countsByPath}
            {viewed}
            onJump={(path) => reading.jumpTo(path)}
            bind:collapsedDirs
            bind:overlay={filesOpen}
            comments={commentNavigator}
            commentCount={stops.length}
            {unresolvedCount}
            {pendingCounts}
          />

          <section aria-label="Diffs" data-find-root class="flex min-w-0 flex-1 flex-col gap-2.5 px-5 py-4">
            {#if changes === "since" && since}
              <div class="rounded-md preset-tonal p-2 text-surface-600-400">
                {#if !since.seenSha}
                  You have not reviewed this PR yet, so this is every change.
                {:else if since.fastForward}
                  Changes pushed since your review at {shortSha(since.seenSha)}.
                {:else}
                  The git branch was rewritten since your review at {shortSha(since.seenSha)}. This compares the two
                  heads, so it can include changes from the base.
                {/if}
              </div>
            {/if}
            {#if !detail}
              <div class="placeholder h-40 animate-pulse rounded-xl"></div>
            {:else if files.length === 0}
              <p class="empty-state">No changed files.</p>
            {/if}
            {#each files as file (file.path)}
              <FileDiff
                {file}
                open={reading.isOpen(file.path)}
                viewed={viewed.has(file.path)}
                counts={countsByPath.get(file.path) ?? NO_COUNTS}
                threads={threadsByPath.get(file.path) ?? NO_THREADS}
                pending={pendingByPath.get(file.path) ?? NO_PENDING}
                selection={reading.selection}
                composer={reading.composer}
                menuEntries={viewed.has(file.path) ? fileMenus.viewed : fileMenus.unviewed}
                onMenu={(id) => onFileMenu(file, id)}
                onToggle={(event) => reading.toggle(file.path, event.altKey)}
                onViewed={(value) => reading.setViewed([file], value)}
                onSelectLine={(side, line, extend) => reading.selectLine(file.path, side, line, extend)}
                onCompose={(mode) => reading.compose(mode)}
                onAskAgent={() => askAboutSelection(file)}
                askHint={checkoutHint}
                onAddEntry={(body, replacement) => reading.add(body, replacement)}
                onCancelComposer={() => reading.compose(null)}
                onRemoveEntry={(id) => pending.remove(id)}
                onUpdateEntry={(id, edit) => pending.update(id, edit)}
                afterLine={lineAnnotations}
                annotated={annotatedLines?.get(file.path)}
                revealRow={findRow?.path === file.path ? findRow.row : null}
                loadText={() => headText(file.path)}
              >
                {#snippet thread(found)}
                  {@render threadCard(found)}
                {/snippet}
              </FileDiff>
            {/each}
          </section>
        {:else}
          <section
            aria-label={TABS.find((option) => option.value === tab)?.label}
            data-find-root
            class="min-w-0 flex-1 px-5 py-4"
          >
            {#if !detail}
              <div class="placeholder h-40 animate-pulse rounded-xl"></div>
            {:else if tab === "conversation"}
              <ConversationTab
                pr={detail}
                {conversation}
                {people}
                {viewer}
                onJump={(thread) => void jumpToThread(thread)}
                {threadCard}
                isBusy={(key) => review.isBusy(key) || review.isBusy("submit")}
                onEditComment={(comment, body) => editComment(comment, body)}
                onDeleteComment={(comment) => void deleteComment(comment)}
                onEditReview={editReviewBody}
              />
            {:else if tab === "checks"}
              <ChecksTab
                {repoDir}
                {number}
                headSha={detail.headSha}
                checks={detail.checks}
                logs={checkLogs}
                {busy}
                onLoadLogs={loadCheckLogs}
                onRerun={() => review.write(() => commands.reviewRerunFailedChecks(repoDir, number))}
              />
            {:else}
              {@render threadsTab?.()}
            {/if}
          </section>
        {/if}

        {#if reviewCollapsed && !reviewOpen}
          <div class="hidden w-10 shrink-0 border-l border-surface-200-800 bg-surface-50-950 @3xl/review:block">
            <div class="sticky top-0 flex flex-col items-center gap-2 py-3">
              <TooltipButton
                type="button"
                label="Expand Your review"
                class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
                aria-expanded={false}
                onclick={() => setReviewCollapsed(false)}
              >
                <PanelRightOpen size={14} aria-hidden="true" />
              </TooltipButton>
              {#if pending.entries.length > 0}
                <span class="status-badge preset-tonal-primary" title="Entries in your pending review">
                  {pending.entries.length}
                </span>
              {/if}
            </div>
          </div>
        {/if}

        <!-- Hidden rather than removed, so a half-typed summary and its cursor survive a collapse.
           The outer box holds the border at full height; the inner one stays on screen. -->
        <div
          class="w-72 shrink-0 border-l border-surface-200-800 bg-surface-50-950 @3xl/review:static @3xl/review:shadow-none {reviewOpen
            ? "absolute inset-y-0 right-0 z-10 block shadow-xl"
            : "hidden"} {reviewCollapsed && !reviewOpen ? "" : "@3xl/review:block"}"
        >
          <div class="sticky top-0 max-h-[100cqh] overflow-y-auto p-4">
            <YourReview
              ownPr={review.ownPr}
              {people}
              {pending}
              {busy}
              canSubmit={review.canSubmit}
              submitting={review.isBusy("submit")}
              stale={review.stale}
              staleBlockers={review.staleBlockers}
              onMoveToHead={() => review.moveToHead()}
              onSubmit={() => review.submit()}
              onJump={(entry) => void jumpToEntry(entry)}
              upNext={queue}
              {onOpenPr}
              {agentReview}
              onCollapse={() => setReviewCollapsed(true)}
            />
          </div>
        </div>
      </div>
    {/if}
  </div>

  {#if findOpen}
    <!-- Beside the Your review rail at its width, so it hides neither the rail nor its strip. -->
    <FindBar
      bind:this={findBar}
      bind:query={findQuery}
      {scroller}
      scope="{tab}:{filter}:{changes}"
      units={findUnits}
      class="right-4 {reviewCollapsed ? "@3xl/review:right-14" : "@3xl/review:right-[19rem]"}"
      onReveal={revealFindMatch}
      onClose={closeFind}
    />
  {/if}

  {#if topbarHidden}
    <!-- With the topbar gone, a way back that doesn't lose the place in the diff. -->
    <div class="absolute bottom-4 left-1/2 z-20 flex -translate-x-1/2 gap-2 whitespace-nowrap">
      {#if onBack}
        <button
          type="button"
          class="btn btn-sm preset-filled-surface-950-50 text-xs shadow-lg"
          aria-label="Back to {backLabel}"
          onclick={onBack}
        >
          <ChevronLeft size={14} aria-hidden="true" />{backLabel}
        </button>
      {/if}
      <button type="button" class="btn btn-sm preset-filled-surface-950-50 text-xs shadow-lg" onclick={scrollToTop}>
        <ArrowUp size={14} aria-hidden="true" />Back to top
      </button>
    </div>
  {/if}
</div>

{#snippet commentNavigator()}
  <CommentNavigator
    {stops}
    {people}
    currentKey={lastStop}
    onJump={(stop) => {
      // Shown over the diffs, the rail gets out of the way of where it jumps.
      filesOpen = false;
      void jumpToStop(stop);
    }}
  />
{/snippet}

{#snippet threadCard(found: CommentThread)}
  <ReviewThread
    {people}
    thread={found}
    {viewer}
    prUrl={detail?.summary.url ?? ""}
    busy={review.isBusy(threadKey(found))}
    paused={review.isBusy("submit")}
    onReplyNow={(commentId, body) => replyNow(found, commentId, body)}
    onAddToReview={(body) => holdReply(found, body)}
    onResolve={() => resolve(found)}
    onUnresolve={() => unresolve(found)}
    onEdit={(comment, body) => editComment(comment, body, threadKey(found))}
    onDelete={(comment) => deleteComment(comment, threadKey(found))}
    agentThreads={prThreads}
    startHint={checkoutHint}
    onHandToAgent={(comment, askOnly, threadId) =>
      askAgent({
        threadId,
        path: found.path,
        side: (found.side as DiffSide | null) ?? "RIGHT",
        startLine: null,
        line: found.line,
        text: `${comment.author}: ${comment.body}`,
        askOnly,
      })}
    onCopy={(text) => void commands.copyText(text)}
    onOpenUrl={(url) => void commands.openExternalUrl(url)}
  />
{/snippet}
