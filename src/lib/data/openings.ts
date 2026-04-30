import type { ChessColor } from "$lib/chess/core";

export type OpeningEntry = {
  id: string;
  name: string;
  ecoCode?: string;
  startFen: string;
  playerSide: ChessColor;
  /** Brief flavor text shown on the picker card. */
  preface?: string;
};

/**
 * Curated list of starting positions to drill. Each entry sets the player's
 * side and a starting FEN such that the player makes the first move on the
 * named opening's main theory.
 *
 * Convention: when an opening name suggests a side (e.g. "Caro-Kann Defense"
 * is Black's setup), the player takes that side. Start FENs are placed a few
 * plies in so the player's very first move matches the canonical theory.
 */
export const OPENINGS: readonly OpeningEntry[] = [
  // 1.e4: Black defenses, drilled as Black
  {
    id: "sicilian-black",
    name: "Sicilian Defense",
    ecoCode: "B20",
    startFen: "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
    playerSide: "black",
    preface: "1.e4 c5 2.Nf3. Drill the Sicilian.",
  },
  {
    id: "french-black",
    name: "French Defense",
    ecoCode: "C00",
    startFen: "rnbqkbnr/pppp1ppp/4p3/8/3PP3/8/PPP2PPP/RNBQKBNR b KQkq d3 0 2",
    playerSide: "black",
    preface: "1.e4 e6 2.d4. Drill the French.",
  },
  {
    id: "caro-kann-black",
    name: "Caro-Kann Defense",
    ecoCode: "B10",
    startFen: "rnbqkbnr/pp1ppppp/2p5/8/3PP3/8/PPP2PPP/RNBQKBNR b KQkq d3 0 2",
    playerSide: "black",
    preface: "1.e4 c6 2.d4. Drill the Caro-Kann.",
  },
  {
    id: "pirc-black",
    name: "Pirc Defense",
    ecoCode: "B07",
    startFen: "rnbqkbnr/ppp1pppp/3p4/8/3PP3/8/PPP2PPP/RNBQKBNR b KQkq d3 0 2",
    playerSide: "black",
    preface: "1.e4 d6 2.d4. Hypermodern, fianchetto setup.",
  },
  {
    id: "scandinavian-black",
    name: "Scandinavian Defense",
    ecoCode: "B01",
    startFen: "rnbqkbnr/ppp1pppp/8/3P4/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2",
    playerSide: "black",
    preface: "1.e4 d5 2.exd5. Recapture and continue.",
  },
  {
    id: "modern-black",
    name: "Modern Defense",
    ecoCode: "B06",
    startFen: "rnbqkbnr/pppppp1p/6p1/8/3PP3/8/PPP2PPP/RNBQKBNR b KQkq d3 0 2",
    playerSide: "black",
    preface: "1.e4 g6 2.d4. Fianchetto first, structure later.",
  },
  {
    id: "alekhine-black",
    name: "Alekhine Defense",
    ecoCode: "B02",
    startFen: "rnbqkb1r/pppppppp/5n2/4P3/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2",
    playerSide: "black",
    preface: "1.e4 Nf6 2.e5. Provoke and counterpunch.",
  },

  // 1.e4 e5 systems, drilled as Black against White's tries
  {
    id: "italian-black",
    name: "Italian Game",
    ecoCode: "C50",
    startFen: "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3",
    playerSide: "black",
    preface: "Defending the Italian after 3.Bc4.",
  },
  {
    id: "ruy-lopez-black",
    name: "Ruy Lopez",
    ecoCode: "C60",
    startFen: "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3",
    playerSide: "black",
    preface: "Facing the Spanish bishop on b5.",
  },
  {
    id: "scotch-black",
    name: "Scotch Game",
    ecoCode: "C44",
    startFen: "r1bqkbnr/pppp1ppp/2n5/4p3/3PP3/5N2/PPP2PPP/RNBQKB1R b KQkq d3 0 3",
    playerSide: "black",
    preface: "Open lines after 3.d4.",
  },
  {
    id: "ponziani-black",
    name: "Ponziani Opening",
    ecoCode: "C44",
    startFen: "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/2P2N2/PP1P1PPP/RNBQKB1R b KQkq - 0 3",
    playerSide: "black",
    preface: "Answering 3.c3 sharply.",
  },
  {
    id: "vienna-black",
    name: "Vienna Game",
    ecoCode: "C25",
    startFen: "rnbqkbnr/pppp1ppp/8/4p3/4P3/2N5/PPPP1PPP/RNBQKBNR b KQkq - 1 2",
    playerSide: "black",
    preface: "Meeting 2.Nc3 with classical development.",
  },
  {
    id: "kings-gambit-black",
    name: "King's Gambit",
    ecoCode: "C30",
    startFen: "rnbqkbnr/pppp1ppp/8/4p3/4PP2/8/PPPP2PP/RNBQKBNR b KQkq f3 0 2",
    playerSide: "black",
    preface: "Defusing the gambit after 2.f4.",
  },
  {
    id: "bishops-opening-black",
    name: "Bishop's Opening",
    ecoCode: "C24",
    startFen: "rnbqkbnr/pppp1ppp/8/4p3/2B1P3/8/PPPP1PPP/RNBQK1NR b KQkq - 1 2",
    playerSide: "black",
    preface: "Quiet pressure with 2.Bc4.",
  },

  // 1.d4 systems
  {
    id: "queens-gambit-black",
    name: "Queen's Gambit",
    ecoCode: "D06",
    startFen: "rnbqkbnr/ppp1pppp/8/3p4/2PP4/8/PP2PPPP/RNBQKBNR b KQkq c3 0 2",
    playerSide: "black",
    preface: "1.d4 d5 2.c4. Accept or decline.",
  },
  {
    id: "queens-gambit-white",
    name: "Queen's Gambit (White)",
    ecoCode: "D06",
    startFen: "rnbqkbnr/ppp1pppp/8/3p4/3P4/8/PPP1PPPP/RNBQKBNR w KQkq d6 0 2",
    playerSide: "white",
    preface: "1.d4 d5. Push c4 and play classical.",
  },
  {
    id: "kings-indian-black",
    name: "King's Indian Defense",
    ecoCode: "E60",
    startFen: "rnbqkb1r/pppppp1p/5np1/8/2PP4/2N5/PP2PPPP/R1BQKBNR b KQkq - 1 3",
    playerSide: "black",
    preface: "Hypermodern fianchetto vs 1.d4.",
  },
  {
    id: "nimzo-indian-black",
    name: "Nimzo-Indian Defense",
    ecoCode: "E20",
    startFen: "rnbqkb1r/pppp1ppp/4pn2/8/2PP4/2N5/PP2PPPP/R1BQKBNR b KQkq - 1 3",
    playerSide: "black",
    preface: "Pin the knight after 3.Nc3.",
  },
  {
    id: "london-black",
    name: "London System",
    ecoCode: "D02",
    startFen: "rnbqkb1r/ppp1pppp/5n2/3p4/3P1B2/5N2/PPP1PPPP/RN1QKB1R b KQkq - 3 3",
    playerSide: "black",
    preface: "Standard Black setup vs the London.",
  },

  // 1.c4
  {
    id: "english-black",
    name: "English Opening",
    ecoCode: "A10",
    startFen: "rnbqkbnr/pppppppp/8/8/2P5/8/PP1PPPPP/RNBQKBNR b KQkq c3 0 1",
    playerSide: "black",
    preface: "Replying to 1.c4 from move one.",
  },
];

export function findOpening(id: string): OpeningEntry | undefined {
  return OPENINGS.find((o) => o.id === id);
}
