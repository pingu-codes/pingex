<script lang="ts">
  import { ArrowLeft, RefreshCw, X } from "@lucide/svelte";
  import { untrack } from "svelte";
  import {
    addWorktreeProject,
    focusSession,
    menuAction,
    moveSidebarItem,
    newFolder,
    openSubagent,
    openWorkspaceDialog,
    renameProjectAt,
    resetOrder,
    slashCommand,
    threadCreated,
  } from "$lib/app/actions.svelte";
  import {
    addProject,
    addRepository,
    appData,
    applyData,
    projectForCwd,
    projects,
    refresh,
  } from "$lib/app/appData.svelte";
  import { expectedCwdFor, handoff, movedToWorktree } from "$lib/app/handoff.svelte";
  import {
    browseForHome,
    chooseHome,
    codexBinary,
    codexHome,
    init,
    launch,
    removeHome,
    setBinary,
    switchHome,
  } from "$lib/app/launch.svelte";
  import { startApp } from "$lib/app/listeners.svelte";
  import {
    backLabel,
    currentProject,
    detailProject,
    focusProjectPath,
    goBack,
    goHome,
    newThread,
    newThreadInDir,
    openChanges,
    openMemories,
    openParentThread,
    openProjectDetail,
    openPullRequests,
    openReview,
    openStackPage,
    openThread,
    openThreadById,
    openThreadInCwd,
    openVersion,
    openWorktrees,
    reviewRepo,
    selectedThreadInfo,
    view,
  } from "$lib/app/navigation.svelte";
  import VersionBanner from "$lib/app/VersionBanner.svelte";
  import ChangesPage from "$lib/changes/ChangesPage.svelte";
  import DialogHost from "$lib/components/DialogHost.svelte";
  import RefreshIcon from "$lib/components/RefreshIcon.svelte";
  import TooltipButton from "$lib/components/TooltipButton.svelte";
  import { inboxes, needsYouByRepo, startInboxSync, syncInbox } from "$lib/inbox/inboxStore.svelte";
  import { workHandlers } from "$lib/inbox/inboxWork";
  import PullRequestsView from "$lib/inbox/PullRequestsView.svelte";
  import HomePage from "$lib/layout/HomePage.svelte";
  import HomePicker from "$lib/layout/HomePicker.svelte";
  import SettingsView from "$lib/layout/SettingsView.svelte";
  import Sidebar from "$lib/layout/Sidebar.svelte";
  import MemoriesView from "$lib/memories/MemoriesView.svelte";
  import ProjectDetail from "$lib/panels/ProjectDetail.svelte";
  import EmptyInbox from "$lib/repositories/EmptyInbox.svelte";
  import { agentReviewHandlers } from "$lib/review/inboxAgentReviews";
  import ReviewView from "$lib/review/ReviewView.svelte";
  import { prPlace } from "$lib/review/reviewPage";
  import { commands } from "$lib/services/homeRouting";
  import { closeSettings, openSettings, settingsNav } from "$lib/services/settingsNav.svelte";
  import StackPage from "$lib/stack/StackPage.svelte";
  import ToastHost from "$lib/ToastHost.svelte";
  import AuthRecoveryPill from "$lib/thread/AuthRecoveryPill.svelte";
  import { rootThreadId } from "$lib/thread/messageVersions";
  import ThreadDebugPopover from "$lib/thread/ThreadDebugPopover.svelte";
  import ThreadHeader from "$lib/thread/ThreadHeader.svelte";
  import ThreadView from "$lib/thread/ThreadView.svelte";
  import { can } from "$lib/utils/capabilities";
  import { dragRegion } from "$lib/utils/dragRegion";
  import { loadSize, resizeHandle } from "$lib/utils/resize";

  let sidebarWidth = $state(loadSize("layout.sidebarWidth", 280, 200, 480));

  const thread = $derived(selectedThreadInfo());
  const project = $derived(currentProject());
  const review = $derived(reviewRepo());
  const detail = $derived(detailProject());

  startApp();
  init();

  // Repositories with an inbox: each top-level folder (worktrees share
  // their repository's). Add repository gives them a record of their own.
  const inboxRepos = $derived(
    projects()
      .filter((candidate) => candidate.kind === "folder")
      .map((candidate) => ({ path: candidate.path, name: candidate.name })),
  );
  startInboxSync(() => inboxRepos.map((repo) => repo.path));
  $effect(() => {
    const dirs = inboxRepos.map((repo) => repo.path);
    untrack(() => {
      for (const dir of dirs) if (!inboxes[dir]) void syncInbox(dir);
    });
  });
  const inboxPath = $derived(view.inboxPath ?? inboxRepos[0]?.path ?? null);
