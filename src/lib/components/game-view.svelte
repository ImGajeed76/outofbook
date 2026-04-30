<script lang="ts">
  import ChessBoard from "$lib/components/chess-board.svelte";
  import EndOverlay from "$lib/components/end-overlay.svelte";
  import { Button } from "$lib/components/ui/button";
  import { findOpening } from "$lib/data/openings";
  import { exitToIdle, game, submitPlayerMove } from "$lib/game/state.svelte";

  const opening = $derived(game.config ? findOpening(game.config.openingId) : undefined);
  const orientation = $derived(game.config?.playerSide ?? "white");
  const playerColor = $derived(
    game.phase === "waiting_player" ? (game.config?.playerSide ?? null) : null,
  );

  const status = $derived.by(() => {
    switch (game.phase) {
      case "waiting_player":
        return "Your move.";
      case "evaluating":
        return "Checking…";
      case "computing_bot":
        return "Bot is thinking…";
      default:
        return "";
    }
  });

  function handleMove(uci: string): void {
    void submitPlayerMove(uci);
  }
</script>

<div class="mx-auto flex w-full max-w-[560px] flex-col gap-4 p-4">
  <header class="flex items-center justify-between gap-4">
    <div class="flex flex-col">
      <span class="text-sm font-medium">{opening?.name ?? "Practice"}</span>
      <span class="text-muted-foreground text-xs">Score: {game.score}</span>
    </div>
    <Button onclick={exitToIdle} variant="ghost" size="sm">Exit</Button>
  </header>

  {#if game.usingEngineFallback}
    <p class="border-border text-muted-foreground border-l-2 px-3 py-2 text-xs" role="status">
      Lichess explorer unreachable. Bot moves are picked by engine.
    </p>
  {/if}

  <ChessBoard fen={game.fen} {orientation} {playerColor} onMove={handleMove} />

  <div class="text-muted-foreground flex h-5 items-center text-sm" aria-live="polite">
    {status}
  </div>
</div>

<EndOverlay />
