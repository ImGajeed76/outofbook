import { fetchCloudEval, fetchMasters } from "$lib/api/lichess";
import type { CloudEvalPv } from "$lib/api/types";
import type { ChessColor } from "$lib/chess/core";
import { ENGINE_CP_WINDOW, ENGINE_MULTIPV, MASTERS_MIN_TOTAL } from "./constants";
import type { ValidationResult } from "./types";

export type ValidationOutcome = ValidationResult | { error: "no-source" };

export async function validatePlayerMove(
  fenBefore: string,
  playerMoveUci: string,
): Promise<ValidationOutcome> {
  const stm = sideToMove(fenBefore);

  const masters = await fetchMasters(fenBefore);
  if (masters && masters.moves.length > 0) {
    const rootTotal = masters.white + masters.draws + masters.black;
    if (rootTotal >= MASTERS_MIN_TOTAL) {
      const top = masters.moves[0];
      const correctSet = new Set([top.uci]);
      return {
        ok: correctSet.has(playerMoveUci),
        correctSet,
        source: "masters",
        metadata: {
          source: "masters",
          opening: masters.opening,
          topMoveGames: top.white + top.draws + top.black,
          totalGames: rootTotal,
        },
      };
    }
  }

  const cloud = await fetchCloudEval(fenBefore, ENGINE_MULTIPV);
  if (cloud !== null && cloud !== "not-found") {
    const built = buildEngineResult(cloud.pvs, stm, "cloud");
    if (built) {
      return { ok: built.correctSet.has(playerMoveUci), ...built };
    }
  }

  // Stage 4: local Stockfish.wasm. Deferred — for the 20-30 popular openings
  // in scope, Masters DB plus Lichess Cloud Eval covers every position inside
  // the first ~25 plies. Local Stockfish would require SharedArrayBuffer plus
  // COOP/COEP headers on Vercel, which is real setup cost for a fallback that
  // fires <1% of positions. Revisit if users actually hit no-source in
  // practice; until then we accept a small "should never happen" surface.
  return { error: "no-source" };
}

function sideToMove(fen: string): ChessColor {
  return fen.split(" ")[1] === "w" ? "white" : "black";
}

type EngineItem = { uci: string; cp?: number; mate?: number };

/**
 * Normalize PVs into an "accepted" set for engine-based validation.
 * Cloud-eval and local Stockfish both report scores from White's perspective,
 * so we flip when Black is to move before picking the best.
 */
export function buildEngineResult(
  pvs: readonly CloudEvalPv[],
  stm: ChessColor,
  source: "cloud" | "engine-local",
): Pick<ValidationResult, "correctSet" | "source" | "metadata"> | null {
  const items: EngineItem[] = [];
  for (const pv of pvs) {
    const firstMove = pv.moves.split(" ")[0];
    if (!firstMove) continue;
    items.push(toStmPerspective(firstMove, pv, stm));
  }
  if (items.length === 0) return null;

  items.sort(compareForStm);
  const best = items[0];
  const accepted = items.filter((item) => isAcceptable(item, best));

  const correctSet = new Set(accepted.map((i) => i.uci));
  const scores: Record<string, { cp?: number; mate?: number }> = {};
  for (const item of accepted) {
    scores[item.uci] = { cp: item.cp, mate: item.mate };
  }
  return {
    correctSet,
    source,
    metadata: { source, scores },
  };
}

function toStmPerspective(uci: string, pv: CloudEvalPv, stm: ChessColor): EngineItem {
  if (stm === "white") {
    return { uci, cp: pv.cp, mate: pv.mate };
  }
  return {
    uci,
    cp: pv.cp !== undefined ? -pv.cp : undefined,
    mate: pv.mate !== undefined ? -pv.mate : undefined,
  };
}

/**
 * Compare two engine items from side-to-move's perspective.
 * Negative result means a is better than b.
 *
 * Rank order (best to worst):
 *   positive mate (smaller is faster mate)
 *   high cp
 *   low cp
 *   negative mate (more negative = mate delayed longer)
 */
function compareForStm(a: EngineItem, b: EngineItem): number {
  const ra = rank(a);
  const rb = rank(b);
  if (ra !== rb) return ra - rb;

  if (a.mate !== undefined && b.mate !== undefined) {
    if (a.mate > 0 && b.mate > 0) return a.mate - b.mate;
    if (a.mate < 0 && b.mate < 0) return b.mate - a.mate;
  }
  if (a.cp !== undefined && b.cp !== undefined) {
    return b.cp - a.cp;
  }
  return 0;
}

function rank(item: EngineItem): number {
  if (item.mate !== undefined && item.mate > 0) return 0;
  if (item.cp !== undefined) return 1;
  if (item.mate !== undefined && item.mate < 0) return 2;
  return 3;
}

function isAcceptable(item: EngineItem, best: EngineItem): boolean {
  if (best.mate !== undefined) {
    // Best is mate: accept only items with the exact same mate value.
    // (Faster mates were already sorted to the top; equal-mate ties are kosher.)
    return item.mate === best.mate;
  }
  if (best.cp !== undefined) {
    if (item.mate !== undefined) {
      // Positive mate beats best.cp by definition (would've sorted higher),
      // negative mate is much worse than any reasonable cp.
      return false;
    }
    if (item.cp === undefined) return false;
    return item.cp >= best.cp - ENGINE_CP_WINDOW;
  }
  return false;
}
