/**
 * One thread's live state — its transcript, queue, goal, usage and stream
 * status — kept for as long as the thread has work in flight, whether or not
 * a view is showing it.
 *
 * `ThreadView` renders one of these and turns user intent into calls on it;
 * `sessions.svelte.ts` keeps them alive and routes Codex events in. There is
 * one event handler per thread, so what happens to a thread when an event
 * arrives is decided in exactly one place regardless of what is on screen.
 */

import {
  getThreadGoal,
  isRevertUnsupported,
  isSteerRefused,
  isTurnSettingsUnsupported,
  listSubagents,
  readThread,
  revertThread,
  startReview,
  startTurn,
  steerTurn,
  updateTurnSettings,
} from "$lib/services/api";
import { activeTurns, type CodexEvent, threadTokenUsage } from "$lib/services/codexEvents.svelte";
import { commands } from "$lib/services/homeRouting";
import { requestAutoName } from "$lib/thread/autoName";
import { goalChange } from "$lib/thread/goalHistory";
import { ThreadQueue } from "$lib/thread/threadQueue.svelte";
import { applyThreadEvent, BUFFERING_NOTICE, ensureTurn, finalizeRunningTurns } from "$lib/thread/threadStream";
import { toastError } from "$lib/toaster";
import type {
  ReviewTarget,
  SubagentDetail,
  SubagentPolicy,
  ThreadDetail,
  ThreadGoal,
  ThreadTokenUsage,
  Turn,
  TurnOptions,
  UserInputPart,
} from "$lib/types";
import { can } from "$lib/utils/capabilities";
import { errorMessage } from "$lib/utils/errors";

/** Notices for a model/effort change made mid-turn. */
export const LIVE_SETTINGS_APPLIED = "Switched the running turn to the new settings.";
export const LIVE_SETTINGS_NEXT_TURN = "New settings apply from the next turn.";
/** Undo on a thread whose history Codex cannot rewind (created before 0.152). */
const UNDO_UNAVAILABLE = "Codex can't rewind this thread's history, so undo isn't available here.";
/** A steer Codex declined (the turn ended, or it is a review or compaction). */
export const STEER_QUEUED = "Couldn't steer this turn, so the message was queued for after it.";

/** A message sent into a running turn that Codex has not picked up yet. It
 *  joins the transcript at the turn's next step, as a `userMessage` item
 *  carrying `clientId`. */
export interface PendingSteer {
  clientId: string;
  turnId: string;
  input: UserInputPart[];
}

