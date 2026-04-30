import type { RatingBucket, Speed } from "$lib/api/types";

export type Difficulty = "easy" | "medium" | "hard";

/** Below this many GM games on a position, fall through to the engine stage. */
export const MASTERS_MIN_TOTAL = 10;

/** Drop bot moves played fewer times than this. */
export const BOT_MIN_GAMES_PER_MOVE = 5;

/** If the bot pool sums to fewer games than this, the bot is out of book. */
export const BOT_MIN_TOTAL = 20;

/** Engine moves within this cp window of the best are accepted. */
export const ENGINE_CP_WINDOW = 30;

/** Local Stockfish search depth. */
export const ENGINE_DEPTH = 18;

/** Number of principal variations to request from any engine source. */
export const ENGINE_MULTIPV = 3;

/** Power applied to bot move counts before sampling. <1 flattens the distribution. */
export const ALPHA_BY_DIFFICULTY: Record<Difficulty, number> = {
  easy: 0.6,
  medium: 0.6,
  hard: 1.0,
};

export const FILTER_BY_DIFFICULTY: Record<
  Difficulty,
  { speeds: readonly Speed[]; ratings: readonly RatingBucket[] }
> = {
  easy: { speeds: ["blitz", "rapid"], ratings: [1200, 1400, 1600] },
  medium: { speeds: ["blitz", "rapid", "classical"], ratings: [1600, 1800, 2000] },
  hard: { speeds: ["rapid", "classical"], ratings: [2000, 2200, 2500] },
};

/** Daily mode rolls a difficulty per day, weighted toward medium and hard. */
export const DAILY_DIFFICULTY_WEIGHTS: Record<Difficulty, number> = {
  easy: 0.2,
  medium: 0.4,
  hard: 0.4,
};
