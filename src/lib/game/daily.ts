import { OPENINGS, type OpeningEntry } from "$lib/data/openings";
import { DAILY_DIFFICULTY_WEIGHTS, type Difficulty } from "./constants";
import { dailyRng } from "./seed";

/**
 * Local YYYY-MM-DD for the given date (defaults to now). The trade-off vs UTC
 * is that two players in different time zones may see different challenges
 * for ~24 hours around midnight (Wordle-style); we accept that since there is
 * no central leaderboard to compare against.
 */
export function localDateString(d: Date = new Date()): string {
  const year = d.getFullYear();
  const month = String(d.getMonth() + 1).padStart(2, "0");
  const day = String(d.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

export function pickDailyOpening(date: string): OpeningEntry {
  const rng = dailyRng(date, "opening");
  const idx = Math.floor(rng() * OPENINGS.length);
  return OPENINGS[idx];
}

export function pickDailyDifficulty(date: string): Difficulty {
  const rng = dailyRng(date, "difficulty");
  const r = rng();
  const entries = Object.entries(DAILY_DIFFICULTY_WEIGHTS) as [Difficulty, number][];
  let cumulative = 0;
  for (const [difficulty, weight] of entries) {
    cumulative += weight;
    if (r < cumulative) return difficulty;
  }
  return entries[entries.length - 1][0];
}