export class ThreadSession {
  /** Codex's id for the thread; `null` while it is an unsent draft. */
  id = $state<string | null>(null);
  /** The transcript. Events mutate it in place; the proxy makes that reactive. */
  thread = $state<ThreadDetail | null>(null);
  runningSpeedTier = $state<string | null | undefined>(undefined);
  private settingsUpdate: Promise<void> = Promise.resolve();
  loading = $state(false);
  /** A fatal load error: there is no transcript to show. */
  error = $state<string | null>(null);
  /** A thread-level operation in flight (create, revert, review) that must
   *  finish before another turn can start. Legacy draft and fork callers still toggle this around theirs. */
  starting = $state(false);
  compacting = $state(false);
  /** The turn Codex runs the compaction under, once its `turn/started` lands. */
  #compactionTurnId: string | null = null;
  /** The mode the harness last said the thread is in, when it changed the
   *  mode itself (`thread/collaborationMode/changed`); null until then. */
  collaborationMode = $state<"plan" | "default" | null>(null);
  permissionMode = $state<string | null>(null);
  /** What a send with no options of its own runs with — the composer's
   *  current choices. Set by the view; without it a stranded answer, a steer
   *  or a drain that lost its options would go out mode-less, and the harness
   *  would keep (Codex) or drop (Claude) plan mode regardless of the pill. */
  turnOptions: (() => TurnOptions | undefined) | null = null;
  /** An error that ended a turn or the stream. The view shows it as a toast and
   *  clears it; while it stands the session is retained as "working". */
  streamError = $state<string | null>(null);
  /**
   * The last advisory Codex sent — a warning, a model reroute, a retryable
   * error. Deliberately separate from `streamError`: none of these ended the
   * turn, and showing them in the error card would make a thread that
   * recovered look broken. Cleared when the next turn starts.
   */
  notice = $state<string | null>(null);
  /** The goal this thread is working towards, kept live from
   *  `thread/goal/updated` so it reflects what Codex holds. */
  goal = $state<ThreadGoal | null>(null);
  tokenUsage = $state<ThreadTokenUsage | null>(null);
  subagentModelPolicy = $state<SubagentPolicy | null>(null);
  subagentReasoningEffortPolicy = $state<SubagentPolicy | null>(null);
  /** Codex-spawned subagents (`listSubagents`); app-run agents come from the
   *  agent-runs store and are merged by the view. */
  subagents = $state<SubagentDetail[]>([]);
  /** Bumped on every applied stream event, so a view can follow the transcript
   *  (scroll) without owning the handler. */
  revision = $state(0);
  /** Views currently showing this session. Retention looks at it. */
  mounted = 0;
  readonly queue: ThreadQueue;
  /** Steers sent but not yet in the transcript, oldest first. */
  pendingSteers = $state<PendingSteer[]>([]);
  /** Where steers the turn ended without taking go back to (the view puts
   *  them in the composer). Without one, they are queued instead. */
  onSteersReturned: ((inputs: UserInputPart[][]) => void) | null = null;
  /** Called after work ends with no view attached; the registry drops the
   *  session then. */
  onIdle: (() => void) | null = null;

  /** The in-flight `startTurn` call, so a Stop pressed before it resolves can
   *  wait for the real turn id instead of silently doing nothing. */
  private pendingTurnStart: Promise<unknown> | null = null;
  private disposed = false;
  private disconnectedState = false;
  private operation: { kind: "review" | "compact" | "undo" } | null = null;
  private pendingReview: Promise<Turn | null> | null = null;

  private available(): boolean {
    return (
      !this.disposed &&
      !this.disconnectedState &&
      !this.loading &&
      !this.starting &&
      !this.compacting &&
      !this.operation &&
      !this.pendingTurnStart &&
      !this.activeTurn
    );
  }

  private finishOperation(operation: NonNullable<ThreadSession["operation"]>): void {
    if (this.operation !== operation) return;
    this.operation = null;
    this.starting = false;
    if (this.disposed || this.disconnectedState) return;
    this.#maybeIdle();
  }

