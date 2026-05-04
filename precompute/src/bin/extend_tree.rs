//! Extends an existing tree.json by re-querying bot data with a tiered
//! popular-move filter so previously bot-OOB nodes get repaired.
//!
//! Behaviour:
//!   - Reads tree.json read-only.
//!   - At each FEN visited during the per-color BFS:
//!       * If FEN is in the existing tree AND has non-empty popular_moves:
//!         leave it alone (the strict filter already picked the right set;
//!         the tiered filter would return the same thing).
//!       * If FEN is in the existing tree AND popular_moves is empty:
//!         re-query bot data with the tiered filter (primary, then
//!         fallback). Don't re-run Stockfish.
//!       * If FEN is new (discovered via newly-allowed bot moves): run
//!         Stockfish, query popular_moves with the tiered filter, store.
//!   - Expansion follows the same per-color rule as build_tree.
//!   - Output written atomically to a NEW file. Refuses to touch the input.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Parser;
use crossbeam_channel::{Receiver, Sender, bounded};
use memmap2::Mmap;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};
use shakmaty::fen::{Epd, Fen};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color, EnPassantMode, Position};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Parser, Debug)]
#[command(
    name = "extend-tree",
    version,
    about = "Repair tree.json by adding bot moves at previously-OOB nodes via a tiered filter"
)]
struct Args {
    /// Path to existing tree.json (read-only).
    #[arg(long, default_value = "data/tree.json")]
    input_tree: PathBuf,
    /// Path to raw positions.bin.
    #[arg(long, default_value = "data/positions.bin")]
    bot_data: PathBuf,
    /// Output JSON path. Refuses to start if this file already exists or is
    /// the same path as --input-tree.
    #[arg(long, default_value = "data/tree_extended.json")]
    output: PathBuf,

    #[arg(long, default_value_t = 20)]
    max_depth: u32,

    /// Stockfish settings; must match the values the original tree was
    /// built with so the data stays internally consistent.
    #[arg(long, default_value = "stockfish")]
    sf_path: String,
    #[arg(long, default_value_t = 14)]
    sf_depth: u32,
    #[arg(long, default_value_t = 3)]
    sf_multipv: u32,
    #[arg(long, default_value_t = 256)]
    sf_hash_mb: u32,
    #[arg(long, default_value_t = 20)]
    sf_cp_window: i32,
    #[arg(long, default_value_t = 0)]
    workers: usize,

    /// Sparse index granularity (one entry per N records of bot data).
    #[arg(long, default_value_t = 1000)]
    index_every: usize,

    /// Primary popularity filter: keep moves with count >= max(this, pct * total).
    #[arg(long, default_value_t = 50)]
    primary_min_count: u64,
    #[arg(long, default_value_t = 0.005)]
    primary_min_pct: f64,
    /// Fallback popularity filter, applied only when the primary returns
    /// zero moves. Looser thresholds; intended to keep deep/rare positions
    /// from going OOB while still cutting single-game noise.
    #[arg(long, default_value_t = 5)]
    fallback_min_count: u64,
    #[arg(long, default_value_t = 0.0005)]
    fallback_min_pct: f64,

    /// Limit total SF evaluations performed (for testing). 0 = unlimited.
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

    // ----- Safety check 1: refuse if output is the same file as input.
    let in_canon = std::fs::canonicalize(&args.input_tree)
        .with_context(|| format!("canonicalize input {:?}", args.input_tree))?;
    if let Some(parent) = args.output.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    if let Ok(out_canon) = std::fs::canonicalize(&args.output) {
        if in_canon == out_canon {
            bail!(
                "refusing: output {:?} is the same file as --input-tree {:?}",
                args.output,
                args.input_tree
            );
        }
    }
    // ----- Safety check 2: refuse to overwrite an existing output.
    if args.output.exists() {
        bail!(
            "refusing: output {:?} already exists; delete it manually first",
            args.output
        );
    }
    // ----- Safety check 3: refuse if .tmp output exists (leftover from a crashed run).
    let tmp_output = tmp_path_for(&args.output);
    if tmp_output.exists() {
        bail!(
            "refusing: stale temp file {:?} exists; delete it manually first",
            tmp_output
        );
    }

    let workers = if args.workers == 0 {
        thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
    } else {
        args.workers
    };

