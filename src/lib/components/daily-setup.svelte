<script lang="ts">
  import { Badge } from "$lib/components/ui/badge";
  import { Button } from "$lib/components/ui/button";
  import * as Card from "$lib/components/ui/card";
  import { pickDailyDifficulty, pickDailyOpening } from "$lib/game/daily";
  import { startRun } from "$lib/game/state.svelte";

  type Props = { today: string };
  let { today }: Props = $props();

  const opening = $derived(pickDailyOpening(today));
  const difficulty = $derived(pickDailyDifficulty(today));

  function play(): void {
    void startRun({
      openingId: opening.id,
      startFen: opening.startFen,
      playerSide: opening.playerSide,
      difficulty,
      mode: "daily",
      dailyDate: today,
    });
  }
</script>

<div class="mx-auto flex w-full max-w-md flex-col gap-8 p-6 pt-16">
  <header class="flex flex-col gap-2">
    <h1 class="text-3xl leading-tight font-semibold tracking-tight">Daily Challenge</h1>
    <p class="text-muted-foreground text-sm">{today}</p>
  </header>

  <Card.Root>
    <Card.Header>
      <div class="flex items-start justify-between gap-3">
        <Card.Title class="text-base">{opening.name}</Card.Title>
        <Badge variant="secondary">{difficulty}</Badge>
      </div>
      <Card.Description>
        {opening.preface ?? `Play as ${opening.playerSide}.`}
      </Card.Description>
    </Card.Header>
  </Card.Root>

  <div class="flex flex-col gap-3">
    <Button onclick={play} size="lg" class="w-full">Play</Button>
    <p class="text-muted-foreground text-center text-xs">One attempt per day.</p>
  </div>
</div>
