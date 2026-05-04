//! Combined tree builder.
//!
//! BFS from the standard starting position to depth `--max-depth` (default
//! 20 plies). Each visited FEN gets:
//!   - A Stockfish eval (top-N moves with cp/mate, plus position cp/mate).
//!   - The popular bot moves at this position, queried directly out of the
//!     raw `positions.bin` via a sparse in-memory index.
//!
//! Children to expand are the union of:
//!   - Engine moves within `--sf-cp-window` of the best engine score.
//!   - Popular bot moves passing `--bot-min-count` / `--bot-min-pct`.
//!
//! The output is a JSON map FEN -> NodeData. The trainer determines whose
//! turn it is at runtime (depending on player color) and uses the
//! engine-move set vs popular-move set accordingly.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Parser;
use crossbeam_channel::{Receiver, Sender, bounded};
use indicatif::{ProgressBar, ProgressStyle};
use memmap2::Mmap;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use shakmaty::fen::{Epd, Fen};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Position};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Parser, Debug)]
#[command(name = "build-tree", version, about = "Build the trainer tree")]
struct Args {
    /// Path to raw positions.bin (sorted (fen, uci, count)).
    #[arg(long, default_value = "data/positions.bin")]
    bot_data: PathBuf,
    /// Output JSON file containing the tree.
    #[arg(long, default_value = "data/tree.json")]
    output: PathBuf,
    /// Max plies from root.
    #[arg(long, default_value_t = 20)]
    max_depth: u32,
    /// Stockfish path. Must be a UCI engine binary.
    #[arg(long, default_value = "stockfish")]
    sf_path: String,
    /// Search depth per Stockfish eval.
    #[arg(long, default_value_t = 14)]
    sf_depth: u32,
    /// Stockfish MultiPV. We extract this many top moves per position.
    #[arg(long, default_value_t = 3)]
    sf_multipv: u32,
    /// Hash MB per Stockfish worker.
    #[arg(long, default_value_t = 256)]
    sf_hash_mb: u32,
    /// Centipawn window: keep engine moves within this many cp of the best.
    #[arg(long, default_value_t = 20)]
    sf_cp_window: i32,
    /// Number of Stockfish workers. 0 = available_parallelism.
    #[arg(long, default_value_t = 0)]
    workers: usize,
    /// Sparse index: store one entry per N records of bot data. Smaller N
    /// = larger index, faster lookups.
    #[arg(long, default_value_t = 1000)]
    index_every: usize,
    /// Bot move filter: primary absolute floor.
    #[arg(long, default_value_t = 50)]
    bot_min_count: u64,
    /// Bot move filter: primary relative floor (0.005 = 0.5%).
    #[arg(long, default_value_t = 0.005)]
    bot_min_pct: f64,
    /// Bot move filter: fallback absolute floor (used only when the primary
    /// returns zero moves at a position). Looser than the primary so deep
    /// or rare positions still get bot continuations.
    #[arg(long, default_value_t = 5)]
    bot_fallback_min_count: u64,
    /// Bot move filter: fallback relative floor (0.0005 = 0.05%).
    #[arg(long, default_value_t = 0.0005)]
    bot_fallback_min_pct: f64,
    /// Limit total positions processed (0 = no limit).
    #[arg(long, default_value_t = 0)]
    limit: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct EngineMove {
    uci: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mate: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct PopularMove {
    uci: String,
    count: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct NodeData {
    side: char,
    depth: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    engine_cp: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    engine_mate: Option<i32>,
    engine_moves: Vec<EngineMove>,
    popular_moves: Vec<PopularMove>,
    /// Whether this node was actually evaluated (vs being a placeholder
    /// because we hit max_depth or some error).
    evaluated: bool,
}

impl NodeData {
    fn placeholder(depth: u32, side: char) -> Self {
        Self {
            side,
            depth,
            engine_cp: None,
            engine_mate: None,
            engine_moves: Vec::new(),
            popular_moves: Vec::new(),
            evaluated: false,
        }
    }
}

#[derive(Clone, Debug)]
struct EvalRequest {
    fen: String,
}

#[derive(Clone, Debug)]
struct EvalResponse {
    fen: String,
    moves: Vec<RawLine>,
    error: Option<String>,
}

#[derive(Clone, Debug)]
struct RawLine {
    multipv: u32,
    cp: Option<i32>,
    mate: Option<i32>,
    first_move: String,
}

type SparseIndex = Vec<(Box<[u8]>, u64)>;

fn main() -> Result<()> {
    let args = Args::parse();
    let workers = if args.workers == 0 {
        thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
    } else {
        args.workers
    };

    eprintln!("Opening bot data {:?}...", args.bot_data);
    let bot_file =
        File::open(&args.bot_data).with_context(|| format!("open {:?}", args.bot_data))?;
    let bot_mmap = unsafe { Mmap::map(&bot_file).context("mmap bot data")? };
    eprintln!(
        "  mapped {:.1} GiB",
        bot_mmap.len() as f64 / (1u64 << 30) as f64
    );

    eprintln!(
        "Building sparse index (every {} records)...",
        args.index_every
    );
    let idx_start = Instant::now();
    let index = build_sparse_index(&bot_mmap, args.index_every);
    eprintln!(
        "  {} entries in {:?} ({:.1} MiB)",
        index.len(),
        idx_start.elapsed(),
        index.iter().map(|(f, _)| f.len() + 8).sum::<usize>() as f64 / (1024.0 * 1024.0)
    );

    eprintln!(
        "Spawning {} Stockfish workers (depth={}, multiPV={}, hash={} MB each)...",
        workers, args.sf_depth, args.sf_multipv, args.sf_hash_mb
    );
    let (req_tx, req_rx) = bounded::<EvalRequest>(workers * 4);
    let (resp_tx, resp_rx) = bounded::<EvalResponse>(workers * 4);

    let mut handles = Vec::with_capacity(workers);
    for i in 0..workers {
        let req_rx = req_rx.clone();
        let resp_tx = resp_tx.clone();
        let path = args.sf_path.clone();
        let depth = args.sf_depth;
        let multipv = args.sf_multipv;
        let hash_mb = args.sf_hash_mb;
        handles.push(thread::spawn(move || {
            if let Err(e) = run_sf_worker(req_rx, resp_tx, &path, depth, multipv, hash_mb, i) {
                eprintln!("[worker {}] fatal: {:?}", i, e);
            }
        }));
    }
    drop(req_rx);
    drop(resp_tx);

    eprintln!("BFS from std start to depth {}...", args.max_depth);
    let bar = ProgressBar::new_spinner();
    bar.set_style(ProgressStyle::with_template("{spinner} {msg}").unwrap());
    bar.enable_steady_tick(Duration::from_millis(250));
    let bfs_start = Instant::now();

    let visited = run_bfs(
        &bot_mmap,
        &index,
        &req_tx,
        &resp_rx,
        &args,
        workers,
        &bar,
    )?;

    drop(req_tx);
    for h in handles {
        let _ = h.join();
    }

    bar.finish_with_message(format!(
        "BFS complete: {} nodes in {:?}",
        visited.len(),
        bfs_start.elapsed()
    ));

    eprintln!("Writing tree to {:?}...", args.output);
    write_tree(&args.output, &visited)?;
    let out_size = std::fs::metadata(&args.output)?.len();
    eprintln!(
        "  output size: {:.1} MiB ({} nodes)",
        out_size as f64 / (1024.0 * 1024.0),
        visited.len()
    );
    eprintln!("Done.");
    Ok(())
}

// ---------------------------------------------------------------------------
// Sparse index over raw positions.bin
// ---------------------------------------------------------------------------

fn build_sparse_index(bytes: &[u8], every_n: usize) -> SparseIndex {
    let mut index: SparseIndex = Vec::new();
    let mut offset: usize = 0;
    let mut record_count: usize = 0;
    let mut last_indexed_fen: Option<Vec<u8>> = None;

    while offset < bytes.len() {
        let record_start = offset;
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2;
        let fen_off = offset;
        offset += fen_len;
        let uci_len = bytes[offset] as usize;
        offset += 1 + uci_len;
        offset += 8; // count

        if record_count % every_n == 0 {
            let fen = &bytes[fen_off..fen_off + fen_len];
            // Avoid duplicate consecutive index entries with identical FEN.
            let differs = match &last_indexed_fen {
                Some(last) => last.as_slice() != fen,
                None => true,
            };
            if differs {
                index.push((fen.into(), record_start as u64));
                last_indexed_fen = Some(fen.to_vec());
            }
        }
        record_count += 1;
    }
    index
}

/// Tiered popularity lookup. Tries the primary thresholds first; if they
/// return zero moves, falls back to the looser thresholds. Sorted by count
/// descending.
fn lookup_popular_moves(
    bytes: &[u8],
    index: &SparseIndex,
    target_fen: &[u8],
    primary_min_count: u64,
    primary_min_pct: f64,
    fallback_min_count: u64,
    fallback_min_pct: f64,
) -> Vec<PopularMove> {
    if index.is_empty() {
        return Vec::new();
    }

    let pp = index.partition_point(|(f, _)| f.as_ref() <= target_fen);
    let start_idx = if pp == 0 { 0 } else { pp - 1 };
    let mut offset = index[start_idx].1 as usize;

    let mut group: Vec<(Vec<u8>, u64)> = Vec::new();
    let mut total: u64 = 0;

    while offset < bytes.len() {
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        let fen_off = offset + 2;
        let fen = &bytes[fen_off..fen_off + fen_len];

        let cmp = fen.cmp(target_fen);
        match cmp {
            std::cmp::Ordering::Less => {
                let uci_len = bytes[fen_off + fen_len] as usize;
                offset = fen_off + fen_len + 1 + uci_len + 8;
                continue;
            }
            std::cmp::Ordering::Greater => break,
            std::cmp::Ordering::Equal => {
                offset = fen_off + fen_len;
                let uci_len = bytes[offset] as usize;
                offset += 1;
                let uci = &bytes[offset..offset + uci_len];
                offset += uci_len;
                let count = u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
                offset += 8;
                total += count;
                group.push((uci.to_vec(), count));
            }
        }
    }

    if group.is_empty() {
        return Vec::new();
    }

    // Primary tier.
    let primary_threshold =
        primary_min_count.max((total as f64 * primary_min_pct).floor() as u64);
    let mut primary: Vec<PopularMove> = group
        .iter()
        .filter(|(_, c)| *c >= primary_threshold)
        .map(|(u, c)| PopularMove {
            uci: String::from_utf8_lossy(u).into_owned(),
            count: *c,
        })
        .collect();
    if !primary.is_empty() {
        primary.sort_by(|a, b| b.count.cmp(&a.count));
        return primary;
    }

    // Fallback tier (only reached when the primary returned nothing).
    let fallback_threshold =
        fallback_min_count.max((total as f64 * fallback_min_pct).floor() as u64);
    let mut fallback: Vec<PopularMove> = group
        .into_iter()
        .filter(|(_, c)| *c >= fallback_threshold)
        .map(|(u, c)| PopularMove {
            uci: String::from_utf8_lossy(&u).into_owned(),
            count: c,
        })
        .collect();
    fallback.sort_by(|a, b| b.count.cmp(&a.count));
    fallback
}

// ---------------------------------------------------------------------------
// Stockfish worker: one child process per worker, UCI over stdio
// ---------------------------------------------------------------------------

fn run_sf_worker(
    req_rx: Receiver<EvalRequest>,
    resp_tx: Sender<EvalResponse>,
    sf_path: &str,
    depth: u32,
    multipv: u32,
    hash_mb: u32,
    worker_id: usize,
) -> Result<()> {
    let mut child: Child = Command::new(sf_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("spawn stockfish (worker {})", worker_id))?;
    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::with_capacity(64 * 1024, stdout);

    // UCI handshake.
    writeln!(stdin, "uci")?;
    drain_until(&mut reader, "uciok")?;

    write_setoption(&mut stdin, "Threads", "1")?;
    write_setoption(&mut stdin, "Hash", &hash_mb.to_string())?;
    write_setoption(&mut stdin, "MultiPV", &multipv.to_string())?;
    writeln!(stdin, "isready")?;
    drain_until(&mut reader, "readyok")?;

    while let Ok(req) = req_rx.recv() {
        let res = eval_one(&mut stdin, &mut reader, &req.fen, depth, multipv);
        match res {
            Ok(moves) => {
                let _ = resp_tx.send(EvalResponse {
                    fen: req.fen,
                    moves,
                    error: None,
                });
            }
            Err(e) => {
                let _ = resp_tx.send(EvalResponse {
                    fen: req.fen,
                    moves: Vec::new(),
                    error: Some(format!("{:?}", e)),
                });
            }
        }
    }

    let _ = writeln!(stdin, "quit");
    let _ = child.wait();
    Ok(())
}

fn write_setoption(stdin: &mut ChildStdin, name: &str, value: &str) -> Result<()> {
    writeln!(stdin, "setoption name {} value {}", name, value)?;
    Ok(())
}

fn drain_until<R: BufRead>(reader: &mut R, marker: &str) -> Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            bail!("Stockfish closed waiting for '{}'", marker);
        }
        if line.trim() == marker {
            return Ok(());
        }
    }
}

