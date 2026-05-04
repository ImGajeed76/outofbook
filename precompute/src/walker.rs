//! PGN visitor that walks the mainline of one game and accumulates
//! (canonical FEN, UCI move) -> count tuples in a worker-local map.

use std::fmt::Write as _;

use pgn_reader::{BufferedReader, RawHeader, SanPlus, Skip, Visitor};
use rustc_hash::FxHashMap;
use shakmaty::fen::Epd;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, EnPassantMode, Position};

pub type LocalMap = FxHashMap<(String, String), u64>;

/// Worker-local visitor state. One Walker is reused across all games a
/// worker processes; only `begin_game` resets per-game fields.
pub struct Walker {
    pos: Chess,
    plies: u32,
    max_plies: u32,
    min_avg_rating: i32,

    white_elo: i32,
    black_elo: i32,
    variant_ok: bool,
    skip_game: bool,

    fen_buf: String,
    uci_buf: String,

    pub local: LocalMap,
    pub stats_parsed: u64,
    pub stats_skipped: u64,
    pub tuples_emitted: u64,
}

impl Walker {
    pub fn new(min_avg_rating: i32, max_plies: u32) -> Self {
        Self {
            pos: Chess::default(),
            plies: 0,
            max_plies,
            min_avg_rating,
            white_elo: 0,
            black_elo: 0,
            variant_ok: true,
            skip_game: false,
            fen_buf: String::with_capacity(96),
            uci_buf: String::with_capacity(8),
            local: FxHashMap::default(),
            stats_parsed: 0,
            stats_skipped: 0,
            tuples_emitted: 0,
        }
    }

    /// Parse one game's PGN bytes. Errors are swallowed: malformed games are
    /// skipped silently.
    pub fn process_game(&mut self, bytes: &[u8]) {
        let mut reader = BufferedReader::new_cursor(bytes);
        let _ = reader.read_game(self);
    }

    /// Drain the worker-local aggregator, returning ownership of the
    /// accumulated map and replacing it with a fresh one.
    pub fn drain_local(&mut self) -> LocalMap {
        std::mem::take(&mut self.local)
    }
}

impl Visitor for Walker {
    type Result = ();

    fn begin_game(&mut self) {
        self.pos = Chess::default();
        self.plies = 0;
        self.white_elo = 0;
        self.black_elo = 0;
        self.variant_ok = true;
        self.skip_game = false;
    }

    fn header(&mut self, key: &[u8], value: RawHeader<'_>) {
        match key {
            b"WhiteElo" => {
                self.white_elo = parse_int(value.as_bytes());
            }
            b"BlackElo" => {
                self.black_elo = parse_int(value.as_bytes());
            }
            b"Variant" => {
                let v = value.as_bytes();
                self.variant_ok = v.is_empty() || v == b"Standard" || v == b"From Position";
            }
            _ => {}
        }
    }

    fn end_headers(&mut self) -> Skip {
        if !self.variant_ok {
            self.skip_game = true;
            self.stats_skipped += 1;
            return Skip(true);
        }
        let avg = match (self.white_elo, self.black_elo) {
            (0, 0) => 0,
            (w, 0) => w,
            (0, b) => b,
            (w, b) => (w + b) / 2,
        };
        if avg > 0 && avg < self.min_avg_rating {
            self.skip_game = true;
            self.stats_skipped += 1;
            return Skip(true);
        }
        Skip(false)
    }

    fn san(&mut self, san_plus: SanPlus) {
        if self.skip_game || self.plies >= self.max_plies {
            return;
        }

        let mv = match san_plus.san.to_move(&self.pos) {
            Ok(m) => m,
            Err(_) => {
                // Illegal SAN at this position: drop the rest of the game.
                self.skip_game = true;
                return;
            }
        };

        // Canonical FEN with halfmove/fullmove zeroed. EnPassantMode::Legal
        // emits the EP square only if a capture is actually legal here.
        self.fen_buf.clear();
        let epd = Epd::from_position(self.pos.clone(), EnPassantMode::Legal);
        epd.append_to_string(&mut self.fen_buf);
        self.fen_buf.push_str(" 0 1");

        self.uci_buf.clear();
        let _ = write!(self.uci_buf, "{}", UciMove::from_standard(&mv));

        let key = (self.fen_buf.clone(), self.uci_buf.clone());
        *self.local.entry(key).or_insert(0) += 1;

        self.tuples_emitted += 1;
        self.pos.play_unchecked(&mv);
        self.plies += 1;
    }

    fn begin_variation(&mut self) -> Skip {
        Skip(true)
    }

    fn end_game(&mut self) -> Self::Result {
        if !self.skip_game {
            self.stats_parsed += 1;
        }
    }
}

fn parse_int(bytes: &[u8]) -> i32 {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}