  /** Let the queue run on, then hand the session back to the registry when no
   *  view shows it and nothing is left in flight. */
  #maybeIdle(): void {
    this.queue.maybeDrain();
    if (this.mounted === 0 && !this.working()) this.onIdle?.();
  }

  /**
   * Run a thread-level operation. It holds `starting` until `body` settles, so
   * no turn or queued message can start under it. `current()` turns false once
   * the operation has been overtaken (a disconnect, a dispose); `body` checks
   * it after each await, and a failure is only reported while it holds.
   */
  async #runOperation(
    kind: NonNullable<ThreadSession["operation"]>["kind"],
    body: (current: () => boolean) => Promise<void>,
    describe: (cause: unknown) => string = errorMessage,
  ): Promise<void> {
    const operation = { kind };
    this.operation = operation;
    this.starting = true;
    this.streamError = null;
    const current = () => this.operation === operation && !this.disposed;
    try {
      await body(current);
    } catch (cause) {
      if (current()) this.streamError = describe(cause);
    } finally {
      this.finishOperation(operation);
    }
  }

  /** Own the request even while a draft is being created for it. */
  async review(target: ReviewTarget): Promise<void> {
    if (!this.available() || !this.thread || (!this.id && !this.#start)) return;
    await this.#runOperation("review", async (current) => {
      const request = async (): Promise<Turn | null> => {
        const id = await this.live();
        if (!current()) return null;
        const turn = await startReview(id, target);
        if (!current()) return null;
        const existing = this.thread!.turns.find((candidate) => candidate.id === turn.id);
        if (!existing)
          this.thread!.turns.push({ ...turn, status: turn.status ?? "inProgress", items: turn.items ?? [] });
        this.revision++;
        return turn;
      };
      const pending = request();
      // A Stop pressed meanwhile waits on this for the review's turn id.
      const settled = pending.catch(() => null);
      this.pendingReview = settled;
      try {
        await pending;
      } finally {
        if (this.pendingReview === settled) this.pendingReview = null;
      }
    });
  }

  /** Request acknowledgement does not end the streamed compaction. */
  async compact(): Promise<void> {
    const id = this.id;
    if (!this.available() || !id) return;
    await this.#runOperation(
      "compact",
      async () => {
        this.beginCompaction();
        await commands.compactThread(id);
      },
      (cause) => {
        this.endCompaction();
        return errorMessage(cause);
      },
    );
  }

  /** Rewind history in place. A thread Codex cannot rewind keeps its history. */
  async undoTurns(count: number): Promise<void> {
    if (!this.available() || !this.id || !this.thread || !Number.isInteger(count) || count <= 0) return;
    const thread = this.thread;
    const id = this.id;
    const dropped = Math.min(count, thread.turns.length);
    if (!dropped) return;
    const kept = thread.turns.slice(0, -dropped);
    await this.#runOperation(
      "undo",
      async (current) => {
        await revertThread(
          id,
          thread.turns[kept.length].id,
          kept.map((turn) => turn.id),
        );
        if (!current()) return;
        thread.turns = kept;
        this.revision++;
        await commands.invalidateThreadCache(id).catch(() => {});
      },
      (cause) => (isRevertUnsupported(cause) ? UNDO_UNAVAILABLE : errorMessage(cause)),
    );
  }
  /** Bumped by every deliberate goal write, so the async fetch in `load()`
   *  can tell when its result has been overtaken and must be dropped. */
  #goalEpoch = 0;
  #subagentsRequest = 0;
  /** Thread events seen while `load` reads the transcript, replayed onto the
   *  snapshot it returns; `applied` marks those the old transcript took. */
  #loadBuffer: { event: CodexEvent; applied: boolean }[] | null = null;

  /** Set the goal. All writes go through here so they invalidate any
   *  still-in-flight `getThreadGoal` from `load()`. */
  setGoal(goal: ThreadGoal | null): void {
    this.#goalEpoch++;
    this.goal = goal;
  }

  #goalMarkers = 0;

  /**
   * Set the goal as a change the transcript should show: a marker where it
   * happened, the same one the journal records for a reload. Seeding the goal
   * on load is not a change and uses `setGoal`. The goal commands call this
   * before Codex's matching notification arrives, which then compares equal.
   *
   * Placement follows `goal_placement` in `src-tauri/src/codex/journal.rs`:
   * inside the turn the change names, or the running one; otherwise between
   * turns, after the latest.
   */
  recordGoal(next: ThreadGoal | null, turnId?: string | null): void {
    const change = goalChange(this.goal, next);
    const goal = next ?? this.goal;
    const thread = this.thread;
    if (change && goal && thread) {
      const marker = {
        id: `goal-live-${++this.#goalMarkers}`,
        change,
        goal: { ...goal },
        recordedAt: Date.now(),
      };
      const turn =
        (turnId ? thread.turns.find((candidate) => candidate.id === turnId) : undefined) ??
        thread.turns.filter((candidate) => candidate.status === "inProgress").at(-1);
      if (turn) {
        turn.items.push({ type: "goalChanged", ...marker });
      } else {
        thread.goalEvents = [...(thread.goalEvents ?? []), { ...marker, afterTurnId: thread.turns.at(-1)?.id ?? null }];
      }
      this.revision++;
    }
    this.setGoal(next);
  }

  /** How a draft creates its thread (`draftThread.svelte.ts`); null once live. */
  readonly #start: ((owner: ThreadSession) => Promise<string>) | null;

  /**
   * The thread id to run work on, creating the thread first when this is
   * still a draft. Callers hold `starting` (or an operation) around it, so no
   * two creations race; it leaves a draft running under its new id either way.
   */
  async live(): Promise<string> {
    if (this.id) return this.id;
    if (!this.#start) throw new Error("This draft has nowhere to start.");
    return this.#start(this);
  }

  constructor(id: string | null, draftCwd?: string, start?: (owner: ThreadSession) => Promise<string>) {
    this.#start = start ?? null;
    this.id = id;
    if (!id) this.thread = { id: "", preview: "", cwd: draftCwd ?? "", turns: [] };
    this.queue = new ThreadQueue({
      threadId: () => this.id,
      send: (input, options) => this.send(input, options),
      steer: (input, options) => this.steer(input, options),
      interrupt: () => this.interrupt(),
      idle: () => this.available(),
      onNotice: (text) => {
        this.notice = text;
      },
      onError: toastError,
    });
  }

  /** How many leading turns a fork carries from the thread it was forked
   *  from. They ran there, so one recorded mid-turn is never this thread's
   *  running turn: it cannot finish or be stopped here. */
  inheritedTurns = $state(0);

  get activeTurn() {
    return (
      this.thread?.turns.find(
        (candidate, index) => index >= this.inheritedTurns && candidate.status === "inProgress",
      ) ?? null
    );
  }

  /** Whether the session is worth keeping when nothing is showing it. */
  working(): boolean {
    const id = this.id;
    return (
      this.operation !== null ||
      this.starting ||
      this.compacting ||
      this.pendingTurnStart !== null ||
      (id !== null && activeTurns.list.includes(id)) ||
      this.activeTurn !== null ||
      this.queue.entries.length > 0 ||
      this.queue.draining ||
      this.streamError !== null
    );
  }

  /** Read the transcript from Codex. Only for sessions created with an id. */
  async load(): Promise<void> {
    const id = this.id;
    if (!id) return;
    this.disconnectedState = false;
    this.loading = true;
    this.error = null;
    // Codex replays `thread/tokenUsage/updated` on a thread's first resume; after
    // that the cached figure is all we have until the next turn reports one.
    this.tokenUsage = threadTokenUsage[id] ?? null;
    // A goal set locally (e.g. `/goal` while this fetch is in flight) must not
    // be clobbered by a late resolve: apply only if nothing wrote since.
    const goalEpoch = ++this.#goalEpoch;
    void getThreadGoal(id)
      .then((current) => {
        if (!this.disposed && this.#goalEpoch === goalEpoch) this.goal = current;
      })
      .catch(() => {});
    this.#loadBuffer = [];
    try {
      // The cached detail is keyed by the summary's `updated_at`, which does not
      // move while a turn runs — for a working thread it is stale by construction.
      if (activeTurns.list.includes(id)) await commands.invalidateThreadCache(id).catch(() => {});
      const detail = await readThread(id);
      if (this.disposed) return;
      // A turn left `inProgress` by a session that has since died would render
      // as working forever — nothing can complete it, so show it as what it is.
      if (!activeTurns.list.includes(id)) finalizeRunningTurns(detail.turns, "interrupted");
      this.thread = detail;
      // Through the state proxy, not the raw object it now wraps.
      this.#replayLoadBuffer(this.thread);
      this.runningSpeedTier = detail.speedTier;
      this.subagentModelPolicy = detail.subagentModelPolicy ?? null;
      this.subagentReasoningEffortPolicy = detail.subagentReasoningEffortPolicy ?? null;
      void this.refreshSubagents();
      // Messages queued by an earlier session (or another client) are durable
      // on the server; pick them up so the drain can run them.
      this.queue.syncFromServer();
    } catch (cause) {
      if (this.disposed) return;
      this.error = errorMessage(cause);
    } finally {
      this.#loadBuffer = null;
      if (!this.disposed) this.loading = false;
    }
    this.queue.maybeDrain();
  }

  /**
   * Apply what streamed during the read to the snapshot it produced. Without
   * this a thread opened mid-turn lost those deltas for good (reasoning is
   * never repaired, since `item/completed` carries an empty summary), and a
   * turn that ended during the read was finalized as interrupted. Deltas are
   * plain appends, so one for an item the snapshot already holds is skipped:
   * the snapshot has that text, and adding it again would duplicate it.
   */
  #replayLoadBuffer(detail: ThreadDetail) {
    const buffered = this.#loadBuffer ?? [];
    this.#loadBuffer = null;
    if (buffered.length === 0) return;
    const known = new Set(detail.turns.flatMap((turn) => turn.items.map((item) => item.id)));
    for (const { event, applied } of buffered) {
      const itemId = (event.params as { itemId?: unknown } | undefined)?.itemId;
      if (/delta$/i.test(event.method) && typeof itemId === "string" && known.has(itemId)) continue;
      this.#applyToThread(detail, event, !applied);
    }
  }

  /** The draft became a real thread: run under its id from here on. */
  attach(id: string): boolean {
    if (this.disposed || this.disconnectedState) return false;
    this.id = id;
    if (this.thread) this.thread.id = id;
    return true;
  }

  /** The registry is letting go of this session; late I/O must not touch it. */
  dispose(): void {
    this.disposed = true;
    this.operation = null;
    this.pendingReview = null;
  }

  /**
   * Start a turn, or queue the message when Codex is busy. Returns whether the
   * message is accounted for — started as a turn or safely queued. `false`
   * means it reached nothing, so a caller holding the only copy (the queue's
   * drain) must put it back.
   *
   * A draft has to become live first (`live()`, which its draft's first
   * message does in `DraftThread.send`), then call this.
   */
  async send(input: UserInputPart[], options?: TurnOptions): Promise<boolean> {
    const thread = this.thread;
    if (!thread || this.disposed) return false;
    // An explicit send is a retry; late operation callbacks remain invalidated.
    this.disconnectedState = false;
    options ??= this.turnOptions?.();
    // A compaction is a turn too, even before its `turn/started` arrives: a
    // send now would race it, and its start would adopt the optimistic bubble.
    if (this.activeTurn || this.starting || this.compacting || this.operation || this.pendingTurnStart) {
      // Codex is mid-turn: park the message and send it once the turn ends
      // (completed or interrupted via Stop/Esc).
      void this.queue.add(input, options);
      return true;
    }
    const id = this.id;
    if (!id) return false;
    this.streamError = null;
    // Sending again is the retry for a drain that failed, so let the queue move.
    this.queue.unblock();
    const localTurnId = `local-${Date.now()}`;
    try {
      thread.turns.push({
        id: localTurnId,
        status: "inProgress",
        // What this turn runs on, so its replies are labelled as they stream in
        // rather than only after the thread is read back.
        model: options?.resolvedModel ?? null,
        reasoningEffort: options?.resolvedEffort ?? null,
        items: [
          {
            type: "userMessage",
            id: `local-item-${Date.now()}`,
            content: input,
          },
        ],
      });
      this.revision++;
      const start = startTurn(id, input, options);
      this.pendingTurnStart = start;
      const turn = await start;
      if (options?.speedTier !== undefined) thread.speedTier = options.speedTier;
      this.runningSpeedTier = thread.speedTier;
      // `turn/started` may already have renamed the turn to the id Codex actually
      // runs it under (which can differ from the one returned here); leave that.
      const pending = thread.turns.find((candidate) => candidate.id === localTurnId);
      if (pending) {
        pending.id = turn.id;
        pending.status = turn.status ?? "inProgress";
      }
      return true;
    } catch (cause) {
      thread.turns = thread.turns.filter((candidate) => candidate.id !== localTurnId);
      this.streamError = errorMessage(cause);
      return false;
    } finally {
      this.pendingTurnStart = null;
      if (!this.disposed && !this.disconnectedState) this.queue.maybeDrain();
    }
  }

  async interrupt(): Promise<void> {
    if (this.disposed || this.disconnectedState) return;
    const review = this.pendingReview;
    if (review) {
      const turn = await review;
      if (!turn || this.disposed || this.disconnectedState || this.activeTurn?.id !== turn.id || !this.id) return;
      try {
        await commands.interruptTurn(this.id, turn.id);
      } catch (cause) {
        if (!this.disposed && !this.disconnectedState) this.streamError = errorMessage(cause);
      }
      return;
    }
    const id = this.id;
    let active = this.activeTurn;
    if (!id || !active) return;
    if (active.id.startsWith("local-")) {
      // The optimistic turn is still waiting on `turn/start`; Codex has never
      // heard of it. Wait for the real id, then interrupt that.
      try {
        await this.pendingTurnStart;
      } catch {
        return; // send() already surfaced the error and removed the turn.
      }
      active = this.activeTurn;
      if (!this.id || !active || active.id.startsWith("local-")) return;
    }
    commands.interruptTurn(id, active.id).catch((cause) => {
      this.streamError = errorMessage(cause);
    });
  }

  /** Whether a message sent now can go into the running turn rather than
   *  wait for it: a harness that steers, and a turn Codex has named and that
   *  is an ordinary one (not a review, compaction or undo). */
  get canSteer(): boolean {
    const active = this.activeTurn;
    return (
      can(this.thread?.harness, "steer") &&
      !!this.id &&
      !!active &&
      !active.id.startsWith("local-") &&
      !this.disposed &&
      !this.disconnectedState &&
      !this.compacting &&
      !this.operation &&
      !this.pendingTurnStart
    );
  }

  /**
   * Send a message into the running turn (`turn/steer`). Same contract as
   * `send`: `true` when the message is accounted for — steered, or queued
   * because the turn could not take it — and `false` when it reached nothing.
   * With no steerable turn this is just `send`, so the message is never lost.
   */
  async steer(input: UserInputPart[], options?: TurnOptions): Promise<boolean> {
    const id = this.id;
    const active = this.activeTurn;
    if (!this.canSteer || !id || !active) return this.send(input, options);
    options ??= this.turnOptions?.();
    const clientId = `pingex-steer-${crypto.randomUUID()}`;
    // Registered before the call: the item can arrive before the response.
    this.pendingSteers.push({ clientId, turnId: active.id, input });
    try {
      await steerTurn(id, active.id, input, clientId);
      return true;
    } catch (cause) {
      this.pendingSteers = this.pendingSteers.filter((steer) => steer.clientId !== clientId);
      if (this.disposed) return false;
      if (isSteerRefused(cause)) {
        this.notice = STEER_QUEUED;
        void this.queue.add(input, options);
        return true;
      }
      toastError(errorMessage(cause));
      return false;
    }
  }

  /** Settle pending steers against an event: a `userMessage` carrying one's
   *  client id means it landed; its turn ending without one means Codex never
   *  took it, so it goes back to the user. */
  #settleSteers(event: CodexEvent, turnCompleted: boolean): void {
    if (this.pendingSteers.length === 0) return;
    const { method, params } = event;
    if (method === "item/started" || method === "item/completed") {
      const clientId = params.item?.type === "userMessage" ? params.item.clientId : null;
      if (clientId) this.pendingSteers = this.pendingSteers.filter((steer) => steer.clientId !== clientId);
      return;
    }
    if (!turnCompleted) return;
    const ended = turnIdOf(params);
    const stranded = this.pendingSteers.filter((steer) => steer.turnId === ended);
    if (stranded.length === 0) return;
    this.pendingSteers = this.pendingSteers.filter((steer) => steer.turnId !== ended);
    const inputs = stranded.map((steer) => steer.input);
    if (this.onSteersReturned) this.onSteersReturned(inputs);
    else for (const input of inputs) void this.queue.add(input);
  }

  /**
   * The user changed model or effort while a turn is running. Newer Codex can
   * switch the running turn over (`turn/settings/update`); everything else —
   * an older Codex, or a turn past the point of switching — keeps today's
   * behaviour, where the choice applies from the next turn. Never throws: the
   * preference itself is already saved by the composer.
   */
  updateLiveSettings(settings: { model?: string | null; effort?: string | null; speedTier?: string }): Promise<void> {
    const id = this.id;
    const active = this.activeTurn;
    const nextTurn = settings.speedTier !== undefined ? "Fast mode will change next turn." : LIVE_SETTINGS_NEXT_TURN;
    this.settingsUpdate = this.settingsUpdate.then(async () => {
      if (this.disposed) return;
      if (!id || !active || active.id.startsWith("local-") || this.activeTurn?.id !== active.id) {
        this.notice = nextTurn;
        return;
      }
      try {
        const status = await updateTurnSettings(id, active.id, settings);
        if (this.disposed) return;
        const applied = status === "applied" && this.activeTurn?.id === active.id;
        if (applied && settings.speedTier !== undefined) this.runningSpeedTier = settings.speedTier;
        this.notice = applied ? LIVE_SETTINGS_APPLIED : nextTurn;
      } catch (cause) {
        if (isTurnSettingsUnsupported(cause)) this.notice = nextTurn;
        else toastError(errorMessage(cause));
      }
    });
    return this.settingsUpdate;
  }

  // `listSubagents` resumes and re-reads every descendant thread, so it is
  // slow; callers fire it and move on.
  async refreshSubagents(): Promise<void> {
    const id = this.id;
    if (!id) return;
    // One spawn triggers several refreshes (item started, child thread
    // started, item completed); only the newest may land, or a slow older
    // listing overwrites a fresher one.
    const request = ++this.#subagentsRequest;
    const current = () => request === this.#subagentsRequest && id === this.id;
    try {
      const codex = await listSubagents(id);
      if (current()) this.subagents = codex;
    } catch {
      // A failed refresh keeps the last good list rather than blanking the menu.
    }
  }

  /** A subagent of this thread changed status. */
  setSubagentStatus(subagentId: string, status: unknown): void {
    const target = this.subagents.find((candidate) => candidate.id === subagentId);
    if (!target) return;
    const next = (status as { type?: string } | null)?.type ?? status;
    if (typeof next === "string") target.status = next;
  }

  /** Begin a compaction: the session is busy until it lands or fails. */
  private beginCompaction(): void {
    this.compacting = true;
    this.#compactionTurnId = null;
  }

  private endCompaction(): void {
    this.compacting = false;
    this.#compactionTurnId = null;
  }

  /** The stream disconnected: nothing in flight can finish. */
  disconnected(): void {
    this.disconnectedState = true;
    this.operation = null;
    this.pendingReview = null;
    this.starting = false;
    this.streamError = "Lost connection to Codex.";
    this.endCompaction();
    // Codex is gone, so no steer still waiting will land; hand them back.
    if (this.pendingSteers.length > 0) {
      const inputs = this.pendingSteers.map((steer) => steer.input);
      this.pendingSteers = [];
      this.onSteersReturned?.(inputs);
    }
    finalizeRunningTurns(this.thread?.turns ?? [], "interrupted");
    this.revision++;
  }

  /** Apply an event addressed to this thread (`params.threadId === id`). */
  handleEvent(event: CodexEvent): void {
    if (this.disposed) return;
    const { method, params } = event;
    if (method === "turn/started") this.disconnectedState = false;
    if (this.disconnectedState) return;
    const id = this.id;
    if (!id || !params) return;
    if (method === "thread/goal/updated") {
      // Updates without a goal payload (usage/turn bookkeeping) must not blank
      // the goal; only `thread/goal/cleared` removes it.
      if (params.goal) this.recordGoal(params.goal, params.turnId);
      return;
    }
    if (method === "thread/goal/cleared") {
      this.recordGoal(null);
      return;
    }
    if (method === "thread/tokenUsage/updated") {
      this.tokenUsage = params.tokenUsage ?? null;
      return;
    }
    if (method === "thread/compacted") {
      this.endCompaction();
      this.#maybeIdle();
      return;
    }
    if (method === "thread/collaborationMode/changed") {
      this.collaborationMode = params.mode === "plan" ? "plan" : "default";
      return;
    }
    if (method === "thread/permissionMode/changed") {
      this.permissionMode = params.mode ?? null;
      return;
    }
    if (method === "thread/queue/changed") {
      this.queue.syncFromServer();
      return;
    }
    if (method === "thread/reverted") {
      // Another client truncated this thread's history; the local transcript and
      // cache are both stale. Force a re-read on next load. Not while we are the
      // ones reverting — that path manages the transcript itself.
      if (!this.starting) commands.invalidateThreadCache(id).catch(() => {});
      return;
    }
    if (method === "thread/closed") {
      // Codex dropped the thread from memory: nothing can still be running in it.
      finalizeRunningTurns(this.thread?.turns ?? [], "interrupted");
      this.revision++;
      this.#maybeIdle();
      return;
    }
    if (method === "thread/settings/updated") {
      this.subagentModelPolicy = params.threadSettings?.subagentModelPolicy ?? null;
      this.subagentReasoningEffortPolicy = params.threadSettings?.subagentReasoningEffortPolicy ?? null;
      return;
    }
    const thread = this.thread;
    this.#loadBuffer?.push({ event, applied: thread !== null });
    if (!thread) return;
    if (method === "turn/started") {
      this.notice = null;
      // The first turn to start while compacting is the compaction itself.
      if (this.compacting && !this.#compactionTurnId) this.#compactionTurnId = turnIdOf(params);
    }
    // Review can complete before its request returns, without a start or item.
    if (this.operation?.kind === "review" && method === "turn/completed") {
      const completedId = turnIdOf(params);
      if (completedId) ensureTurn(thread.turns, completedId);
    }
    this.#applyToThread(thread, event, true);
  }

  /** Fold one event into `thread`; `effects` also runs what follows from it
   *  (notices, cache invalidation, auto-naming, draining), which a replay of
   *  an event the session already handled must not repeat. */
  #applyToThread(thread: ThreadDetail, event: CodexEvent, effects: boolean) {
    const id = this.id;
    const { params } = event;
    const outcome = applyThreadEvent(thread, event);
    if (!effects || !id) {
      this.revision++;
      return;
    }
    this.#settleSteers(event, !!outcome.turnCompleted);
    if (outcome.streamError) this.streamError = outcome.streamError;
    if (outcome.notice) this.notice = outcome.notice;
    // The buffering notice describes an ongoing stall; once the stall ends — or
    // the turn does — it would just read as a hang, so take it down.
    if ((outcome.bufferingEnded || outcome.turnCompleted) && this.notice === BUFFERING_NOTICE) this.notice = null;
    if (outcome.turnCompleted) {
      // Compaction runs as a turn, so its end — however it ends — releases the
      // meter. Only its own end, though: a turn that raced it must not.
      if (this.compacting && this.#compactionTurnId !== null && this.#compactionTurnId === turnIdOf(params)) {
        this.endCompaction();
      }
      // The detail cache still holds the transcript from before this turn; drop
      // it so a later read of this thread does not serve it back.
      commands.invalidateThreadCache(id).catch(() => {});
      // The end of the opening turn is the first moment a title can reflect what
      // the thread actually turned out to be about, so re-name off the exchange.
      if (thread.turns.length === 1) requestAutoName(id, "reply");
    }
    if (outcome.subagentsChanged) void this.refreshSubagents();
    this.revision++;
    if (outcome.turnCompleted) this.#maybeIdle();
  }
}

/** The turn a `turn/started` or `turn/completed` names. */
function turnIdOf(params: unknown): string | null {
  const turn = (params as { turn?: { id?: unknown } }).turn;
  return typeof turn?.id === "string" ? turn.id : null;
}
