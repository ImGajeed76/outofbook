//! BFS the bot-move graph from the standard starting position, using the
//! filtered positions DB as the move source. Reports:
//!   - total reachable positions (interior + leaf)
//!   - depth distribution histogram
//!   - shallowest leaf  (min depth where a branch ends because no successor
//!     position appears in the DB)
//!   - deepest reached  (max depth touched)
//!
//! "Leaf" here means: the position is in the DB, but applying its moves
//! lands at FENs that are NOT in the DB. Those are the "out of book"
//! boundaries the trainer would hit.

use std::collections::VecDeque;
use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use memmap2::Mmap;
use rustc_hash::{FxHashMap, FxHashSet};
use shakmaty::fen::{Epd, Fen};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

#[derive(Parser, Debug)]
#[command(name = "tree-stats", version, about = "BFS the bot-move tree")]
struct Args {
    #[arg(long)]
    input: PathBuf,
    /// Stop expanding once this depth is reached. 0 = no cap.
    #[arg(long, default_value_t = 0)]
    max_depth: u32,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let started = Instant::now();
    let in_file = File::open(&args.input).with_context(|| format!("open {:?}", args.input))?;
    let mmap = unsafe { Mmap::map(&in_file).context("mmap")? };

    eprintln!("Loading filtered DB into memory...");
    let db = load_db(&mmap)?;
    eprintln!(
        "  loaded {} unique FENs, {} total moves in {:?}",
        db.len(),
        db.values().map(|v| v.len()).sum::<usize>(),
        started.elapsed()
    );

    eprintln!("BFS from standard starting position...");
    let bfs_start = Instant::now();
    let stats = bfs(&db, args.max_depth);
    eprintln!("  BFS complete in {:?}", bfs_start.elapsed());

    println!();
    println!("=== Tree statistics ===");
    println!("reachable_positions   = {}", stats.reachable);
    println!("interior_positions    = {} (have at least one successor in DB)", stats.interior);
    println!("leaf_positions        = {} (no successor in DB)", stats.leaves);
    println!("min_leaf_depth        = {}", stats.min_leaf_depth);
    println!("max_depth_touched     = {}", stats.max_depth);
    println!();
    println!("depth | reachable | leaves");
    println!("------+-----------+-------");
    for (d, (n, l)) in stats.depth_histogram.iter().enumerate() {
        if *n == 0 {
            continue;
        }
        println!("{:>5} | {:>9} | {:>6}", d, n, l);
    }

    Ok(())
}

type Db<'a> = FxHashMap<&'a [u8], Vec<(&'a [u8], u64)>>;

fn load_db(bytes: &[u8]) -> Result<Db<'_>> {
    let mut db: Db = FxHashMap::default();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2;
        let fen = &bytes[offset..offset + fen_len];
        offset += fen_len;
        let uci_len = bytes[offset] as usize;
        offset += 1;
        let uci = &bytes[offset..offset + uci_len];
        offset += uci_len;
        let count = u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        offset += 8;

        db.entry(fen).or_default().push((uci, count));
    }
    Ok(db)
}

struct Stats {
    reachable: u64,
    interior: u64,
    leaves: u64,
    min_leaf_depth: u32,
    max_depth: u32,
    depth_histogram: Vec<(u64, u64)>, // (reachable, leaves) per depth
}

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn bfs(db: &Db<'_>, max_depth_cap: u32) -> Stats {
    let mut reachable: u64 = 0;
    let mut interior: u64 = 0;
    let mut leaves: u64 = 0;
    let mut min_leaf_depth: u32 = u32::MAX;
    let mut max_depth: u32 = 0;
    let mut histogram: Vec<(u64, u64)> = vec![(0, 0); 64];

    let mut visited: FxHashSet<String> = FxHashSet::default();
    let mut queue: VecDeque<(String, u32)> = VecDeque::new();
    queue.push_back((START_FEN.to_string(), 0));
    visited.insert(START_FEN.to_string());

    while let Some((fen, depth)) = queue.pop_front() {
        reachable += 1;
        if (depth as usize) < histogram.len() {
            histogram[depth as usize].0 += 1;
        }
        if depth > max_depth {
            max_depth = depth;
        }

        let moves = match db.get(fen.as_bytes()) {
            Some(v) => v,
            None => {
                // Shouldn't happen: we only enqueue FENs known to be in db.
                continue;
            }
        };

        if max_depth_cap > 0 && depth >= max_depth_cap {
            // Treat as leaf for histogram purposes when capped.
            leaves += 1;
            if depth < min_leaf_depth {
                min_leaf_depth = depth;
            }
            if (depth as usize) < histogram.len() {
                histogram[depth as usize].1 += 1;
            }
            continue;
        }

        let pos = match parse_fen(&fen) {
            Some(p) => p,
            None => continue,
        };

        let mut had_successor_in_db = false;
        for (uci_bytes, _count) in moves {
            let uci_str = match std::str::from_utf8(uci_bytes) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let uci: UciMove = match uci_str.parse() {
                Ok(u) => u,
                Err(_) => continue,
            };
            let m = match uci.to_move(&pos) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let mut next = pos.clone();
            next.play_unchecked(&m);
            let next_fen = canonical_fen(&next);
            if db.contains_key(next_fen.as_bytes()) {
                had_successor_in_db = true;
                if !visited.contains(&next_fen) {
                    visited.insert(next_fen.clone());
                    queue.push_back((next_fen, depth + 1));
                }
            }
        }

        if had_successor_in_db {
            interior += 1;
        } else {
            leaves += 1;
            if depth < min_leaf_depth {
                min_leaf_depth = depth;
            }
            if (depth as usize) < histogram.len() {
                histogram[depth as usize].1 += 1;
            }
        }
    }

    if min_leaf_depth == u32::MAX {
        min_leaf_depth = 0;
    }

    Stats {
        reachable,
        interior,
        leaves,
        min_leaf_depth,
        max_depth,
        depth_histogram: histogram,
    }
}

fn parse_fen(fen: &str) -> Option<Chess> {
    let f: Fen = fen.parse().ok()?;
    f.into_position(CastlingMode::Standard).ok()
}

fn canonical_fen(pos: &Chess) -> String {
    let mut s = String::with_capacity(96);
    let epd = Epd::from_position(pos.clone(), EnPassantMode::Legal);
    epd.append_to_string(&mut s);
    s.push_str(" 0 1");
    s
}
