<script lang="ts">
  import * as Card from "$lib/components/ui/card";
  import * as ToggleGroup from "$lib/components/ui/toggle-group";
  import { Badge } from "$lib/components/ui/badge";
  import type { Difficulty } from "$lib/game/constants";
  import { startRun } from "$lib/game/state.svelte";
  import { OPENINGS, type OpeningEntry } from "$lib/data/openings";

  let difficulty = $state<Difficulty>("medium");

  function pick(opening: OpeningEntry): void {
    void startRun({
      openingId: opening.id,
      startFen: opening.startFen,
      playerSide: opening.playerSide,
      difficulty,
      mode: "practice",
    });
  }
</script>

<div class="mx-auto flex w-full max-w-2xl flex-col gap-8 p-6">
  <header class="flex flex-col gap-2">
    <h1 class="text-3xl leading-tight font-semibold tracking-tight">Practice</h1>
    <p class="text-muted-foreground text-sm">Pick an opening to drill. One mistake ends the run.</p>
  </header>

  <section class="flex flex-wrap items-center gap-3">
    <span class="text-sm font-medium">Difficulty</span>
    <ToggleGroup.Root type="single" bind:value={difficulty as never} variant="outline" size="sm">
      <ToggleGroup.Item value="easy" aria-label="Easy difficulty">Easy</ToggleGroup.Item>
      <ToggleGroup.Item value="medium" aria-label="Medium difficulty">Medium</ToggleGroup.Item>
      <ToggleGroup.Item value="hard" aria-label="Hard difficulty">Hard</ToggleGroup.Item>
    </ToggleGroup.Root>
  </section>

  <ul class="grid gap-4 md:grid-cols-2">
    {#each OPENINGS as opening (opening.id)}
      <li class="contents">
        <button
          type="button"
          onclick={() => pick(opening)}
          class="focus-visible:ring-ring group/card focus-visible:ring-2 focus-visible:outline-none"
        >
          <Card.Root class="group-hover/card:bg-accent/40 h-full text-left transition-colors">
            <Card.Header>
              <div class="flex items-start justify-between gap-3">
                <Card.Title class="text-base">{opening.name}</Card.Title>
                {#if opening.ecoCode}
                  <Badge variant="secondary">{opening.ecoCode}</Badge>
                {/if}
              </div>
              <Card.Description>
                {opening.preface ?? `Play as ${opening.playerSide}.`}
              </Card.Description>
            </Card.Header>
          </Card.Root>
        </button>
      </li>
    {/each}
  </ul>
</div>
