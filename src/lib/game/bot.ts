import { fetchCloudEval, fetchLichessGames } from "$lib/api/lichess";
import type { CloudEvalPv } from "$lib/api/types";
import type { ChessColor } from "$lib/chess/core";
import {
  ALPHA_BY_DIFFICULTY,
  BOT_MIN_GAMES_PER_MOVE,
  BOT_MIN_TOTAL,
  ENGINE_MULTIPV,
  FILTER_BY_DIFFICULTY,
  type Difficulty,
} from "./constants";
import type { RandomFn } from "./seed";

export type BotMoveSource = "lichess" | "engine";

export type BotResult =
  | { kind: "move"; uci: string; source: BotMoveSource }
  | { kind: "out-of-book" }
  | { kind: "error" };

/**
 * Pick a plausible bot move from real Lichess games at the given position.
 * If the Lichess explorer endpoint is unreachable, fall back to picking the
 * top cloud-eval move so the run can continue (degraded mode).
 */
export async function selectBotMove(
  fen: string,
  difficulty: Difficulty,
  random: RandomFn,
): Promise<BotResult> {
  const filter = FILTER_BY_DIFFICULTY[difficulty];
  const games = await fetchLichessGames(fen, filter);

  if (games !== null) {
    return sampleFromGames(games.moves, difficulty, random);
  }

  // Explorer unreachable. Try cloud-eval as a degraded source for bot moves.
  return engineFallback(fen);
}

function sampleFromGames(
  moves: { uci: string; white: number; draws: number; black: number }[],
  difficulty: Difficulty,
  random: RandomFn,
): BotResult {
  const candidates = moves
    .map((m) => ({ uci: m.uci, total: m.white + m.draws + m.black }))
    .filter((c) => c.total >= BOT_MIN_GAMES_PER_MOVE);

  const totalGames = candidates.reduce((sum, c) => sum + c.total, 0);
  if (candidates.length === 0 || totalGames < BOT_MIN_TOTAL) {
    return { kind: "out-of-book" };
  }

  const alpha = ALPHA_BY_DIFFICULTY[difficulty];
  const weights = candidates.map((c) => Math.pow(c.total, alpha));
  const sumWeights = weights.reduce((a, b) => a + b, 0);

  const target = random() * sumWeights;
  let cumulative = 0;
  for (let i = 0; i < candidates.length; i++) {
    cumulative += weights[i];
    if (target < cumulative) return { kind: "move", uci: candidates[i].uci, source: "lichess" };
  }
  return { kind: "move", uci: candidates[candidates.length - 1].uci, source: "lichess" };
}

async function engineFallback(fen: string): Promise<BotResult> {
  const cloud = await fetchCloudEval(fen, ENGINE_MULTIPV);
  if (cloud === "not-found") {
    // Position is too rare for engine cache too — treat as out-of-book.
    return { kind: "out-of-book" };
  }
  if (cloud === null) return { kind: "error" };
  const stm: ChessColor = fen.split(" ")[1] === "w" ? "white" : "black";
  const uci = pickBestEngineMove(cloud.pvs, stm);
  if (!uci) return { kind: "error" };
  return { kind: "move", uci, source: "engine" };
}

/**
 * Return the UCI of the top engine move for the side to move. Lichess
 * cloud-eval scores come from White's perspective, so we flip when Black is
 * to move before comparing.
 */
function pickBestEngineMove(pvs: readonly CloudEvalPv[], stm: ChessColor): string | null {
  type Item = { uci: string; cp?: number; mate?: number };
  let best: Item | null = null;
  for (const pv of pvs) {
    const uci = pv.moves.split(" ")[0];
    if (!uci) continue;
    const item: Item =
      stm === "white"
        ? { uci, cp: pv.cp, mate: pv.mate }
        : {
            uci,
            cp: pv.cp !== undefined ? -pv.cp : undefined,
            mate: pv.mate !== undefined ? -pv.mate : undefined,
          };
    if (best === null || compareStm(item, best) < 0) best = item;
  }
  return best?.uci ?? null;
}

function compareStm(a: { cp?: number; mate?: number }, b: { cp?: number; mate?: number }): number {
  // Negative if a is better than b (sort-style).
  const ra = rank(a);
  const rb = rank(b);
  if (ra !== rb) return ra - rb;
  if (a.mate !== undefined && b.mate !== undefined) {
    if (a.mate > 0 && b.mate > 0) return a.mate - b.mate;
    if (a.mate < 0 && b.mate < 0) return b.mate - a.mate;
  }
  if (a.cp !== undefined && b.cp !== undefined) return b.cp - a.cp;
  return 0;
}

function rank(item: { cp?: number; mate?: number }): number {
  if (item.mate !== undefined && item.mate > 0) return 0;
  if (item.cp !== undefined) return 1;
  if (item.mate !== undefined && item.mate < 0) return 2;
  return 3;
}
