# Changes page

What a thread has changed, and what git says about the repositories it works
in, laid out like a pull request's files, for agents that commit, hop between
the git branches of a stack, and work across a multi-project workspace. It
replaces the thread's right-panel Changes view and its Outputs view.
Vocabulary: **Changes page**, **Change segment** and **Start snapshot** in
`GLOSSARY.md`.

## Why the old panel failed

- It diffed the thread's directory against `HEAD` in the main worktree, so it
  went blank once the agent committed.
- In a linked worktree it compared with whatever the main worktree had
  checked out, not the PR's base.
- In a workspace it diffed the hub, a folder of links, so git failed and no
  member repository was shown.
- From a subdirectory, the root-relative and cwd-relative paths it read
  disagreed.
- It saw only the git branch checked out.
- Outputs listed only the edits a harness reported, so a shell edit, a
  checkout or a rebase never showed.

The first version of this page fixed those, then defaulted to each git branch
against its base. In a PR or stack worktree that is the whole PR, every time,
and the overview merged every segment into one list. Its "This thread"
compared branch tips, which every worktree of a repository shares, so a peer's
commit in another worktree showed as this thread's. Hence the two tabs below,
and a snapshot of the working tree instead of branch tips.

## Reading

`src-tauri/src/changes/` builds the page from three commands:
- `git_thread_changes(thread_id, cwd, scope)` lists the segments.
- `git_segment_diff(repo, base, head)` reads a segment's patches by SHA (two
  commits, or two trees).
- `git_working_diff(repo, base, side)` reads one side of `git status`: the
  index against `HEAD` (staged), or the working tree against the index,
  untracked files included (unstaged).

**Repositories.** A workspace thread reads every member's effective path; any
other thread reads its directory. Each path resolves to its worktree's top
level, and every read runs from there, so paths are root-relative. A folder
outside git is skipped, and the page shows the edits the harness reported
instead.

**This thread.** The Start snapshot is recorded before a thread's first turn
in each repository: at `start_thread` and at each `start_turn`, waiting at most
two seconds, never failing the turn (`changes/snapshot.rs`).
- `changes/start_tree.rs` builds it in a throwaway index (`GIT_INDEX_FILE` in
  the git dir): `read-tree HEAD`, then `update-index` with only the files that
  differ from `HEAD`, untracked ones included, then `write-tree`. The
  repository's own index is never written or locked.
- Files over 1 MiB are left out (they stay at `HEAD` in the tree) and named.
  Past 2000 changed files the rest are left out too, and the page says so.
- The tree is pinned as a commit under
  `refs/pingex/threads/<thread>/<hash of root>` so gc keeps it, recorded in
  `thread_start_trees`, and dropped with the thread.
- Reading builds the working tree's tree the same way, leaving out the files
  the snapshot left out, and lists the two-tree diff as one segment. A commit,
  a checkout or a shell edit all count; what was already dirty, and other
  worktrees' commits, do not.
- A thread from before snapshots falls back to the commit its start tips or PR
  link name, and says changes already there then can show. With neither, the
  page says the start is recorded from the next turn.

**Git.** Three views of the checked-out git branch:
- **Working tree**: a Staged and an Unstaged segment, as `git status` splits
  them. An empty side is left out.
- **Unpushed**: the branch against its upstream; with none, against the
  remote's default branch, saying the branch is on no remote.
- **Branch vs base**: the branch against the base its PR would pick. In a Stack
  worktree on one of the stack's git branches, that is the PR below (the bottom
  PR against the stack's base). Otherwise the PR's base, the PR found by number
  for a managed PR worktree or a PR link, else by head ref, both in the last
  inbox read. With no PR, the remote's default branch. On the default branch
  itself, its upstream.

**Choosing the base.** Every segment with a head carries a base for which the
straight `base..head` diff is the answer, so its listing and patches are keyed
by SHA and cached. Content keys (blob ids, or `hash-object` for the working
tree) reset a file's Viewed mark when it changes again.

## Page

- **Route.** The page is a top-level view, `view.changes` with `threadId`
  and an optional scope, opened from the overview's Changes rows, Open Changes
  and `/diff` (which opens on Git → Working tree). Back returns to the thread.
- **Tabs.** This thread | Git, and under Git: Working tree | Unpushed | Branch
  vs base. The page remembers both per thread and opens on This thread.
- **Overview.** The thread's floating menu lists the same read, toggled
  between This thread and Git (the working tree); Open Changes and each row
  open the page on the scope shown.
- **Layout.** A segment rail grouped by repository, the review page's
  `FileRail`, and `FileDiff` for each file.
- **Keys.** It shares the review page's keys: j/k walk segments, [ and ] walk
  files, v marks a file viewed, c comments, ⌘↵ sends.
- **Notes.** Selected lines take a note or a suggested change. The notes
  become one message, grouped by repository and segment with `path:lines` and
  the quoted lines, sent through the thread's session. If the agent is
  working, the message queues and the agent gets it after the turn; it never
  steers, because not every harness can and the lines may still move.

## Staying current

The page holds the thread's session, so it sees items live:
- Each `fileChange` or `commandExecution` item that finishes marks the
  overview stale. Reads are coalesced: 750 ms after the last change, at most
  3 s after the first.
- While a turn runs and the window is visible, it also re-reads every 5 s,
  which catches subagents and background processes.
- A finished turn, window focus and Pingex's own git commands mark it stale,
  as for every local read.
- The Staged and Unstaged patches are read again only when their listing's
  content keys change. This thread's patches follow its tree id, which changes
  only when a file does.

There is no filesystem watcher. A watcher is unreliable across a WSL Host and
would need gitignore filtering. Polling git through `host.command` works on
every Host, and costs a handful of processes per repository per read.

## Known gaps

- A repository the agent works in outside its directory and the workspace
  members (a sibling clone it `cd`s into) is not shown.
- This thread counts everything that changed the working tree since the
  snapshot: a pull, a peer session editing the same folder, or switching git
  branches all show as this thread's changes.
- A file that grows past 1 MiB during the thread stays at its `HEAD` contents
  on both sides, so it is named as left out rather than shown.
- Each read of This thread writes loose blobs for changed files (identical
  contents are shared); git's gc collects them.
- Notes live in memory per thread and are lost on restart.
