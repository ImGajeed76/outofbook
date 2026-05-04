<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { goto } from "$app/navigation";
  import { resolve } from "$app/paths";
  import { page } from "$app/state";
  import { dataset, checkDatasetStatus } from "$lib/dataset/state.svelte";

  type Props = { children: Snippet };
  let { children }: Props = $props();

  onMount(() => {
    void checkDatasetStatus();
  });

  // While checking: render nothing (no flash, no flicker).
  // Not ready: redirect to /setup with a return URL.
  // Ready: render children.
  $effect(() => {
    if (
      dataset.phase === "needs_download" ||
      dataset.phase === "downloading" ||
      dataset.phase === "error"
    ) {
      const from = page.url.pathname;
      void goto(resolve(`/setup?from=${encodeURIComponent(from)}`), { replaceState: true });
    }
  });
</script>

{#if dataset.phase === "ready"}
  {@render children()}
{/if}