fn eval_one<R: BufRead>(
    stdin: &mut ChildStdin,
    reader: &mut R,
    fen: &str,
    depth: u32,
    multipv: u32,
) -> Result<Vec<RawLine>> {
    writeln!(stdin, "position fen {}", fen)?;
    writeln!(stdin, "go depth {}", depth)?;

    let mut current: FxHashMap<u32, RawLine> = FxHashMap::default();
    let mut current_depth: u32 = 0;
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            bail!("Stockfish EOF during search");
        }
        let trimmed = line.trim();

        if trimmed.starts_with("info ") {
            if let Some((d, parsed)) = parse_info_line(trimmed) {
                if d > current_depth {
                    current.clear();
                    current_depth = d;
                }
                if d == current_depth {
                    current.insert(parsed.multipv, parsed);
                }
            }
        } else if trimmed.starts_with("bestmove") {
            break;
        }
    }

    let mut out: Vec<RawLine> = (1..=multipv)
        .filter_map(|mp| current.remove(&mp))
        .collect();
    out.sort_by_key(|l| l.multipv);
    Ok(out)
}

fn parse_info_line(line: &str) -> Option<(u32, RawLine)> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }

    let mut depth: u32 = 0;
    let mut multipv: u32 = 0;
    let mut cp: Option<i32> = None;
    let mut mate: Option<i32> = None;
    let mut first_move: Option<String> = None;

    while let Some(tok) = tokens.next() {
        match tok {
            "depth" => {
                if let Some(v) = tokens.next() {
                    depth = v.parse().unwrap_or(0);
                }
            }
            "multipv" => {
                if let Some(v) = tokens.next() {
                    multipv = v.parse().unwrap_or(0);
                }
            }
            "score" => {
                if let Some(kind) = tokens.next() {
                    if let Some(val_s) = tokens.next() {
                        if let Ok(val) = val_s.parse::<i32>() {
                            match kind {
                                "cp" => cp = Some(val),
                                "mate" => mate = Some(val),
                                _ => {}
                            }
                        }
                    }
                }
            }
            "pv" => {
                first_move = tokens.next().map(|s| s.to_string());
                break;
            }
            _ => {}
        }
    }

    if multipv == 0 {
        return None;
    }
    let first = first_move?;
    Some((
        depth,
        RawLine {
            multipv,
            cp,
            mate,
            first_move: first,
        },
    ))
}

