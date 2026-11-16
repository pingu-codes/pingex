<script lang="ts">
  import {
    AlertCircle,
    CheckCircle2,
    File as FileIcon,
    FolderOpen,
    FolderPlus,
    GitBranch,
    Loader,
    MessageSquare,
    Plus,
    RefreshCw,
    Search,
    Trash2,
    X,
  } from "@lucide/svelte";
  import { Tabs } from "@skeletonlabs/skeleton-svelte";
  import { listen } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount, untrack } from "svelte";
  import { eventMatchesHome } from "$lib/app/launch.svelte";
  import type { DetailTab } from "$lib/app/navigation.svelte";
  import TooltipAnchor from "$lib/components/TooltipAnchor.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import GitTab from "$lib/git/GitTab.svelte";
  import IntegrationsSection from "$lib/integrations/IntegrationsSection.svelte";
  import ReviewRules from "$lib/review/ReviewRules.svelte";
  import { commands } from "$lib/services/homeRouting";
  import { peekQuery, readFresh } from "$lib/services/queryCache.svelte";
  import { isTauri } from "$lib/services/tauri";
  import type { GitContext, Project, ProjectSource, WorkspaceSearchResults } from "$lib/types";
  import UsageSummary from "$lib/usage/UsageSummary.svelte";
  import { debounce } from "$lib/utils/debounce";
  import { errorMessage } from "$lib/utils/errors";
  import { relativeTime } from "$lib/utils/format";
  import { basename } from "$lib/utils/path";
  import { ensureGitStatus, gitStatusCache } from "$lib/worktrees/gitStatus.svelte";
  import ProjectIcon from "$lib/worktrees/ProjectIcon.svelte";
  import Worktrees from "$lib/worktrees/Worktrees.svelte";
  import { aheadBehindLabel, isDirty, statusSummary } from "$lib/worktrees/worktrees";
  import { isEmptyResults } from "./workspaceSearch";

  let {
    project,
    initialTab = "overview",
    projects = [],
    codexHome = null,
    onOpenThread,
    onNewThread,
    onNewThreadInDir,
    onManageWorkspace,
    onOpenInApp,
    onRevealInFinder,
    onReview,
    onRenameProject,
    onOpenProjectPath,
  }: {
    project: Project;
    initialTab?: DetailTab;
    projects?: Project[];
    codexHome?: string | null;
    onOpenThread: (threadId: string) => void;
    onNewThread?: (project: Project) => void;
    /** New thread with an exact directory as its cwd (a worktree). */
    onNewThreadInDir?: (cwd: string) => void;
    onManageWorkspace?: (project: Project) => void;
    onOpenInApp?: (path: string) => void;
    onRevealInFinder?: (path: string) => void;
    /** Opens the repository's Pull requests inbox. */
    onReview?: () => void;
    onRenameProject?: (path: string) => void;
    /** Open another project's details, e.g. a linked worktree's parent. */
    onOpenProjectPath?: (path: string, tab: DetailTab) => void;
  } = $props();

  // Keyed by project path in the parent, so the initial tab is read once.
  let tab = $state<DetailTab>(untrack(() => initialTab));
  let context = $state<GitContext | null>(null);
  let contextError = $state<string | null>(null);

  const isMultiProject = $derived(project.kind === "multiProject");
  const hasGit = $derived(!isMultiProject && context?.kind !== "none");
  const isLinked = $derived(context?.kind === "linked" && !!context.parentPath);
  /** Worktree operations act on the repository, which for a linked worktree is its parent. */
  const repoDir = $derived(isLinked && context?.parentPath ? context.parentPath : project.path);
  const status = $derived(gitStatusCache.byPath[project.path] ?? null);

  /** The Git and Worktrees tabs wait for this, so a cached one is shown at
   *  once and refreshed behind. */
  async function loadContext() {
    if (isMultiProject) return;
    const cached = peekQuery("gitContext", project.path);
    if (cached) context = cached;
    try {
      context = await readFresh("gitContext", project.path);
      contextError = null;
    } catch (cause) {
      if (!cached) contextError = errorMessage(cause);
    }
  }

  onMount(() => {
    void loadContext();
    if (!isMultiProject) ensureGitStatus(project.path);
  });

  // Tabs the context says do not apply fall back to the overview.
  $effect(() => {
    if (context && !hasGit && (tab === "git" || tab === "worktrees")) tab = "overview";
  });

  // The detail view is keyed by project path in the parent, so this component is
  // recreated when a different project opens; capturing the initial prop values is
  // intentional (and avoids resetting an in-progress edit when the project object
  // is replaced by a background refresh).
  let instructions = $state(untrack(() => project.instructions ?? ""));
  /** Instruction saves in flight; a count, since a slow one can overlap the next. */
  let instructionSaves = $state(0);
  const savingInstructions = $derived(instructionSaves > 0);
  let instructionsError = $state<string | null>(null);
  let sources = $state<ProjectSource[]>(untrack(() => project.sources ?? []));
  let sourceError = $state<string | null>(null);

  let query = $state("");
  let results = $state<WorkspaceSearchResults | null>(null);
  let searching = $state(false);
  // Monotonic token so a slow, stale response cannot overwrite a newer one.
  let generation = 0;

  // Background indexing (Rust) announces completion; refresh the source rows.
  $effect(() => {
    if (!isTauri()) return;
    const unlisten = listen<{ projectPath: string; codexHome?: string }>("sources://updated", (event) => {
      if (!eventMatchesHome(event.payload?.codexHome)) return;
      if (event.payload?.projectPath === project.path) void refreshSources();
    });
    return () => {
      void unlisten.then((off) => off());
    };
  });

  async function refreshSources() {
    try {
      sources = await commands.listProjectSources(project.path);
    } catch {
      // A failed refresh leaves the last-known rows in place.
    }
  }

  const saveInstructions = debounce((path: string, text: string) => {
    instructionSaves++;
    instructionsError = null;
    commands
      .saveProjectInstructions(path, text)
      .catch((cause) => {
        // Said out loud: "Saving…" vanishing used to read as saved.
        instructionsError = `Not saved: ${errorMessage(cause)}`;
      })
      .finally(() => {
        instructionSaves--;
      });
  }, 400);

  function onInstructionsInput(event: Event) {
    instructions = (event.target as HTMLTextAreaElement).value;
    saveInstructions(project.path, instructions);
  }

  async function attach(path: string, kind: "folder" | "file") {
    try {
      sources = await commands.addProjectSource(project.path, path, kind);
    } catch (cause) {
      sourceError = errorMessage(cause);
    }
  }

  async function addFolder() {
    sourceError = null;
    if (!isTauri()) {
      await attach(`${project.path}/preview-folder`, "folder");
      return;
    }
    const selection = await open({ directory: true, multiple: true, title: "Add source folder" });
    if (!selection) return;
    for (const path of Array.isArray(selection) ? selection : [selection]) {
      await attach(path, "folder");
    }
  }

  async function addFiles() {
    sourceError = null;
    if (!isTauri()) {
      await attach(`${project.path}/preview-file.md`, "file");
      return;
    }
    const selection = await open({ directory: false, multiple: true, title: "Add source files" });
    if (!selection) return;
    for (const path of Array.isArray(selection) ? selection : [selection]) {
      await attach(path, "file");
    }
  }

  async function removeSource(id: string) {
    try {
      sources = await commands.removeProjectSource(id, project.path);
    } catch (cause) {
      sourceError = errorMessage(cause);
    }
  }

  async function retrySource(id: string) {
    await commands.reindexSource(id).catch(() => {});
    await refreshSources();
  }

  const runSearch = debounce((value: string) => {
    const trimmed = value.trim();
    if (!trimmed) {
      // Supersede any search still in flight, or it lands after the clear.
      ++generation;
      results = null;
      searching = false;
      return;
    }
    const token = ++generation;
    searching = true;
    commands
      .searchWorkspace(project.path, trimmed, null, token)
      .then((response) => {
        // Drop stale responses (a newer query has since been issued).
        if (response.generation === generation) results = response;
      })
      .catch(() => {
        if (token === generation) results = null;
      })
      .finally(() => {
        if (token === generation) searching = false;
      });
  }, 200);

  function onQueryInput(event: Event) {
    query = (event.target as HTMLInputElement).value;
    runSearch(query);
  }

  function fileTitle(path: string, line?: number | null): string {
    return line ? `${project.path}/${path}:${line}` : `${project.path}/${path}`;
  }

  function openFile(path: string) {
    void commands.revealInFinder(`${project.path}/${path}`);
  }

  const sourceName = (source: ProjectSource) => basename(source.sourcePath);
