<script lang="ts">
  import GameView from "$lib/components/game-view.svelte";
  import PracticeSetup from "$lib/components/practice-setup.svelte";
  import { game } from "$lib/game/state.svelte";
</script>

{#if game.phase === "idle"}
  <PracticeSetup />
{:else}
  <GameView />
{/if}