// ---------------------------------------------------------------------------
// BFS tree builder
//
// Two passes, one per player color. The shared `visited` map caches
// Stockfish evaluations so each unique FEN is only sent to SF once across
// both passes. Each pass tracks its own `enqueued` set so children are
// re-traversed with the correct expansion rule for that color.
//
// Expansion rule: at a FEN with side(F) == player_color, we expand
// engine_moves (the player's allowed moves). Otherwise we expand
// popular_moves (the bot's likely replies).
// ---------------------------------------------------------------------------

fn run_bfs(
    bot_mmap: &[u8],
    index: &SparseIndex,
    req_tx: &Sender<EvalRequest>,
    resp_rx: &Receiver<EvalResponse>,
    args: &Args,
    workers: usize,
    bar: &ProgressBar,
) -> Result<FxHashMap<String, NodeData>> {
    let mut visited: FxHashMap<String, NodeData> = FxHashMap::default();

    bfs_pass(
        Color::White,
        "player=white",
        &mut visited,
        bot_mmap,
        index,
        req_tx,
        resp_rx,
        args,
        workers,
        bar,
    )?;

    bfs_pass(
        Color::Black,
        "player=black",
        &mut visited,
        bot_mmap,
        index,
        req_tx,
        resp_rx,
        args,
        workers,
        bar,
    )?;

    Ok(visited)
}

