import { render, screen, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { commentStops, excerpt, lineInDiff, stepStop } from "$lib/review/commentNavigator";
import type { CommentThread } from "$lib/review/review";
import type { PendingEntry, PrComment, PrFile } from "$lib/types";
import CommentNavigator from "./CommentNavigator.svelte";

const comment = (author: string, body: string): PrComment => ({
  id: Math.floor(Math.random() * 1e9),
  author,
  body,
  createdAt: "2026-11-01T00:00:00Z",
  path: null,
  line: null,
  startLine: null,
  originalLine: null,
  originalStartLine: null,
  diffHunk: null,
  outdated: false,
  side: "RIGHT",
  threadId: null,
  isResolved: false,
  reviewId: null,
});

function thread(
  key: string,
  path: string,
  line: number | null,
  bodies: [string, string][],
  options: { resolved?: boolean; outdated?: boolean } = {},
): CommentThread {
  return {
    key,
    path,
    line,
    side: "RIGHT",
    resolved: options.resolved ?? false,
    comments: bodies.map(([author, body]) => comment(author, body)),
    startLine: null,
    originalLine: line,
    originalStartLine: null,
    diffHunk: null,
    outdated: options.outdated ?? false,
  };
}

const pendingComment = (id: string, path: string, line: number, body: string): PendingEntry => ({
  kind: "comment",
  id,
  anchor: { path, line, side: "RIGHT", startLine: null },
  body,
});

const paths = ["src/b.ts", "src/deep/a.ts"];
const threads = [
  thread("T_resolved", "src/b.ts", 2, [["ana", "Fixed already"]], { resolved: true }),
  thread("T_late", "src/deep/a.ts", 30, [["ben", "Later in the page"]]),
  thread("T_early", "src/b.ts", 9, [
    ["ana", "```ts\ncode()\n```\nWhy **this**?"],
    ["ben", "Because."],
    ["ana", "Ok."],
  ]),
  thread("T_old", "src/deep/a.ts", null, [["cy", "Gone now"]], { outdated: true }),
];
const entries = [pendingComment("p1", "src/deep/a.ts", 4, "My note")];

function setup(stops = commentStops(threads, entries, paths, "me")) {
  const onJump = vi.fn();
  render(CommentNavigator, { stops, people: new Map(), onJump });
  return { onJump, stops };
}

describe("commentStops", () => {
  it("orders every thread and pending entry by the page: file, then line, off-diff last", () => {
    const stops = commentStops(threads, entries, paths, "me");
    expect(stops.map((stop) => stop.key)).toEqual([
      "thread:T_resolved",
      "thread:T_early",
      "pending:p1",
      "thread:T_late",
      "thread:T_old",
    ]);
    const early = stops[1];
    expect(early).toMatchObject({ state: "unresolved", author: "ana", excerpt: "Why **this**?", replies: 2 });
    expect(stops[2]).toMatchObject({ state: "pending", author: "me", excerpt: "My note" });
  });

  it("steps from the last stop, wrapping, and from a stop outside the walk by its place", () => {
    const stops = commentStops(threads, entries, paths);
    const unresolved = stops.filter((stop) => stop.state === "unresolved");
    expect(stepStop(unresolved, stops, null, 1)?.key).toBe("thread:T_early");
    expect(stepStop(unresolved, stops, null, -1)?.key).toBe("thread:T_old");
    expect(stepStop(unresolved, stops, "thread:T_old", 1)?.key).toBe("thread:T_early");
    expect(stepStop(unresolved, stops, "thread:T_early", -1)?.key).toBe("thread:T_old");
    // The pending entry sits between the two: walking unresolved goes on from there.
    expect(stepStop(unresolved, stops, "pending:p1", 1)?.key).toBe("thread:T_late");
    expect(stepStop(unresolved, stops, "pending:p1", -1)?.key).toBe("thread:T_early");
    expect(stepStop([], stops, null, 1)).toBeNull();
  });

  it("knows a thread whose line left the diff", () => {
    const file = {
      path: "src/b.ts",
      hunks: [
        {
          header: "@@ -1,2 +1,2 @@",
          oldStart: 1,
          oldLines: 2,
          newStart: 1,
          newLines: 2,
          lines: [
            { kind: "context", content: "a", oldLine: 1, newLine: 1 },
            { kind: "del", content: "b", oldLine: 2, newLine: null },
            { kind: "add", content: "c", oldLine: null, newLine: 2 },
          ],
        },
      ],
    } as unknown as PrFile;
    expect(lineInDiff(file, "RIGHT", 2)).toBe(true);
    expect(lineInDiff(file, "LEFT", 2)).toBe(true);
    expect(lineInDiff(file, "RIGHT", 9)).toBe(false);
    expect(lineInDiff(file, "RIGHT", null)).toBe(false);
  });

  it("takes a comment's first readable line", () => {
    expect(excerpt("\n\n> quoted\nrest")).toBe("quoted");
    expect(excerpt("## Heading")).toBe("Heading");
    expect(excerpt("x".repeat(200), 10)).toBe(`${"x".repeat(9)}…`);
  });
});

describe("CommentNavigator", () => {
  it("lists unresolved, then pending, with resolved folded under a count", async () => {
    const user = userEvent.setup();
    setup();
    const groups = screen.getAllByRole("region").map((region) => region.getAttribute("aria-label"));
    expect(groups).toEqual(["Unresolved threads", "Pending in your review", "Resolved threads"]);

    const unresolved = within(screen.getByRole("region", { name: "Unresolved threads" }));
    const rows = unresolved.getAllByRole("button");
    expect(rows.map((row) => row.getAttribute("title"))).toEqual(["src/b.ts:9", "src/deep/a.ts:30", "src/deep/a.ts"]);
    expect(rows[0]).toHaveTextContent("2 replies");
    expect(rows[0]).toHaveTextContent("Why **this**?");
    expect(rows[2]).toHaveTextContent("Outdated");
    // The directories may be cut; the file name and line stay whole.
    expect(within(rows[1]).getByText("a.ts:30")).toBeInTheDocument();

    const resolvedToggle = screen.getByRole("button", { name: /Resolved 1/ });
    expect(resolvedToggle).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByTitle("src/b.ts:2")).not.toBeInTheDocument();
    await user.click(resolvedToggle);
    expect(screen.getByTitle("src/b.ts:2")).toHaveTextContent("Resolved");
  });

  it("jumps to the stop clicked, or pressed with the keyboard", async () => {
    const user = userEvent.setup();
    const { onJump, stops } = setup();
    await user.click(screen.getByTitle("src/deep/a.ts:4"));
    expect(onJump).toHaveBeenLastCalledWith(stops.find((stop) => stop.key === "pending:p1"));

    screen.getByTitle("src/b.ts:9").focus();
    await user.keyboard("{Enter}");
    expect(onJump).toHaveBeenLastCalledWith(stops.find((stop) => stop.key === "thread:T_early"));
  });

  it("says when there are no comments", () => {
    setup([]);
    expect(screen.getByText("No comments yet")).toBeInTheDocument();
  });
});
