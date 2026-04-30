export type ExplorerMove = {
  uci: string;
  san: string;
  averageRating: number;
  white: number;
  draws: number;
  black: number;
};

export type ExplorerOpening = {
  eco: string;
  name: string;
} | null;

export type MastersResponse = {
  white: number;
  draws: number;
  black: number;
  moves: ExplorerMove[];
  opening: ExplorerOpening;
};

export type LichessGamesResponse = {
  white: number;
  draws: number;
  black: number;
  moves: (ExplorerMove & { performance?: number })[];
  opening: ExplorerOpening;
};

export type CloudEvalPv = {
  /** Space-separated UCI moves of the principal variation. */
  moves: string;
  /** Centipawn evaluation from White's perspective. Mutually exclusive with `mate`. */
  cp?: number;
  /** Mate distance from White's perspective (positive = White mates). */
  mate?: number;
};

export type CloudEvalResponse = {
  fen: string;
  knodes: number;
  depth: number;
  pvs: CloudEvalPv[];
};

export type Speed = "ultraBullet" | "bullet" | "blitz" | "rapid" | "classical" | "correspondence";

export type RatingBucket = 0 | 1000 | 1200 | 1400 | 1600 | 1800 | 2000 | 2200 | 2500;
