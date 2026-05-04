<script lang="ts">
  import DatasetGate from "$lib/components/dataset-gate.svelte";
  import GameView from "$lib/components/game-view.svelte";
  import PracticeSetup from "$lib/components/practice-setup.svelte";
  import { game } from "$lib/game/state.svelte";
</script>

<DatasetGate>
  {#if game.phase === "idle"}
    <PracticeSetup />
  {:else}
    <GameView />
  {/if}
</DatasetGate>