    eprintln!("Loading tree {:?}...", args.input_tree);
    let load_start = Instant::now();
    let mut visited: FxHashMap<String, NodeData> = load_tree(&args.input_tree)?;
    eprintln!(
        "  {} nodes loaded in {:?}",
        visited.len(),
        load_start.elapsed()
    );
    let initial_node_count = visited.len();
    let initial_empty_popular = visited
        .values()
        .filter(|n| n.popular_moves.is_empty())
        .count();
    eprintln!(
        "  of which {} have empty popular_moves (eligible for repair)",
        initial_empty_popular
    );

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
        "  {} entries in {:?}",
        index.len(),
        idx_start.elapsed()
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
                eprintln!("[sf worker {}] fatal: {:?}", i, e);
            }
        }));
    }
    drop(req_rx);
    drop(resp_tx);

    eprintln!("BFS from std start to depth {} (per color)...", args.max_depth);

    let stats = Arc::new(BfsStats::default());
    let bfs_start = Instant::now();

    bfs_pass(
        Color::White,
        "player=white",
        &mut visited,
        &bot_mmap,
        &index,
        &req_tx,
        &resp_rx,
        &args,
        workers,
        &stats,
    )?;
    bfs_pass(
        Color::Black,
        "player=black",
        &mut visited,
        &bot_mmap,
        &index,
        &req_tx,
        &resp_rx,
        &args,
        workers,
        &stats,
    )?;

    drop(req_tx);
    for h in handles {
        let _ = h.join();
    }

    eprintln!(
        "BFS complete in {:?}: {} nodes (was {}, +{} new)",
        bfs_start.elapsed(),
        visited.len(),
        initial_node_count,
        visited.len() - initial_node_count,
    );

    eprintln!(
        "\nEvaluations: SF runs={}  cached_reuses={}  popular_relookups={}",
        stats.sf_runs.load(Ordering::Relaxed),
        stats.cached_reuses.load(Ordering::Relaxed),
        stats.popular_relookups.load(Ordering::Relaxed),
    );

    eprintln!("Writing tree to {:?} (atomic via .tmp + rename)...", args.output);
    write_tree_atomic(&args.output, &visited)?;
    let out_size = std::fs::metadata(&args.output)?.len();
    eprintln!(
        "  wrote {} nodes, {:.1} MiB",
        visited.len(),
        out_size as f64 / (1024.0 * 1024.0)
    );
    eprintln!("Done.");
    Ok(())
}

#[derive(Default)]
struct BfsStats {
    sf_runs: AtomicU64,
    cached_reuses: AtomicU64,
    popular_relookups: AtomicU64,
    new_nodes_discovered: AtomicU64,
}

fn tmp_path_for(out: &Path) -> PathBuf {
    let mut p = out.as_os_str().to_owned();
    p.push(".tmp");
    PathBuf::from(p)
}

// ---------------------------------------------------------------------------
// Tree I/O
// ---------------------------------------------------------------------------

fn load_tree(path: &Path) -> Result<FxHashMap<String, NodeData>> {
    let f = File::open(path).with_context(|| format!("open {:?}", path))?;
    let r = BufReader::with_capacity(16 * 1024 * 1024, f);
    let map: FxHashMap<String, NodeData> =
        serde_json::from_reader(r).context("deserialize tree.json")?;
    Ok(map)
}

fn write_tree_atomic(path: &Path, visited: &FxHashMap<String, NodeData>) -> Result<()> {
    let tmp = tmp_path_for(path);
    {
        let f = File::create(&tmp).with_context(|| format!("create {:?}", tmp))?;
        let mut w = BufWriter::with_capacity(16 * 1024 * 1024, f);
        serde_json::to_writer(&mut w, visited).context("serialize tree")?;
        w.flush()?;
        let inner = w
            .into_inner()
            .map_err(|e| anyhow::anyhow!("flush BufWriter: {:?}", e))?;
        inner.sync_all().context("fsync output")?;
    }
    std::fs::rename(&tmp, path)
        .with_context(|| format!("rename {:?} -> {:?}", tmp, path))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Sparse index over raw positions.bin
// ---------------------------------------------------------------------------

fn build_sparse_index(bytes: &[u8], every_n: usize) -> SparseIndex {
    let mut index: SparseIndex = Vec::new();
    let mut offset: usize = 0;
    let mut record_count: usize = 0;
    let mut last_indexed: Option<Vec<u8>> = None;

    while offset < bytes.len() {
        let record_start = offset;
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2;
        let fen_off = offset;
        offset += fen_len;
        let uci_len = bytes[offset] as usize;
        offset += 1 + uci_len;
        offset += 8;

        if record_count % every_n == 0 {
            let fen = &bytes[fen_off..fen_off + fen_len];
            let differs = match &last_indexed {
                Some(last) => last.as_slice() != fen,
                None => true,
            };
            if differs {
                index.push((fen.into(), record_start as u64));
                last_indexed = Some(fen.to_vec());
            }
        }
        record_count += 1;
    }
    index
}

/// Returns (raw_moves, total_count) for a FEN. Caller applies filtering.
fn lookup_raw_moves_at_fen(
    bytes: &[u8],
    index: &SparseIndex,
    target_fen: &[u8],
) -> (Vec<(String, u64)>, u64) {
    if index.is_empty() {
        return (Vec::new(), 0);
    }

    let pp = index.partition_point(|(f, _)| f.as_ref() <= target_fen);
    let start_idx = if pp == 0 { 0 } else { pp - 1 };
    let mut offset = index[start_idx].1 as usize;

    let mut moves: Vec<(String, u64)> = Vec::new();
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
                moves.push((String::from_utf8_lossy(uci).into_owned(), count));
            }
        }
    }
    (moves, total)
}