fn bfs_pass(
    player_color: Color,
    pass_label: &str,
    visited: &mut FxHashMap<String, NodeData>,
    bot_mmap: &[u8],
    index: &SparseIndex,
    req_tx: &Sender<EvalRequest>,
    resp_rx: &Receiver<EvalResponse>,
    args: &Args,
    workers: usize,
    bar: &ProgressBar,
) -> Result<()> {
    let mut enqueued: FxHashSet<String> = FxHashSet::default();
    let mut queue: VecDeque<(String, u32)> = VecDeque::new();
    let max_in_flight = workers * 4;
    let mut in_flight: usize = 0;

    let start_pos = parse_fen(START_FEN).expect("std start FEN");
    let start_side = side_char(&start_pos);
    if !visited.contains_key(START_FEN) {
        visited.insert(
            START_FEN.to_string(),
            NodeData::placeholder(0, start_side),
        );
    }
    queue.push_back((START_FEN.to_string(), 0));
    enqueued.insert(START_FEN.to_string());

    let mut nodes_processed: u64 = 0;
    let mut nodes_evaluated_this_pass: u64 = 0;
    let mut nodes_reused: u64 = 0;
    let mut last_bar_msg = Instant::now();
    let pass_started = Instant::now();

    loop {
        // Refill: pop positions, dispatch SF evals for unevaluated ones,
        // expand directly for ones already cached.
        while in_flight < max_in_flight {
            let Some((fen, depth)) = queue.pop_front() else {
                break;
            };

            if args.limit > 0 && nodes_processed as usize + in_flight >= args.limit {
                break;
            }

            let already_evaluated = visited
                .get(&fen)
                .map(|n| n.evaluated)
                .unwrap_or(false);

            if already_evaluated {
                nodes_reused += 1;
                expand_for_color(
                    &fen,
                    depth,
                    player_color,
                    args,
                    &mut enqueued,
                    &mut queue,
                    visited,
                );
                continue;
            }

            req_tx
                .send(EvalRequest { fen: fen.clone() })
                .context("send eval request")?;
            in_flight += 1;
        }

        if in_flight == 0 && queue.is_empty() {
            break;
        }
        if args.limit > 0 && nodes_processed as usize >= args.limit && in_flight == 0 {
            break;
        }

        let resp = match resp_rx.recv_timeout(Duration::from_secs(120)) {
            Ok(r) => r,
            Err(_) => {
                eprintln!(
                    "[{}] Warning: 120s timeout waiting for SF response (in_flight={})",
                    pass_label, in_flight
                );
                continue;
            }
        };
        in_flight -= 1;
        nodes_processed += 1;
        nodes_evaluated_this_pass += 1;

        let fen = resp.fen.clone();
        update_node_with_eval(resp, args, bot_mmap, index, visited);

        let depth = visited.get(&fen).map(|n| n.depth).unwrap_or(0);
        expand_for_color(
            &fen,
            depth,
            player_color,
            args,
            &mut enqueued,
            &mut queue,
            visited,
        );

        if last_bar_msg.elapsed() >= Duration::from_millis(250) {
            let elapsed = pass_started.elapsed().as_secs_f64();
            let rate = nodes_evaluated_this_pass as f64 / elapsed.max(0.001);
            bar.set_message(format!(
                "[{}] eval={} reused={} pending={} queue={} visited={} rate={:.1}/s t={:.1}s",
                pass_label,
                nodes_evaluated_this_pass,
                nodes_reused,
                in_flight,
                queue.len(),
                visited.len(),
                rate,
                elapsed,
            ));
            last_bar_msg = Instant::now();
        }
    }

    eprintln!(
        "\n[{}] done. evaluated={} reused={} visited_total={} elapsed={:?}",
        pass_label,
        nodes_evaluated_this_pass,
        nodes_reused,
        visited.len(),
        pass_started.elapsed(),
    );

    Ok(())
}

