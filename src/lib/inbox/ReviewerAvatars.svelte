<!-- Who is on a PR besides its author, as overlapping avatars ringed by how
     each reviewed (dashed while their review is asked for): an inbox row's
     reviewers, and the review page's header. -->
<script lang="ts">
  import { RING_CLASS } from "$lib/inbox/badges";
  import type { People, Reviewer } from "$lib/inbox/inbox";
  import LoginAvatar from "$lib/inbox/LoginAvatar.svelte";

  let { reviewers, people }: { reviewers: Reviewer[]; people: People } = $props();
</script>

<span class="inline-flex" role="group" aria-label="Reviewers">
  {#each reviewers as reviewer, index (reviewer.login)}
    <LoginAvatar
      login={reviewer.login}
      person={people.get(reviewer.login)}
      role={reviewer.role}
      avatarClass="border-2 {reviewer.pending ? "border-dashed" : ""} {RING_CLASS[reviewer.tone]}"
      class={index > 0 ? "-ml-1" : ""}
    />
  {/each}
</span>
