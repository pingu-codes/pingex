# Feature specifications

Implementation-oriented specs for the standalone Tauri/Svelte app. Each names
the behavior, the integration point and the target UI. Full ChatGPT
conversation history, account billing and consumer-chat features are out of
scope.

## Kept for reference

These are implemented; the specs stay because code and docs cite them or they
record design decisions.

- [Integrations](03-integrations.md)
- [Git worktrees and desktop handoff](12-git-worktrees-and-handoffs.md)
- [Harnesses: Claude Code and ACP alongside Codex](13-harnesses.md)
- [Message versions](14-message-versions.md)
- [Usage](15-usage.md)
- [Memories](16-memories.md)

## In progress

- [Review desk](17-review-desk.md): inbox, Stack page, review page, agent reviews and stack writes built; polish in progress
- [Changes page](18-changes-page.md): a thread's changes by repository, stack PR and branch

## Deferred

Not planned for now. Don't treat these as pending work unless asked.

- [Scheduled tasks](06-scheduled-tasks.md)
- [Browser and computer use](07-browser-and-computer-use.md)
- [Voice](08-voice.md)

## Implemented, spec removed

Homepage (00), settings and configuration (01), project sources and search
(02), remote connections (04), pull-request review (05), quick chat and
hotkeys (09), attachments and media (10), history search and pagination (11).
Their one-paragraph specs are in git history.