/// Tiered filter: try the primary thresholds first; if it returns zero moves,
/// fall back to the looser thresholds. Result is sorted by count descending.
fn lookup_popular_tiered(
    bytes: &[u8],
    index: &SparseIndex,
    target_fen: &[u8],
    primary_min_count: u64,
    primary_min_pct: f64,
    fallback_min_count: u64,
    fallback_min_pct: f64,
) -> Vec<PopularMove> {
    let (raw, total) = lookup_raw_moves_at_fen(bytes, index, target_fen);
    if raw.is_empty() {
        return Vec::new();
    }

    let primary_threshold =
        primary_min_count.max((total as f64 * primary_min_pct).floor() as u64);
    let mut primary: Vec<PopularMove> = raw
        .iter()
        .filter(|(_, c)| *c >= primary_threshold)
        .map(|(u, c)| PopularMove {
            uci: u.clone(),
            count: *c,
        })
        .collect();
    if !primary.is_empty() {
        primary.sort_by(|a, b| b.count.cmp(&a.count));
        return primary;
    }

    let fallback_threshold =
        fallback_min_count.max((total as f64 * fallback_min_pct).floor() as u64);
    let mut fallback: Vec<PopularMove> = raw
        .into_iter()
        .filter(|(_, c)| *c >= fallback_threshold)
        .map(|(u, c)| PopularMove { uci: u, count: c })
        .collect();
    fallback.sort_by(|a, b| b.count.cmp(&a.count));
    fallback
}