</script>

<div class="h-full overflow-y-auto">
  <div class="mx-auto max-w-4xl px-6 py-8">
    <!-- Detail header -->
    <div class="flex items-start justify-between gap-4">
      <div class="min-w-0">
        <h1 class="truncate text-lg font-semibold tracking-[-0.02em]" title={project.name}>{project.name}</h1>
        <p class="mt-0.5 truncate font-mono text-xs text-surface-500" title={project.path}>{project.path}</p>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        {#if onRevealInFinder}
          <TooltipButton
            label="Reveal in Finder"
            onclick={() => onRevealInFinder?.(project.path)}
            aria-label="Reveal in Finder"
            class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
          >
            <FolderOpen size={15} />
          </TooltipButton>
        {/if}
        {#if onNewThread}
          <button onclick={() => onNewThread?.(project)} class="btn btn-sm preset-filled-primary-500">
            <Plus size={14} />
            New thread
          </button>
        {/if}
      </div>
    </div>

    {#if isLinked && context?.parentPath}
      <div
        class="mt-4 flex items-center gap-2 rounded-lg border border-primary-500/30 bg-primary-500/10 px-3 py-2 text-xs"
      >
        <ProjectIcon kind="worktree" purpose={project.purpose} size={14} />
        <span class="min-w-0 flex-1 truncate">
          {#if project.purpose?.kind === "stack"}
            This is the worktree of the stack "{project.purpose.name}" in
          {:else if project.purpose?.kind === "managedPr"}
            This is the worktree for PR #{project.purpose.number}
            of
          {:else}
            This is a worktree of
          {/if}
          <span class="font-mono" title={context.parentPath}>{basename(context.parentPath)}</span>
        </span>
        {#if onOpenProjectPath}
          <button
            type="button"
            onclick={() => onOpenProjectPath?.(context!.parentPath!, "worktrees")}
            class="btn btn-sm preset-tonal"
          >
            Open repository
          </button>
        {/if}
      </div>
    {/if}

    <Tabs value={tab} onValueChange={(details) => (tab = details.value as DetailTab)} class="mt-5">
      <Tabs.List>
        <Tabs.Trigger value="overview" class="btn-sm">Overview</Tabs.Trigger>
        {#if hasGit}
          <Tabs.Trigger value="git" class="btn-sm">
            Git
            {#if status && isDirty(status.counts)}
              <span
                class="ml-1 inline-block size-1.5 rounded-full bg-warning-500"
                aria-label="Uncommitted changes"
              ></span>
            {/if}
          </Tabs.Trigger>
          <Tabs.Trigger value="worktrees" class="btn-sm">Worktrees</Tabs.Trigger>
        {/if}
        <Tabs.Trigger value="sources" class="btn-sm">Sources</Tabs.Trigger>
        <Tabs.Trigger value="integrations" class="btn-sm">Integrations</Tabs.Trigger>
        <Tabs.Trigger value="usage" class="btn-sm">Usage</Tabs.Trigger>
        <Tabs.Indicator />
      </Tabs.List>
      <Tabs.Content value="integrations">
        {#if tab === "integrations"}
          <div class="mt-5"><IntegrationsSection projectPath={project.path} /></div>
        {/if}
      </Tabs.Content>
      <Tabs.Content value="usage">
        {#if tab === "usage"}
          <section class="mt-5 panel-card p-4">
            <h2 class="text-sm font-semibold">Token usage</h2>
            <p class="mt-1 text-xs text-surface-500">Every thread in this project, summed by category.</p>
            <div class="mt-4"><UsageSummary scope={{ kind: "project", path: project.path }} /></div>
          </section>
        {/if}
      </Tabs.Content>

      <Tabs.Content value="overview">
        {#if hasGit}
          <section class="panel-card p-4">
            <div class="flex items-center gap-2">
              <GitBranch size={15} class="text-primary-500" />
              {#if status}
                <span class="font-mono text-sm font-medium"
                  >{status.detached ? "detached HEAD" : (status.branch ?? "(no branch)")}</span
                >
                {#if status.upstream}
                  <span class="truncate text-[11px] text-surface-500">→ {status.upstream}</span>
                {/if}
                {#if aheadBehindLabel(status.ahead, status.behind)}
                  <span class="font-mono text-[11px] text-surface-500"
                    >{aheadBehindLabel(status.ahead, status.behind)}</span
                  >
                {/if}
                <span class="flex-1"></span>
                <span
                  class="text-xs {isDirty(status.counts)
                    ? "text-warning-600 dark:text-warning-400"
                    : "text-surface-500"}"
                  >{statusSummary(status.counts)}</span
                >
              {:else if contextError}
                <span class="text-xs text-error-500">{contextError}</span>
              {:else}
                <span class="text-xs text-surface-500">Reading Git status…</span>
              {/if}
            </div>
            <div class="mt-3 flex flex-wrap gap-2">
              <button type="button" onclick={() => (tab = "git")} class="btn btn-sm preset-tonal">Open Git</button>
              <button type="button" onclick={() => (tab = "worktrees")} class="btn btn-sm preset-tonal">
                Worktrees
              </button>
              {#if onReview}
                <button type="button" onclick={onReview} class="btn btn-sm preset-tonal">Pull requests</button>
              {/if}
            </div>
          </section>
        {/if}

        {#if hasGit}
          <ReviewRules repoDir={project.path} />
        {/if}

        {#if isMultiProject}
          <section class="mt-5 panel-card p-4">
            <div class="flex items-center justify-between gap-3">
              <h2 class="text-sm font-medium">Workspace members</h2>
              {#if onManageWorkspace}
                <button class="btn btn-sm preset-tonal" onclick={() => onManageWorkspace?.(project)}>
                  Edit members
                </button>
              {/if}
            </div>
            <p class="mt-1 text-xs text-surface-500">
              The hub is writable for notes and plans. Member aliases are the directories the agent edits.
            </p>
            <div class="mt-3 space-y-2">
              {#each project.members ?? [] as member (member.alias)}
                <div class="flex min-w-0 items-center gap-3 rounded-lg bg-surface-50-950 px-3 py-2 text-xs">
                  <span class="font-mono font-medium text-primary-600 dark:text-primary-400">{member.alias}</span>
                  <span class="min-w-0 flex-1 truncate text-surface-500" title={member.effectivePath}
                    >{member.effectivePath}</span
                  >
                  <span class="shrink-0 rounded-full bg-surface-200-800 px-2 py-0.5 text-[10px]"
                    >{member.isolated ? `isolated${member.branch ? ` · ${member.branch}` : ""}` : "direct"}</span
                  >
                  {#if !member.available}
                    <span class="shrink-0 text-error-500">unavailable</span>
                  {/if}
                </div>
              {/each}
            </div>
          </section>
        {/if}

        <!-- Instructions -->
        <div class="mt-6">
          <div class="mb-1.5 flex items-center gap-2">
            <h2 class="eyebrow">Instructions</h2>
            {#if savingInstructions}
              <span class="text-[10px] text-surface-500">Saving…</span>
            {:else if instructionsError}
              <span class="text-[10px] text-error-500" role="alert">{instructionsError}</span>
            {/if}
          </div>
          <textarea
            value={instructions}
            oninput={onInstructionsInput}
            rows="4"
            placeholder="Context Codex should keep in mind for every thread in this project…"
            aria-label="Project instructions"
            class="w-full resize-y rounded-xl border border-surface-200-800 bg-surface-100-900 px-3 py-2 text-sm outline-none placeholder:text-surface-500 focus:border-primary-500"
          ></textarea>
        </div>
      </Tabs.Content>

      {#if hasGit}
        <Tabs.Content value="git">
          {#if context}
            {#key context.dir}
              <GitTab dir={project.path} {context} onContextChanged={(next) => (context = next)} />
            {/key}
          {:else if contextError}
            <p class="text-xs text-error-500">{contextError}</p>
          {:else}
            <div class="placeholder h-24 animate-pulse rounded-xl"></div>
          {/if}
        </Tabs.Content>
        <Tabs.Content value="worktrees">
          {#if context}
            {#key repoDir}
              <Worktrees
                embedded
                {repoDir}
                repoName={basename(repoDir)}
                {projects}
                {codexHome}
                onOpenInApp={(path) => onOpenInApp?.(path)}
                onRevealInFinder={(path) => onRevealInFinder?.(path)}
                onNewThread={(cwd) => onNewThreadInDir?.(cwd)}
                {onReview}
                {onRenameProject}
              />
            {/key}
          {:else}
            <div class="placeholder h-24 animate-pulse rounded-xl"></div>
          {/if}
        </Tabs.Content>
      {/if}

      <Tabs.Content value="sources">
        <div class="flex items-center gap-2">
          <div class="flex min-w-0 flex-1 items-center gap-2 panel-card px-3 py-2">
            <Search size={15} class="shrink-0 text-surface-500" />
            <input
              value={query}
              oninput={onQueryInput}
              type="search"
              placeholder="Search project files and chats…"
              aria-label="Search workspace"
              class="min-w-0 flex-1 bg-transparent text-sm outline-none placeholder:text-surface-500"
            >
            {#if searching}
              <Loader size={14} class="shrink-0 animate-spin text-surface-500" />
            {/if}
          </div>
          <button onclick={addFiles} class="btn btn-sm preset-tonal">
            <FileIcon size={14} />
            Add files
          </button>
          <button onclick={addFolder} class="btn btn-sm preset-filled-primary-500">
            <FolderPlus size={14} />
            Add source
          </button>
        </div>
        {#if query.trim() && results}
          {#if isEmptyResults(results)}
            <div class="mt-3 empty-state py-8 text-sm">No matches for "{query.trim()}"</div>
          {:else}
            <div class="mt-3 space-y-4">
              {#if results.projectFiles.items.length > 0}
                <div>
                  <h3 class="mb-1.5 eyebrow">Project files</h3>
                  <div class="space-y-1">
                    {#each results.projectFiles.items as match (match.path + ":" + (match.lineNumber ?? "name"))}
                      <button
                        onclick={() => openFile(match.path)}
                        title={fileTitle(match.path, match.lineNumber)}
                        class="flex w-full items-center gap-2.5 rounded-lg border border-surface-200-800 bg-surface-100-900 px-3 py-2 text-left hover:preset-tonal"
                      >
                        <FileIcon size={14} class="shrink-0 text-surface-500" />
                        <div class="min-w-0 flex-1">
                          <div class="flex items-baseline gap-1.5">
                            <span class="truncate text-xs font-medium">{match.fileName}</span>
                            <span class="truncate text-[10px] text-surface-500"
                              >{match.path}{match.lineNumber ? `:${match.lineNumber}` : ""}</span
                            >
                          </div>
                          {#if match.preview}
                            <div class="truncate font-mono text-[11px] text-surface-600-400">{match.preview}</div>
                          {/if}
                        </div>
                      </button>
                    {/each}
                  </div>
                </div>
              {/if}

              {@render threadResults("Local chats", results.threads.items)}
              {@render threadResults("Thread messages", results.messages.items)}
            </div>
          {/if}
        {/if}

        <!-- Sources -->
        <div class="mt-6">
          <h2 class="mb-1.5 eyebrow">Sources</h2>
          {#if sourceError}
            <div class="mb-2 flex items-center gap-2 error-note">
              <span class="min-w-0 flex-1">{sourceError}</span>
              <TooltipButton
                label="Dismiss"
                onclick={() => (sourceError = null)}
                aria-label="Dismiss"
                class="btn-icon btn-icon-sm"
                ><X size={12} /></TooltipButton
              >
            </div>
          {/if}
          {#if sources.length === 0}
            <button onclick={addFolder} class="w-full empty-cta">
              Attach folders or files to make their contents searchable in this project.
            </button>
          {:else}
            <div class="space-y-1.5">
              {#each sources as source (source.id)}
                <div class="group/src flex items-center gap-3 panel-card px-3 py-2.5">
                  {#if source.kind === "folder"}
                    <FolderOpen size={16} strokeWidth={1.7} class="shrink-0 text-surface-500" />
                  {:else}
                    <FileIcon size={16} strokeWidth={1.7} class="shrink-0 text-surface-500" />
                  {/if}
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-sm font-medium" title={source.sourcePath}>{sourceName(source)}</div>
                    <div class="truncate text-[11px] text-surface-500">{source.sourcePath}</div>
                  </div>
                  <!-- Status badge -->
                  {#if source.status === "pending"}
                    <span class="flex shrink-0 items-center gap-1 text-[11px] text-surface-500">
                      <Loader size={12} class="animate-spin" />
                      Indexing…
                    </span>
                  {:else if source.status === "indexed"}
                    <TooltipAnchor
                      label={source.indexedAt ? `Indexed ${relativeTime(source.indexedAt)}` : "Indexed"}
                      class="flex shrink-0 items-center gap-1 text-[11px] text-success-600 dark:text-success-400"
                    >
                      <CheckCircle2 size={12} />
                      {source.docCount} {source.docCount === 1 ? "file" : "files"}
                    </TooltipAnchor>
                  {:else}
                    <TooltipButton
                      label={source.error ?? "Indexing failed"}
                      onclick={() => retrySource(source.id)}
                      class="flex shrink-0 items-center gap-1 text-[11px] text-error-500 hover:underline"
                    >
                      <AlertCircle size={12} />
                      Retry
                      <RefreshCw size={11} />
                    </TooltipButton>
                  {/if}
                  <TooltipButton
                    label="Remove source"
                    onclick={() => removeSource(source.id)}
                    aria-label="Remove source"
                    class="btn-icon btn-icon-sm shrink-0 text-surface-500 opacity-0 transition hover:text-error-500 focus:opacity-100 group-hover/src:opacity-100"
                  >
                    <Trash2 size={14} />
                  </TooltipButton>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </Tabs.Content>
    </Tabs>
  </div>
</div>

{#snippet threadResults(title: string, matches: { threadId: string; title: string }[])}
  {#if matches.length > 0}
    <div>
      <h3 class="mb-1.5 eyebrow">{title}</h3>
      <div class="space-y-1">
        {#each matches as match (match.threadId)}
          <button
            onclick={() => onOpenThread(match.threadId)}
            class="flex w-full items-center gap-2.5 rounded-lg border border-surface-200-800 bg-surface-100-900 px-3 py-2 text-left hover:preset-tonal"
          >
            <MessageSquare size={14} class="shrink-0 text-surface-500" />
            <span class="min-w-0 flex-1 truncate text-xs">{match.title}</span>
          </button>
        {/each}
      </div>
    </div>
  {/if}
{/snippet}
