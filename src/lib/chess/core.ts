import { Chess, type Square } from "chess.js";
import type { Key } from "chessground/types";

export type ChessColor = "white" | "black";

export const STARTING_FEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

export function turnColor(chess: Chess): ChessColor {
  return chess.turn() === "w" ? "white" : "black";
}

export function legalDests(chess: Chess): Map<Key, Key[]> {
  const dests = new Map<Key, Key[]>();
  for (const move of chess.moves({ verbose: true })) {
    const from = move.from as Key;
    const to = move.to as Key;
    const list = dests.get(from);
    if (list) {
      list.push(to);
    } else {
      dests.set(from, [to]);
    }
  }
  return dests;
}

export function isPawnPromotion(chess: Chess, from: Key, to: Key): boolean {
  const piece = chess.get(from as Square);
  if (!piece || piece.type !== "p") return false;
  return to[1] === "8" || to[1] === "1";
}

export type AppliedMove = { uci: string; fenAfter: string };

/**
 * Apply a UCI move to a position. Returns the resulting FEN and normalized UCI,
 * or null if the move is illegal.
 */
export function applyUci(fenBefore: string, uci: string): AppliedMove | null {
  const chess = new Chess(fenBefore);
  const from = uci.slice(0, 2);
  const to = uci.slice(2, 4);
  const promotion = uci.slice(4) || undefined;
  // chess.js v1 throws on illegal moves rather than returning null.
  // Translate to null so callers can use plain conditional flow.
  try {
    const move = chess.move({ from, to, promotion });
    return {
      uci: from + to + (move.promotion ?? ""),
      fenAfter: chess.fen(),
    };
  } catch {
    return null;
  }
}

/**
 * Render a UCI move as SAN given the position before the move.
 * Returns the original UCI if the move is somehow illegal in that position.
 */
export function toSan(fenBefore: string, uci: string): string {
  const chess = new Chess(fenBefore);
  const from = uci.slice(0, 2);
  const to = uci.slice(2, 4);
  const promotion = uci.slice(4) || undefined;
  try {
    return chess.move({ from, to, promotion }).san;
  } catch {
    return uci;
  }
}
