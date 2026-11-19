import { describe, expect, it } from "vitest";
import { agentReviewLabel, agentReviewStatus, fileAgentReviews, type ReviewPlace } from "$lib/review/agentReviewFiling";
import { agentReview, inboxPr, threadSummary } from "$lib/services/preview/factories";
import type { AgentReview, PrLink, ThreadSummary } from "$lib/types";

const repo = "/repo";
const pr = inboxPr({ number: 12, title: "Feature", headRef: "octo/feature" });

function review(overrides: Partial<AgentReview> & Pick<AgentReview, "id">): AgentReview {
  return agentReview(repo, "octo/repo", pr, overrides);
}

function file(
  reviews: AgentReview[],
  places: ReviewPlace[] = [],
  threads: ThreadSummary[] = [],
  links: Record<string, PrLink> = {},
) {
  return fileAgentReviews({ [repo]: reviews }, [repo], places, new Map(threads.map((t) => [t.id, t])), links);
}

const managed: ReviewPlace = {
  path: "/wt/pr-12",
  repoDir: repo,
  purpose: { kind: "managedPr", repoDir: repo, number: 12 },
  branch: "pr/12",
};

describe("fileAgentReviews", () => {
  it("files a review under its PR's managed worktree", () => {
    const thread = threadSummary({ id: "t1", title: "t1", cwd: "/home/worktrees-review/repo/r1" });
    const filing = file([review({ id: "r1", status: "running", threadId: "t1" })], [managed], [thread]);
    expect(filing.byPath["/wt/pr-12"]?.map((row) => row.thread?.id)).toEqual(["t1"]);
    expect(filing.taken).toEqual(new Set(["t1"]));
  });

  it("files a review under the stack worktree that holds its PR", () => {
    const stack: ReviewPlace = {
      path: "/wt/stack",
      repoDir: repo,
      purpose: {
        kind: "stack",
        repoDir: repo,
        number: 3,
        name: "s",
        baseRef: "main",
        prs: [{ number: 12, title: "", headRef: "octo/feature" }],
      },
      branch: "octo/feature",
    };
    expect(Object.keys(file([review({ id: "r1" })], [stack]).byPath)).toEqual(["/wt/stack"]);
  });

  it("files a review under my plain worktree on the PR's branch", () => {
    const plain: ReviewPlace = { path: "/wt/mine", repoDir: repo, purpose: null, branch: "octo/feature" };
    expect(Object.keys(file([review({ id: "r1" })], [plain]).byPath)).toEqual(["/wt/mine"]);
  });

  it("falls back to the repository when the PR has no worktree row", () => {
    const other: ReviewPlace = { ...managed, purpose: { kind: "managedPr", repoDir: repo, number: 99 } };
    expect(Object.keys(file([review({ id: "r1" })], [other]).byPath)).toEqual([repo]);
  });

  it("shows a queued review before it has a thread", () => {
    const filing = file([review({ id: "r1" })]);
    expect(filing.byPath[repo]).toEqual([{ review: expect.objectContaining({ id: "r1" }), thread: null }]);
    expect(filing.taken.size).toBe(0);
  });

  it("drops a finished review once its PR closes or its thread is gone", () => {
    const thread = threadSummary({ id: "t1", title: "t1" });
    const closed = { t1: { closedAt: 5 } as PrLink };
    expect(file([review({ id: "r1", status: "done", threadId: "t1" })], [], [thread], closed).byPath).toEqual({});
    expect(file([review({ id: "r1", status: "done", threadId: "gone" })]).byPath).toEqual({});
  });

  it("puts active reviews first, then the newest", () => {
    const threads = ["a", "b", "c"].map((id) => threadSummary({ id, title: id }));
    const filing = file(
      [
        review({ id: "old", status: "done", threadId: "a", createdAt: 1 }),
        review({ id: "new", status: "done", threadId: "b", createdAt: 3 }),
        review({ id: "run", status: "running", threadId: "c", createdAt: 2 }),
      ],
      [],
      threads,
    );
    expect(filing.byPath[repo]?.map((row) => row.review.id)).toEqual(["run", "new", "old"]);
  });

  it("leaves repositories the sidebar doesn't draw alone", () => {
    const filing = fileAgentReviews({ "/other": [review({ id: "r1" })] }, [repo], [], new Map(), {});
    expect(filing.byPath).toEqual({});
  });
});

describe("labels", () => {
  it("names a single and a stack review", () => {
    expect(agentReviewLabel(review({ id: "r" }))).toBe("Review #12");
    const stack = review({ id: "s" });
    stack.request.targets = [{ ...stack.request.targets[0], number: 10 }, stack.request.targets[0]];
    expect(agentReviewLabel(stack)).toBe("Stack review #10–#12");
  });

  it("says where a run is", () => {
    expect(agentReviewStatus(review({ id: "q" })).text).toBe("Queued");
    expect(agentReviewStatus(review({ id: "s", status: "running" })).text).toBe("Starting");
    expect(agentReviewStatus(review({ id: "r", status: "running", threadId: "t", startedAt: 0 }), 125_000).text).toBe(
      "Running 2m",
    );
    expect(agentReviewStatus(review({ id: "d", status: "done", findings: 1 })).text).toBe("1 finding");
    expect(agentReviewStatus(review({ id: "p", status: "done", parseError: "bad" })).text).toBe("No findings parsed");
    expect(agentReviewStatus(review({ id: "f", status: "failed", error: "boom" }))).toMatchObject({
      text: "Failed",
      title: "boom",
    });
  });
});
