<!--
  Who a PR asks to review: the current requests, each removable, and a
  picker to add more from the people the inbox knows, or any login typed in.
  Save sends what changed in one call; GitHub's refusal keeps the dialog open
  with its message. Resolves true once saved.
-->
<script lang="ts">
  import { Plus, X } from "@lucide/svelte";
  import { Combobox, type ComboboxRootProps, useListCollection } from "@skeletonlabs/skeleton-svelte";
  import type { DialogClose } from "$lib/app/dialogs.svelte";
  import DialogShell from "$lib/components/DialogShell.svelte";
  import type { People } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";
  import { ACTION_LABELS } from "$lib/review/actions";
  import type { GitHubPerson, Reviewer } from "$lib/types";
  import { submitState } from "$lib/utils/actionState.svelte";

  let {
    number,
    author,
    requested,
    people,
    submit,
    close,
  }: {
    number: number;
    /** The PR's author, whom GitHub won't ask to review their own PR. */
    author: string;
    /** Logins and team slugs asked to review now. */
    requested: string[];
    /** Who the inbox knows: the picker's suggestions, and which are teams. */
    people: People;
    /** Sends the change; rejecting keeps the dialog open with the error. */
    submit: (add: Reviewer[], remove: Reviewer[]) => Promise<unknown>;
    close: DialogClose<boolean>;
  } = $props();

  // svelte-ignore state_referenced_locally -- starts from the requests as read.
  let asked = $state([...requested]);
  let query = $state("");
  const action = submitState();

  const reviewer = (login: string): Reviewer => ({ login, isTeam: people.get(login)?.isTeam ?? false });
  const added = $derived(asked.filter((login) => !requested.includes(login)));
  const removed = $derived(requested.filter((login) => !asked.includes(login)));
  const changed = $derived(added.length + removed.length > 0);

  const suggestions = $derived.by(() => {
    const needle = query.trim().toLowerCase();
    return [...people.values()]
      .filter((person) => person.login !== author && !asked.includes(person.login))
      .filter(
        (person) =>
          !needle || person.login.toLowerCase().includes(needle) || (person.name ?? "").toLowerCase().includes(needle),
      )
      .sort((a, b) => a.login.localeCompare(b.login));
  });
  const collection = $derived(
    useListCollection<GitHubPerson>({
      items: suggestions,
      itemToString: (person) => person.login,
      itemToValue: (person) => person.login,
    }),
  );
  /** What typing alone adds: a login no one in the list matches. */
  const typed = $derived(query.trim().replace(/^@/, ""));
  const canAddTyped = $derived(
    typed.length > 0 && typed !== author && !asked.includes(typed) && !suggestions.some((p) => p.login === typed),
  );

  function add(login: string) {
    if (!login || login === author || asked.includes(login)) return;
    asked = [...asked, login];
    query = "";
  }

  const onValueChange: ComboboxRootProps["onValueChange"] = (details) => {
    const [login] = details.value;
    if (login) add(login);
  };

  const onInputValueChange: ComboboxRootProps["onInputValueChange"] = (details) => {
    query = details.inputValue;
  };

  function onInputKeydown(event: KeyboardEvent) {
    // Enter on a login the list doesn't hold adds it as typed.
    if (event.key === "Enter" && suggestions.length === 0 && canAddTyped) {
      event.preventDefault();
      add(typed);
    }
  }

  async function save() {
    if (!changed || action.busy) return;
    if (await action.run(() => submit(added.map(reviewer), removed.map(reviewer)))) close(true);
  }
</script>

<DialogShell title={ACTION_LABELS.reviewers} subtitle="#{number}" width={440} onClose={() => close()}>
  <div class="mt-4 flex flex-col gap-3 text-xs">
    <section aria-label="Asked to review" class="flex flex-col gap-1.5">
      <span class="font-medium">Asked to review</span>
      {#each asked as login (login)}
        <div class="flex items-center gap-2">
          <LoginAvatar {login} person={people.get(login)} plain />
          <span class="min-w-0 grow truncate">{login}</span>
          {#if people.get(login)?.isTeam}
            <span class="status-badge preset-tonal">Team</span>
          {/if}
          <button
            type="button"
            class="btn-icon btn-icon-sm hover:preset-tonal text-surface-500"
            aria-label="Remove {login}"
            onclick={() => (asked = asked.filter((entry) => entry !== login))}
          >
            <X size={12} aria-hidden="true" />
          </button>
        </div>
      {:else}
        <p class="text-surface-500">No one is asked to review.</p>
      {/each}
    </section>

    <div class="flex items-end gap-1.5">
      <Combobox
        {collection}
        value={[]}
        inputValue={query}
        placeholder="Login or team"
        {onValueChange}
        {onInputValueChange}
        openOnClick
        inputBehavior="autohighlight"
        selectionBehavior="clear"
        positioning={{ placement: "bottom-start", gutter: 4, strategy: "fixed" }}
        class="grow gap-1"
      >
        <Combobox.Label class="text-xs font-medium">Add a reviewer</Combobox.Label>
        <Combobox.Control>
          <Combobox.Input class="field w-full text-xs" onkeydown={onInputKeydown} />
        </Combobox.Control>
        <!-- In the dialog, not portalled out of it: a modal dialog hides what is outside. -->
        <Combobox.Positioner>
          <Combobox.Content class="popover-card z-50 max-h-64 overflow-y-auto p-1 text-xs">
            {#each suggestions as person (person.login)}
              <Combobox.Item item={person} class="menu-row cursor-pointer">
                <LoginAvatar login={person.login} {person} plain />
                <Combobox.ItemText class="truncate">{person.login}</Combobox.ItemText>
                {#if person.name}
                  <span class="truncate text-[11px] text-surface-500">{person.name}</span>
                {/if}
              </Combobox.Item>
            {:else}
              <div class="px-2 py-1.5 text-surface-500">
                {canAddTyped ? `Enter adds ${typed}` : "No one else the inbox knows"}
              </div>
            {/each}
          </Combobox.Content>
        </Combobox.Positioner>
      </Combobox>
      <button
        type="button"
        class="btn btn-sm hover:preset-tonal text-xs"
        disabled={!canAddTyped}
        onclick={() => add(typed)}
      >
        <Plus size={12} aria-hidden="true" />Add
      </button>
    </div>

    {#if action.error}
      <div class="error-note" role="alert">{action.error}</div>
    {/if}
  </div>
  {#snippet footer()}
    <button type="button" class="btn btn-sm hover:preset-tonal" onclick={() => close()}>Cancel</button>
    <button
      type="button"
      class="btn btn-sm preset-filled-primary-500"
      disabled={!changed || action.busy}
      onclick={() => void save()}
    >
      {action.busy ? "Saving…" : "Save"}
    </button>
  {/snippet}
</DialogShell>
