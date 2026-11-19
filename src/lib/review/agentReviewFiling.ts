// Where the sidebar files agent reviews. A review runs in a Review worktree
// that is gone once it ends, so its thread can't file by cwd. It files under
// the PR's own worktree row when one is drawn (a managed PR worktree, the
// stack worktree holding the PR, or my worktree on the PR's branch), else in
// its repository's Agent reviews group. A queued review has no thread yet
// and still gets a row, so the sidebar shows it waiting.
//
// Pure over the desk's reviews, the drawn worktree rows, the threads and the
// PR links, like `reviewFiling.ts`.

import type { AgentReview, PrLink, ThreadSummary, WorktreePurpose } from "$lib/types";
import { trimSlash } from "$lib/utils/path";

export interface AgentReviewRow {
  review: AgentReview;
  /** `null` while queued, or when the thread isn't loaded. */
  thread: ThreadSummary | null;
}

/** A row the sidebar draws that a review could file under. */
export interface ReviewPlace {
  path: string;
  /** The repository it belongs to. */
  repoDir: string;
  purpose: WorktreePurpose | null;
  /** The git branch it is on, when known. */
  branch: string | null;
}

export interface AgentReviewFiling {
  /** Rows by the path of the row that draws them: a worktree or a repository. */
  byPath: Record<string, AgentReviewRow[]>;
  /** Threads filed here; Reviews, nesting and project lists leave them out. */
  taken: Set<string>;
}

const active = (review: AgentReview) => review.status === "queued" || review.status === "running";

/** The drawn worktree row a review belongs under, or `null`. */
export function placeFor(review: AgentReview, places: ReviewPlace[]): ReviewPlace | null {
  const numbers = new Set(review.request.targets.map((target) => target.number));
  numbers.add(review.number);
  const headRef = review.request.targets.at(-1)?.headRef ?? null;
  const mine = places.filter((place) => trimSlash(place.repoDir) === trimSlash(review.repoDir));
  return (
    mine.find((place) => place.purpose?.kind === "managedPr" && place.purpose.number === review.number) ??
    mine.find((place) => place.purpose?.kind === "stack" && place.purpose.prs.some((pr) => numbers.has(pr.number))) ??
    mine.find((place) => place.purpose === null && headRef !== null && place.branch === headRef) ??
    null
  );
}

export function fileAgentReviews(
  reviewsByRepo: Record<string, AgentReview[] | undefined>,
  repositories: string[],
  places: ReviewPlace[],
  threads: Map<string, ThreadSummary>,
  links: Record<string, PrLink>,
): AgentReviewFiling {
  const drawnRepos = new Set(repositories.map(trimSlash));
  const byPath: Record<string, AgentReviewRow[]> = {};
  const taken = new Set<string>();
  for (const [repoDir, reviews] of Object.entries(reviewsByRepo)) {
    if (!reviews || !drawnRepos.has(trimSlash(repoDir))) continue;
    for (const review of reviews) {
      const thread = review.threadId ? (threads.get(review.threadId) ?? null) : null;
      if (!active(review)) {
        // A finished review stays while its thread does and its PR is open;
        // after that the thread files by cwd like any other.
        if (!thread) continue;
        if ((links[thread.id]?.closedAt ?? null) !== null) continue;
      }
      if (thread && taken.has(thread.id)) continue;
      const path = placeFor(review, places)?.path ?? repoDir;
      (byPath[path] ??= []).push({ review, thread });
      if (thread) taken.add(thread.id);
    }
  }
  for (const rows of Object.values(byPath)) {
    rows.sort((a, b) => Number(active(b.review)) - Number(active(a.review)) || b.review.createdAt - a.review.createdAt);
  }
  return { byPath, taken };
}

/** "Review #12", or "Stack review #10–#12" over several PRs. */
export function agentReviewLabel(review: AgentReview): string {
  const targets = review.request.targets;
  if (targets.length <= 1) return `Review #${review.number}`;
  return `Stack review #${targets[0].number}–#${targets.at(-1)?.number ?? review.number}`;
}

export type AgentReviewTone = "neutral" | "primary" | "success" | "warning" | "error";

/** The status pill: what it says, its tone and its tooltip. */
export function agentReviewStatus(
  review: AgentReview,
  now = Date.now(),
): { text: string; tone: AgentReviewTone; title: string } {
  switch (review.status) {
    case "queued":
      return { text: "Queued", tone: "neutral", title: "Waiting for a free slot (two run at a time)" };
    case "running": {
      if (!review.threadId) return { text: "Starting", tone: "primary", title: "Preparing its worktree" };
      const elapsed = review.startedAt !== null ? elapsedLabel(now - review.startedAt) : "";
      return { text: elapsed ? `Running ${elapsed}` : "Running", tone: "primary", title: "The agent is reviewing" };
    }
    case "failed":
      return { text: "Failed", tone: "error", title: review.error ?? "The review failed" };
    case "done":
      if (review.parseError) return { text: "No findings parsed", tone: "warning", title: review.parseError };
      return review.findings === 0
        ? { text: "No findings", tone: "success", title: "The agent found nothing to report" }
        : {
            text: `${review.findings} finding${review.findings === 1 ? "" : "s"}`,
            tone: "success",
            title: "Open the review to read them",
          };
  }
}

function elapsedLabel(ms: number): string {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  return `${Math.floor(minutes / 60)}h ${minutes % 60}m`;
}
