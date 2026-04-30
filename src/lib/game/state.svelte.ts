import { applyUci, type ChessColor } from "$lib/chess/core";
import { selectBotMove } from "./bot";
import type { Difficulty } from "./constants";
import { dailyRng, type RandomFn } from "./seed";
import type { ValidationMetadata } from "./types";
import { validatePlayerMove } from "./validate";

export type GameMode = "practice" | "daily";

export type RunConfig = {
  openingId: string;
  startFen: string;
  playerSide: ChessColor;
  difficulty: Difficulty;
  mode: GameMode;
  /** Local YYYY-MM-DD when mode === 'daily'. Used for deterministic seeding. */
  dailyDate?: string;
};

export type FailData = {
  /** Position the player attempted to move from. Used for SAN rendering. */
  fenBefore: string;
  /** UCIs of moves that would have been correct. */
  correctSet: string[];
  metadata: ValidationMetadata;
  attemptedUci: string;
};

export type Phase =
  | "idle"
  | "waiting_player"
  | "evaluating"
  | "computing_bot"
  | "over_fail"
  | "over_oob"
  | "error";

type GameStore = {
  config: RunConfig | null;
  fen: string;
  /** Total ply count from `startFen`. Mostly informational. */
  ply: number;
  /** Number of correct player moves. This is the displayed score. */
  score: number;
  phase: Phase;
  failData: FailData | null;
  errorMessage: string | null;
  /**
   * True once a bot move was sourced from cloud-eval because the Lichess
   * games explorer was unreachable. Stays true for the rest of the run so
   * the UI can show a degraded-mode notice.
   */
  usingEngineFallback: boolean;
};

export const game: GameStore = $state({
  config: null,
  fen: "",
  ply: 0,
  score: 0,
  phase: "idle",
  failData: null,
  errorMessage: null,
  usingEngineFallback: false,
});

export async function startRun(config: RunConfig): Promise<void> {
  game.config = config;
  game.fen = config.startFen;
  game.ply = 0;
  game.score = 0;
  game.failData = null;
  game.errorMessage = null;
  game.usingEngineFallback = false;

  const stm = sideToMove(config.startFen);
  if (stm !== config.playerSide) {
    game.phase = "computing_bot";
    await runBotMove();
    return;
  }
  game.phase = "waiting_player";
}

export async function submitPlayerMove(uci: string): Promise<void> {
  if (game.phase !== "waiting_player" || !game.config) return;
  game.phase = "evaluating";

  const fenBefore = game.fen;
  const result = await validatePlayerMove(fenBefore, uci);

  if ("error" in result) {
    game.errorMessage = "Could not look up this position. Try again.";
    game.phase = "error";
    return;
  }

  if (!result.ok) {
    // Apply the wrong move to the board so the player sees what they did.
    // Score does not increment.
    const wrong = applyUci(fenBefore, uci);
    if (wrong) {
      game.fen = wrong.fenAfter;
      game.ply += 1;
    }
    game.failData = {
      fenBefore,
      correctSet: [...result.correctSet],
      metadata: result.metadata,
      attemptedUci: uci,
    };
    game.phase = "over_fail";
    return;
  }

  const applied = applyUci(fenBefore, uci);
  if (!applied) {
    // Validation accepted the move, so chess.js should accept it too. Defensive.
    game.errorMessage = "Move could not be applied.";
    game.phase = "error";
    return;
  }
  game.fen = applied.fenAfter;
  game.ply += 1;
  game.score += 1;
  game.phase = "computing_bot";
  await runBotMove();
}

async function runBotMove(): Promise<void> {
  if (!game.config) return;
  const random = botRandomFor(game.config, game.ply);
  const result = await selectBotMove(game.fen, game.config.difficulty, random);

  if (result.kind === "error") {
    game.errorMessage = "Could not fetch a bot move. Try again.";
    game.phase = "error";
    return;
  }
  if (result.kind === "out-of-book") {
    game.phase = "over_oob";
    return;
  }

  const applied = applyUci(game.fen, result.uci);
  if (!applied) {
    game.errorMessage = "Bot returned an illegal move.";
    game.phase = "error";
    return;
  }
  if (result.source === "engine") game.usingEngineFallback = true;
  game.fen = applied.fenAfter;
  game.ply += 1;
  game.phase = "waiting_player";
}

function botRandomFor(config: RunConfig, ply: number): RandomFn {
  if (config.mode === "daily" && config.dailyDate) {
    return dailyRng(config.dailyDate, "bot", ply);
  }
  return Math.random;
}

function sideToMove(fen: string): ChessColor {
  return fen.split(" ")[1] === "w" ? "white" : "black";
}

export function restart(): void {
  const config = game.config;
  if (!config) return;
  void startRun(config);
}

export function exitToIdle(): void {
  game.config = null;
  game.fen = "";
  game.ply = 0;
  game.score = 0;
  game.phase = "idle";
  game.failData = null;
  game.errorMessage = null;
  game.usingEngineFallback = false;
}
