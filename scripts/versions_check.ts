import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";

/**
 * Fails when `docs/SUPPORTED_VERSIONS.md` has drifted from the mirror or from
 * the constants the app warns with (`src/lib/app/codexVersion.svelte.ts`).
 *
 *   bun run versions:check
 *
 * The mirror is read as it is; run `git fetch --tags` there first when
 * checking for a new release.
 */
// The mirror sits next to the main checkout; a worktree finds that through
// its common git directory.
const MAIN_CHECKOUT = dirname(
  execFileSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], {
    cwd: new URL(".", import.meta.url).pathname,
    encoding: "utf8",
  }).trim(),
);
const MIRROR = join(MAIN_CHECKOUT, "../codex-mirror/");
const DOC = new URL("../docs/SUPPORTED_VERSIONS.md", import.meta.url).pathname;
const CONSTANTS = new URL("../src/lib/app/codexVersion.svelte.ts", import.meta.url).pathname;

interface Row {
  tier: string;
  version: string;
  ref: string;
  commit: string;
}

function parseTable(markdown: string): Row[] {
  const rows: Row[] = [];
  for (const line of markdown.split("\n")) {
    const match = line.match(
      /^\|\s*\*\*(Unstable|Stable|Last stable)\*\*\s*\|[^|]*\|\s*`([^`]+)`[^|]*\|\s*`([^`]+)`\s*\|\s*`([0-9a-f]{40})`\s*\|/,
    );
    if (match) rows.push({ tier: match[1], version: match[2], ref: match[3], commit: match[4] });
  }
  return rows;
}

function git(...args: string[]): string {
  try {
    return execFileSync("git", ["-C", MIRROR, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  } catch (error) {
    const stderr = (error as { stderr?: string }).stderr?.trim();
    throw new Error(`git ${args.join(" ")}: ${stderr || String(error)}`);
  }
}

const problems: string[] = [];
const rows = parseTable(readFileSync(DOC, "utf8"));
for (const tier of ["Unstable", "Stable", "Last stable"]) {
  if (!rows.some((row) => row.tier === tier)) problems.push(`${tier}: no row in the tier table`);
}

for (const row of rows) {
  const ref = row.ref === "main" ? "origin/main" : row.ref;
  let actual: string;
  try {
    actual = git("rev-parse", `${ref}^{commit}`);
  } catch (error) {
    problems.push(`${row.tier}: ${error instanceof Error ? error.message : String(error)}`);
    continue;
  }
  if (actual !== row.commit)
    problems.push(`${row.tier}: table says ${row.commit.slice(0, 10)} but ${ref} is ${actual.slice(0, 10)}`);
  if (row.ref !== "main" && !row.ref.endsWith(row.version)) {
    problems.push(`${row.tier}: tag ${row.ref} does not match version ${row.version}`);
  }
}

// The newest stable tag upstream must be the one the table calls Stable.
const tags = git("tag", "--list", "rust-v0.*", "--sort=-v:refname")
  .split("\n")
  .filter((tag) => /^rust-v\d+\.\d+\.\d+$/.test(tag));
const stable = rows.find((row) => row.tier === "Stable");
if (stable && tags[0] && tags[0] !== stable.ref) {
  problems.push(`Stable: newest release tag in the mirror is ${tags[0]}, table says ${stable.ref}`);
}
const lastStable = rows.find((row) => row.tier === "Last stable");
if (stable && lastStable) {
  const previous = tags
    .slice(tags.indexOf(stable.ref) + 1)
    .find((tag) => tag.split(".")[1] !== stable.ref.split(".")[1]);
  if (previous && previous !== lastStable.ref) {
    problems.push(
      `Last stable: release before ${stable.ref} in the mirror is ${previous}, table says ${lastStable.ref}`,
    );
  }
}

// The banner's constants must be the table's versions.
const constants = readFileSync(CONSTANTS, "utf8");
const constant = (name: string) => constants.match(new RegExp(`export const ${name} = "([^"]+)"`))?.[1];
if (stable && constant("STABLE") !== stable.version) {
  problems.push(`STABLE in codexVersion.svelte.ts is ${constant("STABLE")}, table says ${stable.version}`);
}
if (lastStable && constant("LAST_STABLE") !== lastStable.version) {
  problems.push(
    `LAST_STABLE in codexVersion.svelte.ts is ${constant("LAST_STABLE")}, table says ${lastStable.version}`,
  );
}

if (problems.length > 0) {
  console.error("docs/SUPPORTED_VERSIONS.md is out of date:");
  for (const problem of problems) console.error(`  - ${problem}`);
  process.exit(1);
}
console.log(
  `docs/SUPPORTED_VERSIONS.md matches the mirror: ${rows.map((row) => `${row.tier} ${row.version}`).join(", ")}`,
);
