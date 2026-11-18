import { afterEach, describe, expect, it, vi } from "vitest";
import type { ChangeSegment, ChangeSegmentFile, RepoChanges, ThreadChanges } from "$lib/types";
import {
  pickSegment,
  RefreshScheduler,
  scopeFor,
  segmentFiles,
  segmentKey,
  totals,
  viewedKey,
  workingSide,
} from "./changesPage";

function file(path: string, extra: Partial<ChangeSegmentFile> = {}): ChangeSegmentFile {
  return {
    path,
    oldPath: null,
    status: "modified",
    additions: 1,
    deletions: 0,
    binary: false,
    contentKey: `blob-${path}`,
    ...extra,
  };
}

function segment(id: string, extra: Partial<ChangeSegment> = {}): ChangeSegment {
  return {
    id,
    kind: id === "unstaged" || id === "staged" ? id : "branch",
    label: id,
    branch: null,
    prNumber: null,
    baseLabel: "origin/main",
    baseSha: "b".repeat(40),
    headSha: id === "unstaged" || id === "staged" ? null : "h".repeat(40),
    note: null,
    files: [],
    totalFiles: 0,
    truncated: false,
    additions: 0,
    deletions: 0,
    ...extra,
  };
}

function repo(root: string, segments: ChangeSegment[]): RepoChanges {
  return {
    root,
    label: root,
    branch: null,
    headSha: null,
    inProgress: null,
    purpose: null,
    segments,
    error: null,
    note: null,
  };
}

function changes(...repos: RepoChanges[]): ThreadChanges {
  return { scope: "status", repos, snapshotAt: null, readAt: 0 };
}

describe("pickSegment", () => {
  const status = changes(
    repo("/api", [segment("staged", { files: [file("a.ts")] }), segment("unstaged", { files: [file("b.ts")] })]),
    repo("/web", [segment("unstaged", { files: [file("a.ts")] })]),
  );

  it("opens on the first segment", () => {
    expect(pickSegment(status, null)?.segment.id).toBe("staged");
  });

  it("keeps the chosen segment across reads, by repository and id", () => {
    expect(pickSegment(status, segmentKey("/web", "unstaged"))?.repo.root).toBe("/web");
    expect(pickSegment(status, "unstaged")?.repo.root).toBe("/api");
    // Gone: falls back rather than showing nothing.
    expect(pickSegment(status, segmentKey("/api", "thread"))?.segment.id).toBe("staged");
  });

  it("finds the segment holding a file it was opened on", () => {
    expect(pickSegment(status, null, "b.ts")?.segment.id).toBe("unstaged");
  });

  it("has nothing to pick when nothing changed", () => {
    expect(pickSegment(changes(repo("/api", [])), null)).toBeNull();
    expect(pickSegment(null, null)).toBeNull();
  });
});

describe("scopes", () => {
  it("reads This thread, else the Git view chosen", () => {
    expect(scopeFor("thread", "unpushed")).toBe("thread");
    expect(scopeFor("git", "unpushed")).toBe("unpushed");
    expect(scopeFor("git", "status")).toBe("status");
  });

  it("reads Staged and Unstaged from git status, the rest by SHAs", () => {
    expect(workingSide(segment("staged"))).toBe("staged");
    expect(workingSide(segment("unstaged"))).toBe("unstaged");
    expect(workingSide(segment("thread", { kind: "thread" }))).toBeNull();
    expect(workingSide(null)).toBeNull();
  });
});

describe("segmentFiles", () => {
  it("keeps the listing's order and marks files the diff left out", () => {
    const listed = segment("unstaged", {
      files: [file("z.ts"), file("new.ts", { status: "untracked" }), file("big.bin")],
    });
    const patched = [
      {
        path: "new.ts",
        oldPath: null,
        status: "added",
        additions: 1,
        deletions: 0,
        patch: "+x",
        hunks: [],
        patchTruncated: false,
        blobSha: null,
      },
      {
        path: "z.ts",
        oldPath: null,
        status: "modified",
        additions: 1,
        deletions: 0,
        patch: "+y",
        hunks: [],
        patchTruncated: false,
        blobSha: null,
      },
    ];
    const files = segmentFiles(listed, patched);
    expect(files.map((entry) => entry.path)).toEqual(["z.ts", "new.ts", "big.bin"]);
    expect(files[1].status).toBe("added");
    expect(files[2].patchTruncated).toBe(true);
    // Before the diff lands, nothing claims to be cut.
    expect(segmentFiles(listed, undefined).every((entry) => !entry.patchTruncated)).toBe(true);
  });
});

describe("viewedKey", () => {
  it("changes when the file's contents do", () => {
    const at = segment("unstaged");
    expect(viewedKey("/api", at, file("a.ts"))).toBe(viewedKey("/api", at, file("a.ts")));
    expect(viewedKey("/api", at, file("a.ts", { contentKey: "other" }))).not.toBe(viewedKey("/api", at, file("a.ts")));
    expect(viewedKey("/web", at, file("a.ts"))).not.toBe(viewedKey("/api", at, file("a.ts")));
  });
});

describe("totals", () => {
  it("counts a file once per repository however many segments hold it", () => {
    const summary = totals(
      changes(
        repo("/api", [
          segment("pr:1", { files: [file("a.ts")], additions: 3, deletions: 1 }),
          segment("unstaged", { files: [file("a.ts"), file("b.ts")], additions: 2, deletions: 0 }),
        ]),
        repo("/web", [segment("branch:x", { files: [file("a.ts")], additions: 1, deletions: 1 })]),
      ),
    );
    expect(summary).toEqual({ files: 3, additions: 6, deletions: 2 });
  });
});

describe("RefreshScheduler", () => {
  afterEach(() => vi.useRealTimers());

  it("waits for a quiet spell, but never past the longest wait", () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    const run = vi.fn();
    const scheduler = new RefreshScheduler(run, 750, 3000);
    scheduler.poke();
    vi.advanceTimersByTime(500);
    scheduler.poke();
    vi.advanceTimersByTime(500);
    expect(run).not.toHaveBeenCalled();
    vi.advanceTimersByTime(300);
    expect(run).toHaveBeenCalledTimes(1);

    // Non-stop pokes still read every three seconds.
    for (let tick = 0; tick < 10; tick++) {
      scheduler.poke();
      vi.advanceTimersByTime(400);
    }
    expect(run).toHaveBeenCalledTimes(2);
    scheduler.dispose();
    vi.advanceTimersByTime(5000);
    expect(run).toHaveBeenCalledTimes(2);
  });
});
