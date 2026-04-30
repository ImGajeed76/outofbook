export type ValidationSource = "masters" | "cloud" | "engine-local";

export type MastersMetadata = {
  source: "masters";
  /** ECO + opening name for the position the player is responding to. */
  opening: { eco: string; name: string } | null;
  /** Total games behind the chosen correct move. */
  topMoveGames: number;
  /** Sum of games across all moves at this position. */
  totalGames: number;
};

export type EngineMetadata = {
  source: "cloud" | "engine-local";
  /** cp values per accepted move, keyed by uci. From side-to-move's perspective. */
  scores: Record<string, { cp?: number; mate?: number }>;
};

export type ValidationMetadata = MastersMetadata | EngineMetadata;

export type ValidationResult = {
  ok: boolean;
  /** UCIs accepted as correct for the position. */
  correctSet: Set<string>;
  source: ValidationSource;
  metadata: ValidationMetadata;
};
