import { describe, expect, it } from "vitest";
import { mergeEntries, mergeMethod, prMenuEntries } from "$lib/review/prActions";
import type { MergeOptions } from "$lib/types";

const options = (fields: Partial<MergeOptions>): MergeOptions => ({
  mergeCommit: true,
  squash: true,
  rebase: true,
  defaultMethod: "merge",
  ...fields,
});

describe("mergeEntries", () => {
  it("lists every allowed method, the repository's default first", () => {
    expect(mergeEntries(options({ defaultMethod: "rebase" })).map((entry) => entry.method)).toEqual([
      "rebase",
      "merge",
      "squash",
    ]);
  });

  it("leaves out what the repository does not allow, and reads back through mergeMethod", () => {
    const entries = mergeEntries(options({ mergeCommit: false, rebase: false, defaultMethod: "squash" }));
    expect(entries).toEqual([{ id: "merge:squash", label: "Squash and merge", method: "squash" }]);
    expect(mergeMethod(entries[0].id)).toBe("squash");
  });

  it("does not put first a default the repository no longer allows", () => {
    const entries = mergeEntries(options({ mergeCommit: false, defaultMethod: "merge" }));
    expect(entries.map((entry) => entry.method)).toEqual(["squash", "rebase"]);
  });
});

describe("prMenuEntries", () => {
  it("keeps the three merge methods in its Merge submenu", () => {
    const merge = prMenuEntries(false)[0];
    expect(merge.kind === "submenu" && merge.entries.map((entry) => "id" in entry && entry.id)).toEqual([
      "merge:merge",
      "merge:squash",
      "merge:rebase",
    ]);
  });
});