fn update_node_with_eval(
    resp: EvalResponse,
    args: &Args,
    bot_mmap: &[u8],
    index: &SparseIndex,
    visited: &mut FxHashMap<String, NodeData>,
) {
    let fen = resp.fen;
    let already = visited.get(&fen).map(|n| n.evaluated).unwrap_or(false);
    if already {
        return;
    }

    let pos = match parse_fen(&fen) {
        Some(p) => p,
        None => {
            if let Some(n) = visited.get_mut(&fen) {
                n.evaluated = true;
            }
            return;
        }
    };
    let side = side_char(&pos);

    let (best_cp, best_mate, engine_moves) = filter_engine_moves(&resp.moves, args.sf_cp_window);
    let popular = lookup_popular_moves(
        bot_mmap,
        index,
        fen.as_bytes(),
        args.bot_min_count,
        args.bot_min_pct,
        args.bot_fallback_min_count,
        args.bot_fallback_min_pct,
    );

    if let Some(node) = visited.get_mut(&fen) {
        node.side = side;
        node.engine_cp = best_cp;
        node.engine_mate = best_mate;
        node.engine_moves = engine_moves;
        node.popular_moves = popular;
        node.evaluated = true;
    }
}

fn expand_for_color(
    fen: &str,
    depth: u32,
    player_color: Color,
    args: &Args,
    enqueued: &mut FxHashSet<String>,
    queue: &mut VecDeque<(String, u32)>,
    visited: &mut FxHashMap<String, NodeData>,
) {
    if depth + 1 > args.max_depth {
        return;
    }

    let pos = match parse_fen(fen) {
        Some(p) => p,
        None => return,
    };
    let is_player_turn = pos.turn() == player_color;

    // Take the appropriate move list. Clone to avoid borrowing visited
    // while we mutate it below.
    let move_ucis: Vec<String> = {
        let Some(node) = visited.get(fen) else {
            return;
        };
        if is_player_turn {
            node.engine_moves.iter().map(|m| m.uci.clone()).collect()
        } else {
            node.popular_moves.iter().map(|m| m.uci.clone()).collect()
        }
    };

    for uci_str in move_ucis {
        let uci: UciMove = match uci_str.parse() {
            Ok(u) => u,
            Err(_) => continue,
        };
        let mv = match uci.to_move(&pos) {
            Ok(m) => m,
            Err(_) => continue,
        };
        let mut child = pos.clone();
        child.play_unchecked(&mv);
        let child_fen = canonical_fen(&child);

        if enqueued.contains(&child_fen) {
            continue;
        }
        enqueued.insert(child_fen.clone());

        if !visited.contains_key(&child_fen) {
            let child_side = side_char(&child);
            visited.insert(
                child_fen.clone(),
                NodeData::placeholder(depth + 1, child_side),
            );
        }
        queue.push_back((child_fen, depth + 1));
    }
}

