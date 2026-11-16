import { render, screen, within } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import { describe, expect, it, vi } from "vitest";
import ReviewHeader from "$lib/review/ReviewHeader.svelte";
import { inboxPr, prDetail, prSummary } from "$lib/services/preview/factories";
import type { GitHubPerson, PrDetail } from "$lib/types";

const pr = inboxPr({ number: 412, title: "Harness driver trait", author: "ciaran" });

function setup(detail: PrDetail) {
  render(ReviewHeader, {
    backLabel: "Pull requests",
    repoName: "codex-custom",
    detail,
    number: 412,
    people: new Map<string, GitHubPerson>([["core", { login: "core", name: null, avatarUrl: null, isTeam: true }]]),
    drift: null,
    actions: createRawSnippet(() => ({ render: () => "<span></span>" })),
    prMenu: [],
    onPrMenu: vi.fn(),
    tab: "conversation",
    tabs: [{ value: "conversation", label: "Conversation" }],
    onTabChange: vi.fn(),
    filter: "all",
    filters: [{ value: "all", label: "All comments" }],
    onFilterChange: vi.fn(),
    changes: "all",
    onShowChanges: vi.fn(),
    viewedCount: 0,
    fileCount: 0,
    onExpandAll: vi.fn(),
    onCollapseAll: vi.fn(),
    reviewOpen: false,
    onToggleReview: vi.fn(),
    pendingCount: 0,
    shortcutsAnchor: () => null,
  });
}

const review = (author: string, state: string, at: string) => ({
  id: `${author}-${at}`,
  author,
  state,
  body: "",
  submittedAt: at,
});

describe("ReviewHeader", () => {
  it("shows GitHub's review decision and who reviewed, ringed by how, beside who is asked", () => {
    setup(
      prDetail(pr, {
        reviewDecision: "CHANGES_REQUESTED",
        reviewRequests: ["core"],
        reviews: [
          review("mira-k", "CHANGES_REQUESTED", "2026-11-05T10:00:00Z"),
          // A later comment doesn't take back the change request.
          review("mira-k", "COMMENTED", "2026-11-05T11:00:00Z"),
          review("jo-r", "APPROVED", "2026-11-05T12:00:00Z"),
          // The author replying in a thread is no reviewer.
          review("ciaran", "COMMENTED", "2026-11-05T13:00:00Z"),
        ],
      }),
    );

    expect(screen.getByText("Changes requested")).toBeInTheDocument();
    // Each by their initials until the avatar loads; who they are is on hover.
    const group = screen.getByRole("group", { name: "Reviewers" });
    const avatar = (initials: string) =>
      within(group).getByText(initials).closest("[data-scope='avatar'][data-part='root']");
    expect(avatar("MK")?.className).toContain("border-warning-500");
    expect(avatar("JR")?.className).toContain("border-success-500");
    expect(avatar("CO")?.className).toContain("border-dashed");
    expect(within(group).queryByText("CI")).toBeNull();
  });

  it("marks a merged PR Merged and a closed one Closed, without a review decision", () => {
    setup(prDetail(pr, { summary: { ...prSummary(pr), state: "MERGED" }, reviewDecision: "APPROVED" }));
    expect(screen.getByText("Merged")).toBeInTheDocument();
    expect(screen.queryByText("Approved")).toBeNull();
  });

  it("marks a closed draft Closed rather than Draft", () => {
    setup(prDetail({ ...pr, isDraft: true }, { summary: { ...prSummary({ ...pr, isDraft: true }), state: "CLOSED" } }));
    expect(screen.getByText("Closed")).toBeInTheDocument();
    expect(screen.queryByText("Draft")).toBeNull();
  });
});
