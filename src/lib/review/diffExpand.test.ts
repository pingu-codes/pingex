import { describe, expect, it } from "vitest";
import { diffRows, expandAll, expandedRows } from "$lib/review/reviewPage";
import type { PrFile } from "$lib/types";

// Lines 5-6 changed (one replaced, one added) in a 12-line head.
const file = {
  path: "a.ts",
  oldPath: null,
  status: "modified",
  additions: 2,
  deletions: 1,
  patch: "",
  patchTruncated: false,
  blobSha: null,
  hunks: [
    {
      header: "@@ -4,3 +4,4 @@",
      oldStart: 4,
      oldLines: 3,
      newStart: 4,
      newLines: 4,
      lines: [
        { kind: "context", content: "l4", oldLine: 4, newLine: 4 },
        { kind: "del", content: "old5", oldLine: 5, newLine: null },
        { kind: "add", content: "l5", oldLine: null, newLine: 5 },
        { kind: "add", content: "l6", oldLine: null, newLine: 6 },
        { kind: "context", content: "l7", oldLine: 6, newLine: 7 },
      ],
    },
  ],
} as unknown as PrFile;
const head = Array.from({ length: 12 }, (_, index) => `l${index + 1}`);
const shape = (rows: ReturnType<typeof expandedRows>) =>
  rows.map((row) => (row.kind === "gap" ? `gap${row.hidden}` : row.kind === "hunk" ? "@@" : row.key));

describe("expandedRows", () => {
  it("offers gaps before and after the hunks before the file is read", () => {
    expect(shape(expandedRows(file, diffRows(file), null, new Map()))[0]).toBe("gap3");
    expect(shape(expandedRows(file, diffRows(file), null, new Map())).at(-1)).toBe("gapnull");
  });

  it("reveals lines from either end with old-side numbers offset", () => {
    const rows = expandedRows(file, diffRows(file), head, new Map([[0, { down: 0, up: 2 }], [1, { down: 2, up: 0 }]]));
    expect(shape(rows)).toEqual(["gap1", "x2", "x3", "@@", "h0l0", "h0l1", "h0l2", "h0l3", "h0l4", "x8", "x9", "gap3"]);
    const trailing = rows.find((row) => row.key === "x8");
    expect(trailing?.kind === "line" && trailing.line.oldLine).toBe(7);
  });

  it("expands the whole file and drops every gap", () => {
    const rows = expandedRows(file, diffRows(file), head, expandAll(file, head.length));
    expect(rows.some((row) => row.kind === "gap")).toBe(false);
    expect(rows.filter((row) => row.kind === "line" && row.side === "RIGHT")).toHaveLength(12);
  });
});
