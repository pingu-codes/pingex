# Pingex

A desktop frontend for agent CLIs, Codex first and Claude Code next. This
glossary covers the terms Pingex uses for the harnesses it drives and for its
relationship with the Codex versions it runs against.

## Language

**Harness**:
An agent CLI Pingex drives. Codex over its app-server protocol, Claude Code
over its stdio stream-json protocol, or any agent through the Agent Client
Protocol. The app never branches on which one; it asks the Driver.
_Avoid_: backend, provider, agent (the thing inside the harness), engine

**Home**:
One harness's config directory: `CODEX_HOME` for Codex, `CLAUDE_CONFIG_DIR`
or `~/.claude` for Claude Code, maki's fixed `~/.config/maki`, on one Host. A conversation keeps its Home;
changing the default affects new conversations.
_Avoid_: account, workspace (already the multi-project hub), config dir (fine in code, not in prose)

**Profile**:
The projects, Homes and sidebar organization a Pingex window shares. A Profile
can contain Windows and WSL projects together while keeping separate accounts.
_Avoid_: home (a Profile contains Homes), instance, session

**Host**:
Where a project's files and harness processes run, either this computer or
one WSL distribution. Each project has a fixed Host, and every member of a
multi-project workspace must share that Host.
_Avoid_: machine, remote, target, platform (the OS Pingex is built for), environment

**Driver**:
The Rust implementation of the harness interface (`Driver` trait) for one
harness: `ClaudeDriver`, and one `AcpDriver` per ACP harness. Codex still runs
through `CodexSession`, outside the trait. Owns the child processes and
translates the wire into `HarnessEvent`s.
_Avoid_: adapter (that is what the ACP projects call theirs), session, client

**ACP spec**:
What one ACP harness needs beyond the protocol (`AcpSpec`): how to launch it,
how to check its login, its models and modes, and the habits of its wire the
translator must know. maki is the first. A new ACP harness is a `HarnessKind`
and an ACP spec.
_Avoid_: agent spec, profile, adapter

**Native session id**:
A harness's own id for a conversation when the harness picks it (ACP's
`session/new`), stored beside the Pingex thread id. Claude's session id is the
thread id, so it has none.
_Avoid_: external id, remote id

**Capability**:
Something a Driver can do beyond the required core (chat, streaming, tool
items, approvals, interrupt, resume and list, model and effort). Either
declared by the driver at construction or probed once and its refusal
remembered. The UI hides what is absent. Feature is the probed half, kept
under that name inside the Codex driver.
_Avoid_: flag, feature flag, version gate, support level

**Goal**:
An objective a thread keeps working towards across turns (`/goal`). Codex
owns it — the app sets, pauses, caps and clears it over `thread/goal/*` and
shows what Codex reports back. Codex-only today.
_Avoid_: task, mission, loop

**Goal event**:
One change to a thread's Goal: set, edited, budget changed, a status move
(paused, resumed, complete, …) or cleared. Codex keeps no goal history and
deletes a goal on clear, so the journal records these itself
(`storage/goals.rs`) and the transcript draws each as a marker where it
happened: inside the turn it came in, or between turns. Spend alone is not a
Goal event.
_Avoid_: goal item, goal log

**Steer**:
A message sent into the turn that is running, which the agent reads at its
next step without stopping (Codex `turn/steer`). Enter steers while a turn
runs; Tab queues instead. A steer Codex declines (a review or compaction
turn, or one that just ended) is queued; one the turn ended without reading
goes back to the composer. A Capability.
_Avoid_: inject, interject, send now (that stops the turn first)

**Background terminal**:
A command that outlives the step or turn that started it — a dev server, a
watcher. Codex keeps it alive past turn end and Stop; it ends when it exits
or the user stops it from the Processes list. A Capability.
_Avoid_: background job, daemon, detached process

