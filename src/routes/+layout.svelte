<script lang="ts">
  import "./layout.css";
  import favicon from "$lib/assets/favicon.svg";
  import SettingsIcon from "@lucide/svelte/icons/settings";
  import { ModeWatcher } from "mode-watcher";
  import ModeToggle from "$lib/components/mode-toggle.svelte";
  import { Button } from "$lib/components/ui/button";

  let { children } = $props();
</script>

<svelte:head><link rel="icon" href={favicon} /></svelte:head>
<ModeWatcher />
<div class="fixed top-3 right-3 z-50 flex items-center gap-2">
  <Button href="/settings" variant="outline" size="icon" aria-label="Settings">
    <SettingsIcon />
  </Button>
  <ModeToggle />
</div>
{@render children()}
