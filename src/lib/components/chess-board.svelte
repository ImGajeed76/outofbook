<script lang="ts">
  import "chessground/assets/chessground.base.css";
  import "chessground/assets/chessground.brown.css";
  import "chessground/assets/chessground.cburnett.css";

  import { Chess } from "chess.js";
  import { Chessground } from "chessground";
  import type { Api } from "chessground/api";
  import type { Config } from "chessground/config";
  import type { Color as CgColor, Key } from "chessground/types";
  import { applyUci, isPawnPromotion, legalDests, turnColor } from "$lib/chess/core";

  type Props = {
    fen: string;
    orientation: CgColor;
    /** Which color is allowed to move. null disables interaction. */
    playerColor?: CgColor | null;
    onMove?: (uci: string, fenAfter: string) => void;
  };

  let { fen, orientation, playerColor = null, onMove }: Props = $props();

  let container: HTMLDivElement | undefined = $state();
  let api: Api | undefined;

  function buildConfig(): Config {
    const chess = new Chess(fen);
    const turn = turnColor(chess);
    const canMove = playerColor !== null && playerColor === turn;

    return {
      fen,
      orientation,
      turnColor: turn,
      coordinates: true,
      animation: { enabled: true, duration: 200 },
      movable: {
        free: false,
        color: canMove ? playerColor : undefined,
        dests: canMove ? legalDests(chess) : new Map(),
        showDests: true,
        events: {
          after: handleAfterMove,
        },
      },
      draggable: {
        enabled: canMove,
        showGhost: true,
      },
    };
  }

  function handleAfterMove(orig: Key, dest: Key): void {
    let uci = `${orig}${dest}`;
    const chess = new Chess(fen);
    if (isPawnPromotion(chess, orig, dest)) {
      // Auto-queen for now. Real promotion UI is a later concern.
      uci += "q";
    }
    const result = applyUci(fen, uci);
    if (!result) {
      // dests come from chess.js so this should be unreachable, but guard
      // against drift between chessground and chess.js anyway.
      api?.set({ fen });
      return;
    }
    onMove?.(result.uci, result.fenAfter);
  }

  $effect(() => {
    if (!container) return;
    const config = buildConfig();
    if (api) {
      api.set(config);
    } else {
      api = Chessground(container, config);
    }
  });

  $effect(() => {
    return () => {
      api?.destroy();
      api = undefined;
    };
  });
</script>

<div bind:this={container} class="chess-board"></div>

<style>
  .chess-board {
    width: 100%;
    aspect-ratio: 1 / 1;
  }
</style>