**Token budget**:
The cap on a Goal's spend, in tokens. Codex counts every turn it drives
against it and parks the goal as `budgetLimited` once reached; raising or
lifting the cap lets it carry on. Set from the goal banner or
`/goal budget <tokens>`.
_Avoid_: quota, limit (that is the account's rate limit), cost cap

**Usage row**:
What one turn cost, as stored: the wire token figures, the harness's cost
where it gives one, and the Attribution of those tokens. One per turn per
thread, rewritten as the turn's reports arrive; summed for a project or a
Home.
_Avoid_: usage record, token log, billing entry

**Attribution**:
A turn's tokens split across the usage categories — system prompt, skills,
the user's messages, tool use, replies, reasoning. Input tokens are shared
out by the Context composition, so the prompt-side categories are estimates
(marked ≈); replies and reasoning are exact.
_Avoid_: breakdown (the view, not the split), allocation, apportionment

**Context composition**:
What a thread's context window holds right now, by category. Estimated from
the journaled items and the measured context size, or reported by the
harness where it can say (Claude Code's `get_context_usage`).
_Avoid_: context usage (the meter's single figure), context map

**Prompt part**:
One named contributor to the System prompt slice of a Context composition —
the base instructions, an AGENTS.md file, skills instructions, permissions,
environment, memory, the compaction summary, tool definitions. Exact where the
harness reports it (Claude), ≈ estimated where the app sizes the harness's own
record of the text (Codex's rollout file). The parts always add up to the slice.
_Avoid_: section (Codex's world-state word), component, category (the slice
it sits inside)

**Memory store**:
One directory of memories a harness keeps in a Home: Codex's
`$CODEX_HOME/memories`, or one Claude Code project's `projects/<slug>/memory`.
A store may have a `MEMORY.md` index that the harness loads first.
_Avoid_: memory bank, memory folder

**Memory entry**:
One file in a Memory store, shown with the title and description its
frontmatter or first line gives, and a kind (`index`, `summary`, `rollout`,
`skill`, or the type a Claude memory declares).
_Avoid_: note, memory (on its own, which means the feature)

**Opening row**:
The one Usage row a thread gets for usage that happened before the ledger
could see it: what a replayed running total exceeds the stored rows by,
booked unattributed under `turn_id = "_opening"`.
_Avoid_: backfill, catch-up row, legacy usage

**Draft**:
A thread view's unsent conversation. It has a place to start (a project, a
temporary or permanent worktree, a workspace) but no thread until its first
message, `/review` or `/goal` creates one (`thread/draftThread.svelte.ts`).
_Avoid_: new thread (it is not one yet), pending thread

**Version**:
One of the texts a user message has had. Editing a message never rewrites
it: the edit becomes a new Version, shown under the message as `‹ 2 / 3 ›`,
and every Version keeps the replies that followed it.
_Avoid_: revision, edit (the act, not the result), history

**Branch**:
The thread a Version lives in. Editing forks the thread strictly before the
edited message's turn and sends the new text on the fork; Pingex records the
fork in `thread_branches` and keeps it out of the sidebar. Turn ids survive a
fork, so the original turn's id names the whole group of Versions. Wherever
git's branches could be meant (the Review desk is full of them), say
"git branch" for those and keep "Branch" for this.
_Avoid_: fork (the operation that makes one), child thread, side question (a different hidden thread)

**Root thread**:
The thread at the top of a family of Branches — the one the sidebar lists and
highlights whichever Branch is on show. Opening it lands on the most recently
active Branch.
_Avoid_: parent (a Branch's parent may itself be a Branch), main thread

**Unadded worktree**:
A linked Git worktree of a sidebar repository that was never added to the
sidebar as a project of its own. With worktree nesting on, it shows as a muted
child row under its repository and holds the threads whose cwd is inside it;
starting a thread there does not add it.
_Avoid_: ghost project, unregistered project

**Codex**:
The upstream CLI (`codex`) whose `app-server` subcommand Pingex spawns and
talks JSON-RPC to. One of the harnesses.
_Avoid_: backend, server (ambiguous with the app-server child and the MCP servers Codex hosts)

**Claude Code**:
The `claude` CLI, driven with `-p --input-format stream-json --output-format
stream-json --permission-prompt-tool stdio`. One of the harnesses. One
process is one session.
_Avoid_: Claude (the model), the SDK (Pingex does not use the Node SDK)

**Tier**:
One of the three Codex versions Pingex aims to support at a time: Unstable,
Stable and Last stable. Recorded in `docs/SUPPORTED_VERSIONS.md`.

**Unstable**:
Upstream Codex `main`, as mirrored in `../codex-mirror`. A source build of it
reports version `0.0.0`.
_Avoid_: nightly, HEAD, mirror (the mirror is where it lives, not what it is)

**Stable**:
The latest tagged Codex release; the version Pingex is written and tested against.
_Avoid_: current, latest

**Last stable**:
The tagged release before Stable. Supported so a user one release behind is
not broken.
_Avoid_: previous, legacy, N-1

**Feature**:
An app-server API that some supported tiers lack, tried once per Codex child
and remembered as present or refused. The probed half of a Capability,
specific to the Codex driver.
_Avoid_: flag, capability check, version gate, feature flag

**Review desk**:
The part of Pingex for other people's and your own pull requests: an inbox
per repository, stacks, file-by-file review with human and agent comments,
and the checkouts a PR needs. Designed in the "Pingex review desk" canvas.
_Avoid_: PR view, review panel (the older single-PR review screen)

**Inbox**:
A repository's open pull requests as of its last sync, with their review,
check and thread state, and what changed since the sync before.
_Avoid_: PR list, notifications

**Repository account**:
The GitHub account a repository's pull requests are read and written as, and
so whose PRs count as "mine" in its Inbox. You can pin one for a repository.
Otherwise it is the signed-in account that owns the repository, if there is
one, and the Global account if not.
_Avoid_: viewer (in prose; the Inbox's `viewer` is who GitHub answered as), user

**Global account**:
The account `gh` itself is using, in Pingex and in a terminal. Changing it
changes both, and every repository without a Repository account of its own
follows it.
_Avoid_: default account, active user

**Seen head**:
The head commit of a pull request that the reviewer last marked as seen.
"Changes since you last looked" is measured from it, and it stays readable
after the author force-pushes.
_Avoid_: last reviewed commit, read marker

**Stack**:
An ordered chain of pull requests, each based on the head of the one below
it, as GitHub records it. Pingex reads a Stack and never infers one from
branch names.
_Avoid_: chain, train, dependent PRs

**Check out**:
The one way a pull request gets onto disk: an explicit action that puts a lone PR
in its **PR worktree**, or a Stack's PR, or the Stack itself, in its **Stack
worktree**. A PR is either checked out or not; work that needs the code waits
for it ("Check out first"). When the git branch is already checked out
somewhere, Check out offers to adopt that worktree (**Adopted worktree**).
_Avoid_: step up, checkout step, create worktree

**Update** (a checkout):
Bringing a checked-out PR level with its head on GitHub, when the user asks:
the PR's worktree, or for a Stack's PR every git branch of the stack and the
**Stack worktree**. Update only fast-forwards. A worktree with uncommitted
changes, commits the PR lacks, another branch checked out or a rebase stopped
stays where it is, and the reason shows where Update is offered. Update also
moves an **Adopted worktree**, which Pingex never moves on its own. Each inbox
sync fetches the new heads so the checkout can say how far behind it is.
_Avoid_: pull (Pingex never merges), sync (the inbox's word), refresh

**PR worktree**:
The worktree a lone pull request is checked out in, at its head, where agents
and people can build, run and commit. Your own same-repository PR goes on its
git branch, where a plain `git push` updates it. Anyone else's, or a fork, goes
on `pr/<n>` with no upstream, and reaches the PR only through a confirmed push.
Pingex makes it under the repository's worktree directory, locks it, and
removes it once the PR has closed and it holds no work (ADR 0008).
_Avoid_: review checkout, managed worktree (every one Pingex makes is), temp worktree

**Stack worktree**:
The one worktree a **Stack**'s open PRs are checked out in, on one of its git
branches, with a local branch for each open PR. Checking out any of the stack's
PRs checks out the stack. Switching PR switches its branch, once no thread runs
there, and is refused with changes or a rebase going on. Pingex removes it once
every PR of the stack has closed and it holds no work. When the `gh stack`
extension is installed, it tracks the stack there too.
_Avoid_: stack checkout (that's the action), per-PR stack worktree

**Adopted worktree**:
A worktree Check out found the PR's git branch already checked out in, and that
the user chose to use as the PR's (or the Stack's) worktree, the main clone
included. It stays the user's: Pingex never switches its branch or removes it,
and brings it up to date only when the user presses **Update**; cleanup only
forgets it.
_Avoid_: existing worktree, imported worktree

**Position** (in a **Stack**):
A pull request's place in its stack, counted from the bottom among the open
PRs: 1 is the PR on the stack's base, so "the first PR" is position 1. Shown as
"2 of 3" on inbox rows, the Stack page and the composer's Worktree context pill.
_Avoid_: layer, level, depth, index

**Worktree purpose**:
What Pingex knows a worktree is for: a **PR worktree** and its PR, or a
**Stack worktree** and its stack. It picks the worktree's icon and tooltip in
the sidebar and the Worktrees list, where only someone else's PR on `pr/<n>`
shows as a PR worktree; any other worktree has none. A stack's is remembered when
its worktree is found or made (`stack_worktrees`), so it can lag until the
stack is next read; git still decides where a stack lives.
_Avoid_: worktree kind, worktree type

**Worktree context**:
What a new thread's first message tells the agent about the worktree it starts
in, when that worktree has a **Worktree purpose**: the stack's GitHub number,
its PRs by **Position** with each one's branch and base, that it holds only for
that stack, and to put each change on the PR it belongs to; or whose PR a
managed worktree holds and not to push. On by default, switched off per draft in the composer.
It follows the user's words inside `<worktree_context>` and shows as a folded
chip, so it works on every harness and never titles the thread.
_Avoid_: PR context, stack prompt

**Changes page**:
A thread's page of what changed, in two tabs. **This thread** is what the working
tree holds now that it did not at the thread's **Start snapshot**. **Git** is what
git says, as the working tree (staged and unstaged), what is unpushed, or the
checked-out git branch against its base.
_Avoid_: changes panel, outputs, diff view

**Change segment**:
One part of a **Changes page**, per repository: this thread's changes, the staged or
the unstaged changes, the unpushed commits, or the git branch against its base. Notes
left on its lines name the segment they belong to.
_Avoid_: section, range, slice

**Start snapshot**:
A repository's whole working tree (untracked files included, ignored and very large
files not) as a git tree, recorded the first time a thread works in that repository
and pinned so git keeps it. "This thread" compares the working tree with it.
_Avoid_: start tips (the older, branch-tip record), baseline, start commit (that is a
**PR link**'s)

**Agent review**:
A review of a pull request, or of a whole Stack as one run, by an agent. It
runs as its own thread on any harness, in a Review worktree, and is filed
under the PR (a stack's top). The sidebar lists it as "Review #N" under the
PR's worktree, or the repository's Agent reviews group, from the moment it
is queued. Its results come back as Findings.
_Avoid_: AI review, bot review, "Ask Codex" (the older composer pre-fill)

**Review worktree**:
The throwaway worktree one Agent review runs in, detached at the head under
review. Pingex makes it when the run starts and removes it, with anything the
agent left there, when the run ends (ADR 0009). No PR has to be checked out.
_Avoid_: temporary worktree (that is a thread's, on a `codex/tmp-*` branch), PR worktree

**Extra instructions**:
What the reviewer typed in Start review for one Agent review, on top of its
focus areas. They hold for that run and its re-runs, unlike a Review rule.
_Avoid_: review instructions, review rule

**Finding**:
One issue an Agent review reports, at a file and line, with a severity. Only
the reviewer sees it until they add it to their Pending review; they can also
dismiss it with a reason.
_Avoid_: suggestion (GitHub's word for a proposed code change), comment

**Review rule**:
A kind of Finding the reviewer asked agents to skip in one repository
("Skip this kind of finding in <repository>"). Pingex stores it, never the
repository's files, and every later Agent review's prompt carries it.
_Avoid_: review instructions (those are the repository's own AGENTS.md or CLAUDE.md)

**Pending review**:
The reviewer's unsubmitted review of one pull request: drafted comments,
replies, suggestions and accepted Findings, a summary and a verdict, posted
to GitHub in one submission. It survives reloads and restarts.
_Avoid_: draft (alone), batch

**PR under review**:
One pull request open on the review page, from opening it to submitting the
review. It follows the PR's head: each new head re-reads the viewed marks,
keeps an empty Pending review on it, and re-reads "changes since" the Seen
head when they are showing. It fetches the PR's refs before any read by SHA,
and a submission posts the Pending review, then marks the head as the Seen
head, then re-reads the PR (`review/prUnderReview.svelte.ts`).
_Avoid_: review session (a session is a harness's), review page state

**Stack under work**:
One Stack open on the Stack page, from reading it to restacking, pushing and
editing it. It asks before any change and re-reads after each one, and a
stopped restack stays until it is continued or aborted
(`stack/stackUnderWork.svelte.ts`).
_Avoid_: stack session, stack page state

**Diff reading**:
Reading a page of diffs file by file: which file is being read, the folds, the
viewed marks, the selected lines, and keeping the reader's place when the
layout moves. The review page and the Changes page share it
(`review/diffReading.svelte.ts`).
_Avoid_: file navigation, scroll state

**PR link**:
What a thread records about the pull request it is about: the repository and
PR number, plus the worktree, git branch and commit it started on. Every PR
thread starts in the PR's worktree and is linked as it starts, before its
first turn; a thread whose link can't be written is deleted. The PR decides
where the thread is grouped; the worktree decides where it runs.
_Avoid_: PR association, thread tag

**Browser use**:
An agent driving the user's own Chrome (their profile, sign-ins and tabs)
through Pingex's DevTools connection to it. Pingex never launches a browser
of its own for this. Codex reaches it through the `pingex_browser` dynamic
tools; raw CDP is the fallback for what those tools do not cover.
_Avoid_: computer use (driving the whole desktop), automation browser, headless browser

**Owned tab**:
A tab a thread may drive: one it opened, or one the user handed over (by
approving `take`, or by dragging it into the thread's Pingex group). Tabs a
thread does not own are invisible to it.
_Avoid_: claimed tab, controlled tab, agent tab

**Pingex group**:
The Chrome tab group holding one thread's Owned tabs, kept by the Pingex
Browser Helper extension. Being in the group is ownership: dragging a tab
out takes it back from the agent, dragging one in shares it.
_Avoid_: tab group (alone; the user has their own), workspace

**Site grant**:
Permission for one thread to visit a site (a host, covering its
subdomains). The first visit asks; "Always allow" makes it a grant for every
thread in the profile. It holds against navigations started by page
JavaScript too.
_Avoid_: origin permission, allowlist

**Full browser access**:
A per-thread grant to reach beyond Owned tabs: listing every tab, every
site's cookies, and raw CDP on the browser target.
_Avoid_: admin mode, unrestricted mode
