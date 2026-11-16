import { render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ChecksTab from "$lib/review/ChecksTab.svelte";
import { commands } from "$lib/services/homeRouting";
import type { PrCheck } from "$lib/types";

vi.mock("$lib/services/homeRouting", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/services/homeRouting")>();
  return {
    ...actual,
    commands: { ...actual.commands, reviewChecks: vi.fn(), openExternalUrl: vi.fn(async () => null) },
  };
});

const reviewChecks = vi.mocked(commands.reviewChecks);
const openExternalUrl = vi.mocked(commands.openExternalUrl);

const T0 = Date.parse("2026-11-16T10:00:00Z");
const at = (seconds: number) => new Date(T0 + seconds * 1000).toISOString();

function check(name: string, bucket: string, extra: Partial<PrCheck> = {}): PrCheck {
  return {
    name,
    workflow: "CI",
    bucket,
    state: bucket.toUpperCase(),
    description: null,
    link: null,
    startedAt: at(0),
    completedAt: bucket === "pending" ? null : at(75),
    ...extra,
  };
}

const MIXED: PrCheck[] = [
  check("lint", "pass"),
  check("docs", "skipping", { startedAt: null, completedAt: null }),
  check("build", "pending"),
  check("unit", "fail", { description: "3 tests failed in the review suite", link: "https://ci.example/unit" }),
  check("vercel", "pass", { workflow: null }),
  check("deploy", "pass", { workflow: "Release", completedAt: at(3725) }),
  check("e2e", "cancel"),
];

function setup(overrides: Record<string, unknown> = {}) {
  const props = {
    repoDir: "/repo",
    number: 7,
    headSha: "aaa",
    checks: { total: 7, passing: 3, failing: 1, pending: 1 },
    logs: null,
    busy: false,
    onLoadLogs: vi.fn(),
    onRerun: vi.fn(async () => {}),
    ...overrides,
  };
  const view = render(ChecksTab, props);
  return { ...view, props, user: userEvent.setup() };
}

const rowNames = (section: HTMLElement) =>
  within(section)
    .getAllByRole("listitem")
    .map((row) => row.getAttribute("aria-label"));

beforeEach(() => {
  vi.clearAllMocks();
  vi.spyOn(Date, "now").mockReturnValue(T0 + 125_000);
});

describe("ChecksTab", () => {
  it("groups by workflow, failing first, with checks outside a workflow last", async () => {
    reviewChecks.mockResolvedValue(MIXED);
    setup();

    const sections = await screen.findAllByRole("region");
    expect(sections.map((section) => section.getAttribute("aria-label"))).toEqual(["CI", "Release", "Other checks"]);
    expect(rowNames(sections[0])).toEqual([
      "unit: Failed",
      "build: Running",
      "lint: Passed",
      "docs: Skipped",
      "e2e: Cancelled",
    ]);
    expect(rowNames(sections[2])).toEqual(["vercel: Passed"]);
    expect(within(sections[0]).getAllByRole("img", { name: "Failed" })).toHaveLength(1);
  });

  it("shows durations, running time and a truncated description", async () => {
    reviewChecks.mockResolvedValue(MIXED);
    setup();

    const unit = await screen.findByRole("listitem", { name: "unit: Failed" });
    expect(within(unit).getByText("1m 15s")).toBeInTheDocument();
    const description = within(unit).getByText("3 tests failed in the review suite");
    expect(description).toHaveAttribute("title", "3 tests failed in the review suite");
    expect(description).toHaveClass("truncate");

    expect(
      within(screen.getByRole("listitem", { name: "build: Running" })).getByText("running for 2m 05s"),
    ).toBeInTheDocument();
    expect(within(screen.getByRole("listitem", { name: "deploy: Passed" })).getByText("62m 05s")).toBeInTheDocument();
    expect(screen.getByRole("listitem", { name: "docs: Skipped" }).textContent).not.toMatch(/\d+s/);
  });

  it("opens a check's link outside the app", async () => {
    reviewChecks.mockResolvedValue(MIXED);
    const { user } = setup();

    await user.click(await screen.findByRole("button", { name: "Open unit" }));
    expect(openExternalUrl).toHaveBeenCalledWith("https://ci.example/unit");
    expect(screen.queryByRole("button", { name: "Open lint" })).toBeNull();
  });

  it("shows placeholders while loading, then the empty state", async () => {
    let answer: (checks: PrCheck[]) => void = () => {};
    reviewChecks.mockReturnValue(new Promise((resolve) => (answer = resolve)));
    setup({ checks: null });

    expect(await screen.findByRole("status", { name: "Loading checks" })).toBeInTheDocument();
    answer([]);
    expect(await screen.findByText("No checks on this pull request")).toBeInTheDocument();
    expect(screen.queryByRole("status", { name: "Loading checks" })).toBeNull();
  });

  it("says why the list failed and reads it again on retry", async () => {
    reviewChecks.mockRejectedValueOnce(new Error("gh: rate limited")).mockResolvedValue(MIXED);
    const { user } = setup();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Couldn't load the checks");
    expect(alert).toHaveTextContent("gh: rate limited");
    await user.click(within(alert).getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("listitem", { name: "unit: Failed" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("reads the list again after a re-run and when the head moves", async () => {
    reviewChecks.mockResolvedValue(MIXED);
    const { user, props, rerender } = setup();
    await screen.findByRole("listitem", { name: "unit: Failed" });
    expect(reviewChecks).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "Re-run failed checks" }));
    expect(props.onRerun).toHaveBeenCalledOnce();
    await waitFor(() => expect(reviewChecks).toHaveBeenCalledTimes(2));

    reviewChecks.mockResolvedValue([check("unit", "pending")]);
    await rerender({ headSha: "bbb" });
    expect(await screen.findByRole("listitem", { name: "unit: Running" })).toBeInTheDocument();
    expect(reviewChecks).toHaveBeenCalledTimes(3);
  });
});
