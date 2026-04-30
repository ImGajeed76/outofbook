<script lang="ts">
  import * as Dialog from "$lib/components/ui/dialog";
  import { Button } from "$lib/components/ui/button";
  import { Badge } from "$lib/components/ui/badge";
  import { exitToIdle, game, restart } from "$lib/game/state.svelte";
  import { toSan } from "$lib/chess/core";

  const isOver = $derived(
    game.phase === "over_fail" || game.phase === "over_oob" || game.phase === "error",
  );

  const attemptedSan = $derived(
    game.failData ? toSan(game.failData.fenBefore, game.failData.attemptedUci) : "",
  );

  const correctSans = $derived.by(() => {
    if (!game.failData) return [];
    const fen = game.failData.fenBefore;
    return game.failData.correctSet.map((uci) => toSan(fen, uci));
  });

  function handleOpenChange(open: boolean): void {
    if (!open) exitToIdle();
  }
</script>

<Dialog.Root open={isOver} onOpenChange={handleOpenChange}>
  <Dialog.Content showCloseButton={false}>
    {#if game.phase === "over_fail" && game.failData}
      <Dialog.Header>
        <Dialog.Title class="text-destructive">Out of Book</Dialog.Title>
        <Dialog.Description>
          You played {attemptedSan}, but theory continues differently.
        </Dialog.Description>
      </Dialog.Header>

      <div class="flex flex-col gap-3 text-xs/relaxed">
        <div>
          <div class="text-muted-foreground tracking-wide uppercase">Theory</div>
          <div class="mt-2 flex flex-wrap gap-2">
            {#each correctSans as san (san)}
              <Badge>{san}</Badge>
            {/each}
          </div>
        </div>
        {#if game.failData.metadata.source === "masters"}
          <div class="text-muted-foreground">
            {#if game.failData.metadata.opening}
              {game.failData.metadata.opening.name} ({game.failData.metadata.opening.eco}) ·
            {/if}
            played in {game.failData.metadata.topMoveGames.toLocaleString()} of {game.failData.metadata.totalGames.toLocaleString()}
            master games
          </div>
        {/if}
        <div class="text-muted-foreground">Score: {game.score}</div>
      </div>

      <Dialog.Footer>
        <Button onclick={exitToIdle} variant="outline">Pick another</Button>
        <Button onclick={restart}>Try again</Button>
      </Dialog.Footer>
    {:else if game.phase === "over_oob"}
      <Dialog.Header>
        <Dialog.Title>You finished the line.</Dialog.Title>
        <Dialog.Description>
          The position is now too obscure for the bot to continue. You've covered the theory.
        </Dialog.Description>
      </Dialog.Header>

      <div class="flex flex-col gap-1">
        <div class="text-muted-foreground text-xs tracking-wide uppercase">Score</div>
        <div class="text-3xl leading-tight font-semibold tracking-tight">{game.score}</div>
      </div>

      <Dialog.Footer>
        <Button onclick={exitToIdle} variant="outline">Pick another</Button>
        <Button onclick={restart}>Play again</Button>
      </Dialog.Footer>
    {:else if game.phase === "error"}
      <Dialog.Header>
        <Dialog.Title>Something went wrong</Dialog.Title>
        <Dialog.Description>{game.errorMessage ?? "Unknown error."}</Dialog.Description>
      </Dialog.Header>

      <Dialog.Footer>
        <Button onclick={exitToIdle} variant="outline">Back</Button>
        <Button onclick={restart}>Retry</Button>
      </Dialog.Footer>
    {/if}
  </Dialog.Content>
</Dialog.Root>
