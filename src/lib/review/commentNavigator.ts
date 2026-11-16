// Every review thread and pending entry on a PR as one list of stops, for the
// file rail's Comments view (`CommentNavigator.svelte`) and the keys that walk
// them. A stop is in page order: its file's place on the page, then its line,
// lines outside the diff last.

import type { CommentThread } from "$lib/review/review";
import { type DiffSide, diffRows, entryLocation } from "$lib/review/reviewPage";
import type { PendingEntry, PrFile } from "$lib/types";

export type StopState = "unresolved" | "resolved" | "pending";

export type CommentStop = {
  /** `thread:<key>` or `pending:<id>`. */
  key: string;
  path: string;
  line: number | null;
  state: StopState;
  /** The thread's lines changed since it was left. */
  outdated: boolean;
  /** Who wrote its first comment; a pending entry is the viewer's. */
  author: string;
  /** The first line of its first comment. */
  excerpt: string;
  replies: number;
  /** Its place on the page, among every stop. */
  order: number;
  target: { kind: "thread"; thread: CommentThread } | { kind: "pending"; entry: PendingEntry };
};

/** The stops on a page of `paths` (in page order): every thread and every
 *  pending entry, in page order. */
export function commentStops(
  threads: readonly CommentThread[],
  entries: readonly PendingEntry[],
  paths: readonly string[],
  viewer = "",
): CommentStop[] {
  const stops: Omit<CommentStop, "order">[] = [
    ...threads.map((thread) => {
      const root = thread.comments[0];
      return {
        key: `thread:${thread.key}`,
        path: thread.path,
        line: thread.line,
        state: thread.resolved ? ("resolved" as const) : ("unresolved" as const),
        outdated: thread.outdated,
        author: root?.author ?? "",
        excerpt: excerpt(root?.body ?? ""),
        replies: Math.max(0, thread.comments.length - 1),
        target: { kind: "thread" as const, thread },
      };
    }),
    ...entries.map((entry) => {
      const at = entryLocation(entry);
      return {
        key: `pending:${entry.id}`,
        path: at.path,
        line: at.line,
        state: "pending" as const,
        outdated: false,
        author: viewer,
        excerpt: excerpt(entry.body),
        replies: 0,
        target: { kind: "pending" as const, entry },
      };
    }),
  ];
  const place = new Map(paths.map((path, index) => [path, index]));
  const rank = (path: string) => place.get(path) ?? Number.MAX_SAFE_INTEGER;
  return stops
    .map((stop, index) => ({ stop, index }))
    .sort(
      (a, b) =>
        rank(a.stop.path) - rank(b.stop.path) ||
        a.stop.path.localeCompare(b.stop.path) ||
        (a.stop.line ?? Number.MAX_SAFE_INTEGER) - (b.stop.line ?? Number.MAX_SAFE_INTEGER) ||
        a.index - b.index,
    )
    .map(({ stop }, order) => ({ ...stop, order }));
}

/** The navigator's groups: unresolved threads, then pending entries, then
 *  resolved threads, each in page order. */
export function stopGroups(stops: readonly CommentStop[]): Record<StopState, CommentStop[]> {
  const groups: Record<StopState, CommentStop[]> = { unresolved: [], pending: [], resolved: [] };
  for (const stop of stops) groups[stop.state].push(stop);
  return groups;
}

/** The stop after (`step` 1) or before (-1) the stop `from` among `stops`,
 *  wrapping at the ends. `from` may be absent from `stops` (a resolved thread
 *  while walking unresolved ones): its place among `all` decides. With no
 *  `from`, the first or the last. */
export function stepStop(
  stops: readonly CommentStop[],
  all: readonly CommentStop[],
  from: string | null,
  step: 1 | -1,
): CommentStop | null {
  if (stops.length === 0) return null;
  const at = from === null ? undefined : all.find((stop) => stop.key === from)?.order;
  if (at === undefined) return step === 1 ? stops[0] : stops[stops.length - 1];
  if (step === 1) return stops.find((stop) => stop.order > at) ?? stops[0];
  return [...stops].reverse().find((stop) => stop.order < at) ?? stops[stops.length - 1];
}

/** The first line of a comment worth reading in a list: no blank lines, code
 *  blocks, or quote and heading marks. */
export function excerpt(body: string, max = 140): string {
  let fenced = false;
  for (const raw of body.split("\n")) {
    const line = raw
      .trim()
      .replace(/^(?:>\s*)+/, "")
      .replace(/^#{1,6}\s+/, "")
      .trim();
    if (line.startsWith("```")) {
      fenced = !fenced;
      continue;
    }
    if (!line || fenced) continue;
    return line.length > max ? `${line.slice(0, max - 1)}…` : line;
  }
  return "";
}

/** Whether `side:line` is a line of `file`'s diff: a thread off it shows
 *  under the file, outside the diff. */
export function lineInDiff(file: PrFile, side: DiffSide, line: number | null): boolean {
  if (line === null) return false;
  return diffRows(file).some((row) => row.kind === "line" && row.side === side && row.number === line);
}

/** A path split for a narrow row: the directories, which may be cut, and the
 *  file name, which is kept. */
export function splitPath(path: string): { dir: string; name: string } {
  const cut = path.lastIndexOf("/");
  return cut < 0 ? { dir: "", name: path } : { dir: path.slice(0, cut + 1), name: path.slice(cut + 1) };
}
