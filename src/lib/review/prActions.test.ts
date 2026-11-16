import { describe, expect, it } from "vitest";
import type { MenuEntry } from "$lib/components/actionMenu";
import { mergeConfirm, mergeEntries, mergeMethod, type PrMenuContext, prMenuEntries } from "$lib/review/prActions";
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
  const context = (fields: Partial<PrMenuContext> = {}): PrMenuContext => ({
    state: "open",
    isDraft: false,
    baseRef: "main",
    merge: mergeEntries(options({})),
    canUpdateBranch: false,
    agentReviewHint: null,
    running: null,
    ...fields,
  });
  const ids = (entries: MenuEntry[]) => entries.flatMap((entry) => ("id" in entry ? [entry.id] : []));
  const find = (entries: MenuEntry[], id: string) => entries.find((entry) => "id" in entry && entry.id === id);

  it("offers an open PR every action, with the merge methods the repository allows", () => {
    const entries = prMenuEntries(
      context({ merge: mergeEntries(options({ rebase: false, defaultMethod: "squash" })) }),
    );
    expect(ids(entries)).toEqual(["agentReview", "merge", "draft", "edit", "reviewers", "retarget", "close"]);
    const merge = find(entries, "merge");
    expect(merge?.kind === "submenu" && merge.entries.map((entry) => "id" in entry && entry.id)).toEqual([
      "merge:squash",
      "merge:merge",
    ]);
  });

  it("offers a draft Mark ready instead of Convert to draft, and no merge until then", () => {
    const entries = prMenuEntries(context({ isDraft: true }));
    expect(ids(entries)).toContain("ready");
    expect(ids(entries)).not.toContain("draft");
    expect(find(entries, "merge")).toMatchObject({ disabled: true, title: "Mark it ready for review first" });
  });

  it("offers Update branch from its base only when asked to", () => {
    expect(ids(prMenuEntries(context()))).not.toContain("updateBranch");
    expect(find(prMenuEntries(context({ canUpdateBranch: true })), "updateBranch")).toMatchObject({
      label: "Update branch from main",
    });
  });

  it("offers a closed PR Reopen and a merged one only its edit, never Merge or Close", () => {
    expect(ids(prMenuEntries(context({ state: "closed" })))).toEqual(["reopen", "edit"]);
    expect(ids(prMenuEntries(context({ state: "merged" })))).toEqual(["edit"]);
  });

  it("holds Merge until the repository's methods are read", () => {
    expect(find(prMenuEntries(context({ merge: null })), "merge")).toMatchObject({ disabled: true });
    expect(find(prMenuEntries(context({ merge: [] })), "merge")).toMatchObject({
      disabled: true,
      title: "The repository allows no merge method",
    });
  });

  it("says what is running, and starts nothing else meanwhile", () => {
    const entries = prMenuEntries(context({ running: "updateBranch", canUpdateBranch: true }));
    expect(find(entries, "updateBranch")).toMatchObject({ label: "Updating branch…", disabled: true });
    expect(find(entries, "close")).toMatchObject({ disabled: true });
    expect(find(entries, "merge")).toMatchObject({ disabled: true });
    expect(find(prMenuEntries(context({ running: "merge" })), "merge")).toMatchObject({ label: "Merging…" });
  });

  it("holds Start agent review until the PR is checked out", () => {
    expect(find(prMenuEntries(context({ agentReviewHint: "Check out first" })), "agentReview")).toMatchObject({
      disabled: true,
      title: "Check out first",
    });
  });
});

describe("mergeConfirm", () => {
  it("says what the method does to which git branches, and confirms with the method's name", () => {
    expect(mergeConfirm({ number: 412, headRef: "feat/x", baseRef: "main" }, "squash")).toMatchObject({
      title: "Merge #412?",
      body: "Squashes feat/x into one commit on main, on GitHub. Nothing merges if the PR has commits you haven't seen.",
      confirmLabel: "Squash and merge",
    });
  });
});