fn filter_engine_moves(
    raw: &[RawLine],
    cp_window: i32,
) -> (Option<i32>, Option<i32>, Vec<EngineMove>) {
    if raw.is_empty() {
        return (None, None, Vec::new());
    }
    let best = &raw[0];
    let best_norm = normalize(best.cp, best.mate);

    let mut moves = Vec::new();
    for r in raw {
        let r_norm = normalize(r.cp, r.mate);
        if best_norm - r_norm <= cp_window {
            moves.push(EngineMove {
                uci: r.first_move.clone(),
                cp: r.cp,
                mate: r.mate,
            });
        }
    }
    (best.cp, best.mate, moves)
}

/// Maps (cp, mate) to a comparable centipawn-equivalent. Mate scores live
/// far outside the cp range so cp_window comparisons treat them correctly.
fn normalize(cp: Option<i32>, mate: Option<i32>) -> i32 {
    if let Some(m) = mate {
        if m > 0 {
            30000 - m // mate in 1 = 29999 (best), mate in 5 = 29995
        } else {
            -30000 - m // mate in -1 = -29999 (worst), mate in -5 = -29995
        }
    } else if let Some(c) = cp {
        c
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// FEN helpers
// ---------------------------------------------------------------------------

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

fn side_char(pos: &Chess) -> char {
    match pos.turn() {
        Color::White => 'w',
        Color::Black => 'b',
    }
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

fn write_tree(path: &PathBuf, visited: &FxHashMap<String, NodeData>) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let f = File::create(path).with_context(|| format!("create {:?}", path))?;
    let mut w = BufWriter::with_capacity(16 * 1024 * 1024, f);
    serde_json::to_writer(&mut w, visited).context("serialize tree")?;
    w.flush()?;
    Ok(())
}
