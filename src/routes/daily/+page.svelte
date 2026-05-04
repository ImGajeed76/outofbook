<script lang="ts">
  import DailyLocked from "$lib/components/daily-locked.svelte";
  import DailySetup from "$lib/components/daily-setup.svelte";
  import DatasetGate from "$lib/components/dataset-gate.svelte";
  import GameView from "$lib/components/game-view.svelte";
  import { localDateString } from "$lib/game/daily";
  import { readDailyResult, writeDailyResult } from "$lib/game/persistence";
  import { game } from "$lib/game/state.svelte";

  // Recompute when the page renders. Localdate would change at midnight; this
  // is good enough since runs are short and the user will typically reload.
  const today = $derived(localDateString());

  // Bump whenever we save a new result so the derived `result` re-reads.
  let resultVersion = $state(0);
  const result = $derived.by(() => {
    void resultVersion;
    return readDailyResult(today);
  });

  $effect(() => {
    const phase = game.phase;
    const config = game.config;
    if (
      (phase === "over_fail" || phase === "over_oob") &&
      config?.mode === "daily" &&
      config.dailyDate === today &&
      readDailyResult(today) === null
    ) {
      writeDailyResult({
        date: today,
        score: game.score,
        terminal: phase === "over_fail" ? "fail" : "oob",
        openingId: config.openingId,
        difficulty: config.difficulty,
        finishedAt: Date.now(),
      });
      resultVersion++;
    }
  });

  const isPlayingTodaysDaily = $derived(
    game.phase !== "idle" && game.config?.mode === "daily" && game.config?.dailyDate === today,
  );
</script>

<DatasetGate>
  {#if isPlayingTodaysDaily}
    <GameView />
  {:else if result}
    <DailyLocked {result} />
  {:else}
    <DailySetup {today} />
  {/if}
</DatasetGate>
