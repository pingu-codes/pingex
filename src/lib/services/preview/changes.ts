// The Changes page in the browser preview: every thread works in a Stack
// worktree of `api` (two PRs, the upper one checked out, with staged and
// unstaged edits) and on a git branch of `web`. Each scope gets its own
// segments; diffs are made up per path.

import type { commands } from "$lib/bindings";
import type {
  ChangeSegment,
  ChangeSegmentFile,
  ChangesScope,
  PrFile,
  RepoChanges,
  ThreadChanges,
  WorkingSide,
} from "$lib/types";
import { addedFile } from "./factories";

type Commands = typeof commands;

const API = "/repos/api";
const WEB = "/repos/web";
const sha = (seed: string) => seed.repeat(40).slice(0, 40);

function listed(path: string, additions: number, deletions: number, status = "modified"): ChangeSegmentFile {
  return {
    path,
    oldPath: null,
    status,
    additions,
    deletions,
    binary: false,
    contentKey: `${path}:${additions}:${deletions}`,
  };
}

function segment(
  id: string,
  extra: Partial<ChangeSegment> & Pick<ChangeSegment, "label" | "baseLabel" | "files">,
): ChangeSegment {
  return {
    id,
    kind: "branch",
    branch: null,
    prNumber: null,
    baseSha: sha("b"),
    headSha: sha("c"),
    note: null,
    totalFiles: extra.files.length,
    truncated: false,
    additions: extra.files.reduce((sum, file) => sum + file.additions, 0),
    deletions: extra.files.reduce((sum, file) => sum + file.deletions, 0),
    ...extra,
  };
}

const API_PURPOSE: RepoChanges["purpose"] = {
  kind: "stack",
  repoDir: API,
  number: 7,
  name: "billing",
  baseRef: "main",
  prs: [
    { number: 41, title: "Ledger model", headRef: "billing/ledger" },
    { number: 42, title: "Charge customers", headRef: "billing/charge" },
  ],
};

function apiSegments(scope: ChangesScope): ChangeSegment[] {
  switch (scope) {
    case "thread":
      return [
        segment("thread", {
          kind: "thread",
          label: "This thread",
          branch: "billing/charge",
          baseLabel: "when this thread started",
          baseSha: sha("t"),
          headSha: sha("u"),
          files: [listed("src/billing/charge.ts", 4, 1), listed("notes/plan.md", 6, 0, "added")],
        }),
      ];
    case "status":
      return [
        segment("staged", {
          kind: "staged",
          label: "Staged",
          branch: "billing/charge",
          baseLabel: "HEAD",
          baseSha: sha("2"),
          headSha: null,
          files: [listed("src/billing/charge.ts", 4, 1)],
        }),
        segment("unstaged", {
          kind: "unstaged",
          label: "Unstaged",
          branch: "billing/charge",
          baseLabel: "the index",
          baseSha: sha("2"),
          headSha: null,
          files: [listed("notes/plan.md", 6, 0, "untracked")],
        }),
      ];
    case "unpushed":
      return [
        segment("unpushed", {
          kind: "unpushed",
          label: "Unpushed on billing/charge",
          branch: "billing/charge",
          baseLabel: "origin/billing/charge",
          baseSha: sha("1"),
          headSha: sha("2"),
          files: [listed("src/billing/charge.test.ts", 30, 0, "added")],
        }),
      ];
    case "branch":
      return [
        segment("branch", {
          label: "billing/charge · #42",
          branch: "billing/charge",
          prNumber: 42,
          baseLabel: "#41",
          baseSha: sha("1"),
          headSha: sha("2"),
          files: [listed("src/billing/charge.ts", 24, 3), listed("src/billing/charge.test.ts", 30, 0, "added")],
        }),
      ];
  }
}

function webSegments(scope: ChangesScope): ChangeSegment[] {
  if (scope !== "branch") return [];
  return [
    segment("branch", {
      label: "billing-ui",
      branch: "billing-ui",
      baseLabel: "origin/main",
      baseSha: sha("8"),
      headSha: sha("9"),
      files: [listed("src/routes/billing/+page.svelte", 40, 6)],
    }),
  ];
}

const ALL_SCOPES: ChangesScope[] = ["thread", "status", "unpushed", "branch"];

function repos(scope: ChangesScope): RepoChanges[] {
  return [
    {
      root: API,
      label: "api",
      branch: "billing/charge",
      headSha: sha("2"),
      inProgress: null,
      purpose: API_PURPOSE,
      segments: apiSegments(scope),
      error: null,
      note: null,
    },
    {
      root: WEB,
      label: "web",
      branch: "billing-ui",
      headSha: sha("9"),
      inProgress: null,
      purpose: null,
      segments: webSegments(scope),
      error: null,
      note: null,
    },
  ];
}

function modified(path: string, added: string[], removed: string[]): PrFile {
  const header = `@@ -1,${removed.length + 1} +1,${added.length + 1} @@`;
  const lines = [
    { kind: "context" as const, content: "// unchanged", oldLine: 1, newLine: 1 },
    ...removed.map((content, index) => ({ kind: "del" as const, content, oldLine: index + 2, newLine: null })),
    ...added.map((content, index) => ({ kind: "add" as const, content, oldLine: null, newLine: index + 2 })),
  ];
  return {
    path,
    oldPath: null,
    status: "modified",
    additions: added.length,
    deletions: removed.length,
    patch: [header, " // unchanged", ...removed.map((line) => `-${line}`), ...added.map((line) => `+${line}`)].join(
      "\n",
    ),
    patchTruncated: false,
    blobSha: null,
    hunks: [
      {
        header,
        oldStart: 1,
        oldLines: removed.length + 1,
        newStart: 1,
        newLines: added.length + 1,
        lines,
      },
    ],
  };
}

function patchFor(file: ChangeSegmentFile): PrFile {
  if (file.status === "added" || file.status === "untracked") {
    return addedFile(file.path, [`// ${file.path}`, "export const value = 1;"]);
  }
  return modified(
    file.path,
    ["export function charge(amount: number) {", "  return ledger.add(amount);", "}"],
    ["export function charge() {}"],
  );
}

function findSegment(root: string, base: string, head: string | null, side: WorkingSide | null = null) {
  return ALL_SCOPES.flatMap((scope) => repos(scope))
    .filter((repo) => repo.root === root)
    .flatMap((repo) => repo.segments)
    .find((entry) => entry.baseSha === base && entry.headSha === head && (side === null || entry.kind === side));
}

export const changesCommands = {
  gitThreadChanges: (_threadId, _cwd, scope): ThreadChanges => ({
    scope,
    repos: repos(scope),
    snapshotAt: scope === "thread" ? Math.floor(Date.now() / 1000) - 600 : null,
    readAt: Date.now(),
  }),
  gitSegmentDiff: (repoDir, baseSha, headSha) => ({
    files: (findSegment(repoDir, baseSha, headSha)?.files ?? []).map(patchFor),
    truncated: false,
  }),
  gitWorkingDiff: (repoDir, baseSha, side) => ({
    files: (findSegment(repoDir, baseSha, null, side)?.files ?? []).map(patchFor),
    truncated: false,
  }),
} satisfies {
  [K in "gitThreadChanges" | "gitSegmentDiff" | "gitWorkingDiff"]: (
    ...args: Parameters<Commands[K]>
  ) => Awaited<ReturnType<Commands[K]>>;
};
