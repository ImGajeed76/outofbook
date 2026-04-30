import type { Difficulty } from "./constants";

const PREFIX = "oob:daily:";

export type DailyTerminal = "fail" | "oob";

export type DailyResult = {
  date: string;
  score: number;
  terminal: DailyTerminal;
  openingId: string;
  difficulty: Difficulty;
  finishedAt: number;
};

function isAvailable(): boolean {
  return typeof localStorage !== "undefined";
}

export function readDailyResult(date: string): DailyResult | null {
  if (!isAvailable()) return null;
  const raw = localStorage.getItem(PREFIX + date);
  if (!raw) return null;
  // Tolerate hand-edited or corrupted values; treat as "no result".
  try {
    return JSON.parse(raw) as DailyResult;
  } catch {
    return null;
  }
}

export function writeDailyResult(result: DailyResult): void {
  if (!isAvailable()) return;
  try {
    localStorage.setItem(PREFIX + result.date, JSON.stringify(result));
  } catch {
    /* quota exceeded or storage disabled — silently drop */
  }
}