// ---------------------------------------------------------------------------
// Stockfish worker (one child process per worker)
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

    writeln!(stdin, "uci")?;
    drain_until(&mut reader, "uciok")?;
    write_setoption(&mut stdin, "Threads", "1")?;
    write_setoption(&mut stdin, "Hash", &hash_mb.to_string())?;
    write_setoption(&mut stdin, "MultiPV", &multipv.to_string())?;
    writeln!(stdin, "isready")?;
    drain_until(&mut reader, "readyok")?;

    while let Ok(req) = req_rx.recv() {
        match eval_one(&mut stdin, &mut reader, &req.fen, depth, multipv) {
            Ok(moves) => {
                let _ = resp_tx.send(EvalResponse {
                    fen: req.fen,
                    moves,
                });
            }
            Err(_) => {
                let _ = resp_tx.send(EvalResponse {
                    fen: req.fen,
                    moves: Vec::new(),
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
// BFS pass
// ---------------------------------------------------------------------------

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
    stats: &BfsStats,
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
        stats.new_nodes_discovered.fetch_add(1, Ordering::Relaxed);
    }
    queue.push_back((START_FEN.to_string(), 0));
    enqueued.insert(START_FEN.to_string());

    let mut nodes_processed: u64 = 0;
    let mut last_progress_log = Instant::now();
    // Snapshots of (sf_runs, reuses, t) at last log to compute interval rate.
    let mut last_progress_sf: u64 = stats.sf_runs.load(Ordering::Relaxed);
    let mut last_progress_t = Instant::now();
    let pass_started = Instant::now();
    let stop = Arc::new(AtomicBool::new(false));

    loop {
        // Refill: pop positions and either dispatch SF or expand directly
        // (when the cached node already has the data we need).
        while in_flight < max_in_flight {
            let Some((fen, depth)) = queue.pop_front() else {
                break;
            };
            if args.limit > 0 && stats.sf_runs.load(Ordering::Relaxed) as usize >= args.limit {
                stop.store(true, Ordering::Relaxed);
                break;
            }

            let cached = visited.get(&fen).cloned();
            let need_sf = match &cached {
                Some(node) => !node.evaluated,
                None => true,
            };

            if need_sf {
                req_tx
                    .send(EvalRequest { fen: fen.clone() })
                    .context("send eval request")?;
                in_flight += 1;
            } else {
                // Cached and evaluated. We may still need to repair empty
                // popular_moves before expanding.
                let needs_relookup = cached
                    .as_ref()
                    .map(|n| n.popular_moves.is_empty())
                    .unwrap_or(true);
                if needs_relookup {
                    let popular = lookup_popular_tiered(
                        bot_mmap,
                        index,
                        fen.as_bytes(),
                        args.primary_min_count,
                        args.primary_min_pct,
                        args.fallback_min_count,
                        args.fallback_min_pct,
                    );
                    if let Some(node) = visited.get_mut(&fen) {
                        node.popular_moves = popular;
                    }
                    stats.popular_relookups.fetch_add(1, Ordering::Relaxed);
                }
                stats.cached_reuses.fetch_add(1, Ordering::Relaxed);
                expand_for_color(
                    &fen,
                    depth,
                    player_color,
                    args,
                    &mut enqueued,
                    &mut queue,
                    visited,
                    stats,
                );
                nodes_processed += 1;
            }
        }

        if in_flight == 0 && queue.is_empty() {
            break;
        }
        if stop.load(Ordering::Relaxed) && in_flight == 0 {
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

        let fen = resp.fen.clone();
        update_node_with_eval(resp, args, bot_mmap, index, visited);
        stats.sf_runs.fetch_add(1, Ordering::Relaxed);

        let depth = visited.get(&fen).map(|n| n.depth).unwrap_or(0);
        expand_for_color(
            &fen,
            depth,
            player_color,
            args,
            &mut enqueued,
            &mut queue,
            visited,
            stats,
        );

        // Periodic progress log. Emits every 5 seconds to stderr so it
        // shows up under tee/pipes (no TTY needed).
        if last_progress_log.elapsed() >= Duration::from_secs(5) {
            let elapsed = pass_started.elapsed().as_secs_f64();
            let sf_runs = stats.sf_runs.load(Ordering::Relaxed);
            let reuses = stats.cached_reuses.load(Ordering::Relaxed);
            let relookups = stats.popular_relookups.load(Ordering::Relaxed);
            let new_disc = stats.new_nodes_discovered.load(Ordering::Relaxed);
            let interval_secs = last_progress_t.elapsed().as_secs_f64().max(0.001);
            let interval_rate = (sf_runs - last_progress_sf) as f64 / interval_secs;
            let avg_rate = sf_runs as f64 / elapsed.max(0.001);
            eprintln!(
                "[{:>13}] t={:>5.0}s  sf={:>6}  cached={:>7}  relookup={:>7}  new={:>6}  pending={:>3}  queue={:>6}  visited={:>7}  sf-rate={:>5.1}/s (avg {:.1}/s)",
                pass_label,
                elapsed,
                sf_runs,
                reuses,
                relookups,
                new_disc,
                in_flight,
                queue.len(),
                visited.len(),
                interval_rate,
                avg_rate,
            );
            last_progress_log = Instant::now();
            last_progress_sf = sf_runs;
            last_progress_t = Instant::now();
        }
    }

    eprintln!(
        "\n[{}] done in {:?}: visited_total={} sf_runs_so_far={} reuses_so_far={} relookups_so_far={}",
        pass_label,
        pass_started.elapsed(),
        visited.len(),
        stats.sf_runs.load(Ordering::Relaxed),
        stats.cached_reuses.load(Ordering::Relaxed),
        stats.popular_relookups.load(Ordering::Relaxed),
    );
    let _ = nodes_processed;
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
        // Shouldn't normally happen (we only dispatch SF for non-evaluated),
        // but be defensive: keep cached engine, refresh popular if empty.
        if let Some(node) = visited.get_mut(&fen) {
            if node.popular_moves.is_empty() {
                node.popular_moves = lookup_popular_tiered(
                    bot_mmap,
                    index,
                    fen.as_bytes(),
                    args.primary_min_count,
                    args.primary_min_pct,
                    args.fallback_min_count,
                    args.fallback_min_pct,
                );
            }
        }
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
    let popular = lookup_popular_tiered(
        bot_mmap,
        index,
        fen.as_bytes(),
        args.primary_min_count,
        args.primary_min_pct,
        args.fallback_min_count,
        args.fallback_min_pct,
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
    stats: &BfsStats,
) {
    if depth + 1 > args.max_depth {
        return;
    }

    let pos = match parse_fen(fen) {
        Some(p) => p,
        None => return,
    };
    let is_player_turn = pos.turn() == player_color;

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
            stats.new_nodes_discovered.fetch_add(1, Ordering::Relaxed);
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

fn normalize(cp: Option<i32>, mate: Option<i32>) -> i32 {
    if let Some(m) = mate {
        if m > 0 {
            30000 - m
        } else {
            -30000 - m
        }
    } else if let Some(c) = cp {
        c
    } else {
        0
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

fn side_char(pos: &Chess) -> char {
    match pos.turn() {
        Color::White => 'w',
        Color::Black => 'b',
    }
}

#[allow(dead_code)]
fn _read_marker(_: &dyn Read) {}
