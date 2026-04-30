/**
 * FNV-1a 32-bit string hash. Deterministic and dependency-free.
 */
export function hashString(input: string): number {
  let h = 2166136261;
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

/**
 * Mulberry32: small, well-distributed seeded PRNG. Returns a function that
 * yields uniform values in [0, 1) on each call.
 */
export function mulberry32(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) | 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export type RandomFn = () => number;

/**
 * Build a deterministic RNG for a given daily-mode ply. Different purposes
 * (bot move, opening pick, difficulty roll) get distinct streams via the
 * `purpose` tag so they don't correlate.
 */
export function dailyRng(localDate: string, purpose: string, ply = 0): RandomFn {
  return mulberry32(hashString(`${localDate}:${purpose}:${ply}`));
}