</script>

{#if launch.phase === "picker" && launch.state}
  <div class="h-screen min-h-140" data-tauri-drag-region use:dragRegion>
    <HomePicker
      launchState={launch.state}
      busy={launch.busy}
      error={launch.error}
      distros={launch.distros}
      onSelect={chooseHome}
      onBrowse={browseForHome}
      onRemove={removeHome}
      onSetBinary={setBinary}
      onOpenNewWindow={(path, host) => void commands.openHomeWindow(path, host)}
    />
  </div>
{:else if launch.phase === "loading"}
  <div class="grid h-screen min-h-[560px] place-items-center bg-surface-50-950">
    <RefreshCw size={20} class="animate-spin text-surface-500" />
  </div>
{:else}
  <main class="flex h-screen min-h-[560px] overflow-hidden bg-surface-50-950 text-surface-950-50">
    <div class="relative h-full shrink-0" style="width: {sidebarWidth}px">
      <Sidebar
        projects={projects()}
        account={appData.data?.account ?? null}
        sideQuestions={appData.data?.sideQuestions ?? []}
        sections={appData.data?.sections ?? []}
        sectionsSupported={appData.data?.sectionsSupported ?? false}
        selectedThread={rootThreadId(view.threadId, appData.data?.threadBranches ?? []) ?? view.threadId}
        loading={appData.loading}
        onAddProject={addProject}
        onAddRepository={addRepository}
        onAddWorkspace={() => openWorkspaceDialog()}
        onSelectThread={openThread}
        onNewThread={newThread}
        onGoHome={goHome}
        onOpenSettings={() => openSettings("general")}
        onOpenMemories={openMemories}
        memoriesOpen={view.memories}
        onOpenPullRequests={(path) => openPullRequests(path ?? null)}
        onOpenReview={(repoDir, number) => {
          const target = projectForCwd(repoDir);
          if (target) openReview(target, number);
        }}
        pullRequestsOpen={view.pullRequests || view.stackRepo !== null || view.reviewPr !== null}
        needsYou={needsYouByRepo()}
        onMenuAction={menuAction}
        sidebarLayout={appData.data?.sidebarLayout}
        onNewFolder={() => newFolder("", null)}
        onMoveItem={moveSidebarItem}
        onSessionFocus={focusSession}
        onResetOrder={resetOrder}
        onSelectArchived={(archived) => openThreadInCwd(archived.id, archived.cwd)}
        onUnarchived={applyData}
        onOpenWorktrees={openWorktrees}
        currentProject={project}
        onOpenSearchResult={(item) => openThreadInCwd(item.id, item.cwd)}
        unfiledThreads={appData.data?.unfiledThreads ?? []}
        onNewThreadInDir={newThreadInDir}
        onAddWorktreeProject={addWorktreeProject}
      />
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize sidebar"
        class="absolute inset-y-0 -right-1 z-20 w-2 cursor-col-resize transition-colors hover:bg-primary-500/30 active:bg-primary-500/40"
        use:resizeHandle={{
          axis: "x",
          direction: 1,
          min: 200,
          max: 480,
          storageKey: "layout.sidebarWidth",
          getSize: () => sidebarWidth,
          onResize: (size) => (sidebarWidth = size),
        }}
      ></div>
    </div>

    <section class="relative flex min-w-0 flex-1 flex-col">
      <header
        class="flex h-14 shrink-0 items-center justify-between border-b border-surface-200-800 px-5 select-none"
        data-tauri-drag-region
        use:dragRegion
      >
        <div class="flex min-w-0 items-center gap-2">
          {#if thread?.parentThreadId}
            <TooltipButton
              label="Back to parent thread"
              onclick={openParentThread}
              aria-label="Back to parent thread"
              class="btn-icon btn-icon-sm shrink-0 hover:preset-tonal text-surface-500"
            >
              <ArrowLeft size={15} />
            </TooltipButton>
          {/if}
          <ThreadDebugPopover {thread} codexHome={codexHome()}>
            <div class="min-w-0">
              <div class="truncate text-sm font-medium" title={thread?.title ?? project?.name ?? "Home"}>
                {#if thread?.parentThreadId}
                  Subagent · {thread.agentNickname ?? thread.agentRole ?? thread.title}
                {:else}
                  {view.memories
                    ? "Memories"
                    : view.pullRequests || view.stackRepo || view.reviewPr !== null
                      ? "Pull requests"
                      : (thread?.title ?? project?.name ?? "Home")}
                {/if}
              </div>
              {#if project}
                <div class="truncate text-[10px] text-surface-500">{project.path}</div>
              {/if}
            </div>
          </ThreadDebugPopover>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <AuthRecoveryPill threadId={view.threadId} />
          {#if view.threadId || view.draftCwd}
            <ThreadHeader
              codexHome={codexHome()}
              repoName={project?.name ?? null}
              repoDir={project?.path ?? view.draftCwd ?? thread?.cwd ?? ""}
              cwd={project?.workspaceId ? project.path : (thread?.cwd ?? view.draftCwd ?? project?.path ?? "")}
              inTempWorktree={thread?.inTempWorktree}
              canFork={can(thread?.harness, "fork")}
              threadId={view.threadId}
              onMovedToWorktree={movedToWorktree}
              onError={(message) => (handoff.error = message)}
            />
          {/if}
          <TooltipButton
            label="Refresh threads"
            onclick={refresh}
            aria-label="Refresh Codex threads"
            class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
          >
            <RefreshIcon spinning={appData.loading} size={15} />
          </TooltipButton>
        </div>
      </header>
      <VersionBanner />

      {#if handoff.error}
        <div class="pointer-events-none absolute inset-x-0 top-16 z-30 flex justify-center px-4">
          <div
            class="pointer-events-auto flex items-center gap-2 rounded-lg border border-surface-200-800 bg-surface-50-950 px-3 py-2 text-xs shadow-lg"
          >
            <span class="text-error-500">{handoff.error}</span>
            <TooltipButton
              label="Dismiss"
              onclick={() => (handoff.error = null)}
              aria-label="Dismiss"
              class="btn-icon btn-icon-sm text-surface-500 hover:preset-tonal"
              ><X size={13} /></TooltipButton
            >
          </div>
        </div>
      {/if}

      {#if view.memories}
        <div class="min-h-0 flex-1">
          {#key view.epoch}
            <MemoriesView />
          {/key}
        </div>
      {:else if view.pullRequests}
        <div class="min-h-0 flex-1">
          {#if inboxPath}
            {#key inboxPath}
              <PullRequestsView
                repos={inboxRepos}
                repoPath={inboxPath}
                onSelectRepo={(path) => openPullRequests(path)}
                handlers={{
                  openPr: (repoDir, pr, options) => {
                    const target = projectForCwd(repoDir);
                    if (!target) return;
                    if (options.changesSince) prPlace(repoDir, pr.number).changes = "since";
                    openReview(target, pr.number);
                  },
                  ...workHandlers(),
                  openStack: (repoDir, group) => openStackPage(repoDir, group.stack.number),
                  restack: (repoDir, group) => openStackPage(repoDir, group.stack.number, { restack: true }),
                  ...agentReviewHandlers((repoDir, pr) => {
                    const target = projectForCwd(repoDir);
                    if (target) openReview(target, pr.number);
                  }),
                }}
              />
            {/key}
          {:else}
            <div class="grid h-full place-items-center p-8">
              <div class="max-w-sm"><EmptyInbox onAddRepository={() => addRepository()} /></div>
            </div>
          {/if}
        </div>
      {:else if view.stackRepo && view.stackNumber !== null}
        <div class="min-h-0 flex-1">
          {#key view.epoch}
            <StackPage
              repoDir={view.stackRepo}
              repoName={projectForCwd(view.stackRepo)?.name ?? view.stackRepo}
              stackNumber={view.stackNumber}
              initialPr={view.stackPr}
              restackOnOpen={view.stackRestack}
              onBack={goBack}
              backLabel={backLabel()}
            />
          {/key}
        </div>
      {:else if view.changes && view.threadId}
        {@const changesThread = view.threadId}
        <div class="min-h-0 flex-1">
          {#key view.epoch}
            <ChangesPage
              threadId={changesThread}
              cwd={thread?.cwd ?? null}
              title={thread?.title ?? "Thread"}
              initialPath={view.changesPath}
              initialSegment={view.changesSegment}
              initialScope={view.changesScope}
              onBack={goBack}
              backLabel={backLabel()}
              onOpenThread={() => (backLabel() === "Thread" ? goBack() : openThreadById(changesThread))}
            />
          {/key}
        </div>
      {:else if review && view.reviewPr !== null}
        <div class="min-h-0 flex-1">
          {#key view.epoch}
            <ReviewView
              repoDir={review.path}
              initialPr={view.reviewPr}
              onBack={goBack}
              backLabel={backLabel()}
              onOpenPr={(number, move) => openReview(review, number, move)}
            />
          {/key}
        </div>
      {:else if (view.threadId || view.draftCwd) && !appData.error}
        <div class="min-h-0 flex-1">
          {#key view.epoch}
            <ThreadView
              threadId={view.threadId}
              cwd={view.draftCwd ?? project?.path ?? ""}
              projectPath={project?.path ?? view.draftCwd ?? ""}
              workspaceId={project?.workspaceId ?? null}
              codexHome={codexHome()}
              expectedCwd={expectedCwdFor(view.threadId)}
              sideQuestions={appData.data?.sideQuestions ?? []}
              threadBranches={appData.data?.threadBranches ?? []}
              onSelectThread={openThreadById}
              onSelectVersion={openVersion}
              onOpenSubagent={openSubagent}
              onThreadCreated={threadCreated}
              onDataChanged={applyData}
              onCommand={slashCommand}
              onOpenChanges={openChanges}
            />
          {/key}
        </div>
      {:else if detail && !appData.error}
        <div class="min-h-0 flex-1">
          {#key detail.path}
            <ProjectDetail
              project={detail}
              initialTab={view.detailTab ?? "overview"}
              projects={projects()}
              codexHome={codexHome()}
              onOpenThread={openThreadById}
              onNewThread={newThread}
              onNewThreadInDir={newThreadInDir}
              onManageWorkspace={openWorkspaceDialog}
              onOpenInApp={focusProjectPath}
              onRevealInFinder={(path) => commands.revealInFinder(path)}
              onReview={() => openPullRequests(detail.path)}
              onRenameProject={renameProjectAt}
              onOpenProjectPath={(path, tab) => {
                const target = projectForCwd(path);
                if (target) openProjectDetail(target, tab);
              }}
            />
          {/key}
        </div>
      {:else if appData.error}
        <div class="grid min-h-0 flex-1 place-items-center p-8">
          <div class="card preset-tonal-error max-w-md p-4 text-sm">
            <div class="font-semibold">Could not connect to Codex</div>
            <p class="mt-1 text-xs leading-5">{appData.error}</p>
          </div>
        </div>
      {:else}
        <div class="min-h-0 flex-1">
          <HomePage
            projects={projects()}
            codexHome={codexHome()}
            codexBinary={codexBinary()}
            onAddProject={addProject}
            onAddWorkspace={() => openWorkspaceDialog()}
            onSelectThread={openThread}
            onNewThread={newThread}
            onMenuAction={menuAction}
            onSwitchHome={switchHome}
            onOpenWorktrees={openWorktrees}
            onOpenProject={openProjectDetail}
          />
        </div>
      {/if}
    </section>
  </main>
{/if}

{#if settingsNav.open}
  <div class="fixed inset-0 z-50">
    <SettingsView
      account={appData.data?.account ?? null}
      codexHome={appData.data?.codexHome ?? null}
      codexBinary={appData.data?.codexBinary ?? null}
      onClose={closeSettings}
    />
  </div>
{/if}

<DialogHost />
<ToastHost />
