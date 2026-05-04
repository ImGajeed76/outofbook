//! Streams a Lichess monthly PGN dump (.pgn.zst) and writes a binary
//! positions file: sorted (fen, uci, count) records.
//!
//! Two phases:
//!   1. Parse the dump in parallel. Each in-memory aggregator flush spills
//!      to a sorted binary segment file.
//!   2. K-way merge all segment files into one final positions file,
//!      summing counts on duplicate keys.

mod scanner;
mod store;
mod walker;

use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use crossbeam_channel::{Receiver, Sender, bounded};
use indicatif::{ProgressBar, ProgressStyle};
use rustc_hash::FxHashMap;

use store::{Aggregator, merge_segments, write_segment};
use walker::{LocalMap, Walker};

/// Bytes of decompressed PGN buffered into one chunk before dispatch to
/// workers. Each chunk holds many complete games (one chunk ~= one
/// worker job). Workers do their own game-boundary scan in parallel,
/// which is what lets us actually use all 16 cores.
const READER_CHUNK_BYTES: usize = 8 * 1024 * 1024;
/// Read-from-zstd buffer used by the reader thread before flushing into a
/// chunk. Smaller than CHUNK_BYTES so the reader makes multiple read calls
/// per chunk dispatch.
const READER_READ_BUF_BYTES: usize = 64 * 1024;

#[derive(Parser, Debug)]
#[command(name = "etl", version, about = "PGN dump → sorted positions binary")]
struct Args {
    /// Path to the .pgn.zst dump.
    #[arg(long)]
    input: PathBuf,
    /// Output positions file (sorted binary).
    #[arg(long, default_value = "data/positions.bin")]
    output: PathBuf,
    /// Directory for intermediate segment files. Cleaned up after merge.
    #[arg(long, default_value = "data/segments")]
    segments_dir: PathBuf,
    /// Skip games where avg(WhiteElo, BlackElo) is below this.
    #[arg(long, default_value_t = 1000)]
    min_avg_rating: i32,
    /// Walk at most this many plies per game.
    #[arg(long, default_value_t = 30)]
    max_plies: u32,
    /// Parser worker count. 0 = use available_parallelism.
    #[arg(long, default_value_t = 0)]
    workers: usize,
    /// Flush aggregator to a segment file when it reaches this many million
    /// entries. Each entry is roughly 200 bytes; tune to fit available RAM.
    #[arg(long, default_value_t = 120)]
    flush_threshold_millions: usize,
    /// Stop after N games. 0 = no limit.
    #[arg(long, default_value_t = 0)]
    limit: u64,
    /// Keep segment files instead of deleting them after merge.
    #[arg(long)]
    keep_segments: bool,
}

struct Counters {
    games_total: AtomicU64,
    games_parsed: AtomicU64,
    games_skipped: AtomicU64,
    tuples_emitted: AtomicU64,
    flushes: AtomicU64,
    rows_written: AtomicU64,
    agg_size: AtomicU64,
}

impl Counters {
    fn new() -> Self {
        Self {
            games_total: AtomicU64::new(0),
            games_parsed: AtomicU64::new(0),
            games_skipped: AtomicU64::new(0),
            tuples_emitted: AtomicU64::new(0),
            flushes: AtomicU64::new(0),
            rows_written: AtomicU64::new(0),
            agg_size: AtomicU64::new(0),
        }
    }
}

fn main() -> Result<()> {
    let args = Args::parse();

    let workers = if args.workers == 0 {
        thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8)
    } else {
        args.workers
    };

    if let Some(parent) = args.output.parent() {
        fs::create_dir_all(parent).ok();
    }
    fs::create_dir_all(&args.segments_dir).context("create segments dir")?;

    let parse_start = Instant::now();
    let segments = run_parse_phase(&args, workers).context("parse phase")?;

    let parse_secs = parse_start.elapsed();
    eprintln!(
        "\nParse phase finished in {:?}. {} segment(s) on disk.",
        parse_secs,
        segments.len()
    );

    if segments.is_empty() {
        eprintln!("No segments produced. Nothing to merge.");
        return Ok(());
    }

    let merge_start = Instant::now();
    eprintln!("Merging segments into {:?}...", args.output);
    let stats = merge_segments(&segments, &args.output).context("merge")?;
    eprintln!(
        "Merge done in {:?}. input_records={} output_records={} (deduped {})",
        merge_start.elapsed(),
        stats.input_records,
        stats.output_records,
        stats.input_records - stats.output_records
    );

    if !args.keep_segments {
        store::cleanup_segments(&segments);
    }

    write_meta_sidecar(&args, parse_secs, merge_start.elapsed(), &stats)?;

    Ok(())
}

fn run_parse_phase(args: &Args, workers: usize) -> Result<Vec<PathBuf>> {
    let file = File::open(&args.input).with_context(|| format!("open {:?}", args.input))?;
    let file_size = file.metadata()?.len();
    drop(file);

    let bar = ProgressBar::new(file_size);
    bar.set_style(
        ProgressStyle::with_template(
            "{msg}\n  [{bar:40.cyan/blue}] {bytes}/{total_bytes}  {bytes_per_sec}  ETA {eta}",
        )?
        .progress_chars("=>-"),
    );
    bar.enable_steady_tick(Duration::from_millis(250));

    let counters = Arc::new(Counters::new());
    let stop = Arc::new(AtomicBool::new(false));
    let segments: Arc<std::sync::Mutex<Vec<PathBuf>>> =
        Arc::new(std::sync::Mutex::new(Vec::new()));

    let (chunk_tx, chunk_rx) = bounded::<Vec<u8>>(workers * 4);
    let (batch_tx, batch_rx) = bounded::<LocalMap>(workers * 4);

    let reader_handle = {
        let bar = bar.clone();
        let stop = Arc::clone(&stop);
        let input = args.input.clone();
        thread::spawn(move || -> Result<()> {
            let f = File::open(&input).context("reopen input")?;
            let counted = bar.wrap_read(f);
            let mut zr =
                zstd::stream::read::Decoder::new(counted).context("zstd decoder")?;

            let mut chunk: Vec<u8> = Vec::with_capacity(READER_CHUNK_BYTES);
            let mut tmp = [0u8; READER_READ_BUF_BYTES];

            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let n = zr.read(&mut tmp).context("read zstd")?;
                if n == 0 {
                    break;
                }
                chunk.extend_from_slice(&tmp[..n]);
                if chunk.len() >= READER_CHUNK_BYTES {
                    let send_chunk = std::mem::replace(
                        &mut chunk,
                        Vec::with_capacity(READER_CHUNK_BYTES),
                    );
                    if chunk_tx.send(send_chunk).is_err() {
                        break;
                    }
                }
            }
            if !chunk.is_empty() {
                let _ = chunk_tx.send(chunk);
            }
            drop(chunk_tx);
            Ok(())
        })
    };

    let mut worker_handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let chunk_rx: Receiver<Vec<u8>> = chunk_rx.clone();
        let batch_tx: Sender<LocalMap> = batch_tx.clone();
        let counters = Arc::clone(&counters);
        let stop = Arc::clone(&stop);
        let limit = args.limit;
        let min_rating = args.min_avg_rating;
        let max_plies = args.max_plies;
        worker_handles.push(thread::spawn(move || {
            run_worker(
                chunk_rx, batch_tx, &counters, &stop, limit, min_rating, max_plies,
            );
        }));
    }
    drop(chunk_rx);
    drop(batch_tx);

    let status_done = Arc::new(AtomicBool::new(false));
    let status_handle = {
        let counters = Arc::clone(&counters);
        let bar = bar.clone();
        let done = Arc::clone(&status_done);
        thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                let p = counters.games_parsed.load(Ordering::Relaxed);
                let s = counters.games_skipped.load(Ordering::Relaxed);
                let t = counters.tuples_emitted.load(Ordering::Relaxed);
                let a = counters.agg_size.load(Ordering::Relaxed);
                let f = counters.flushes.load(Ordering::Relaxed);
                bar.set_message(format!(
                    "parsed={} skipped={} tuples={} agg={} flushes={}",
                    h_count(p),
                    h_count(s),
                    h_count(t),
                    h_count(a),
                    f,
                ));
                thread::sleep(Duration::from_millis(500));
            }
        })
    };

    let flush_threshold_entries = args.flush_threshold_millions * 1_000_000;
    let writer_segments = Arc::clone(&segments);
    let segments_dir = args.segments_dir.clone();
    let writer_counters = Arc::clone(&counters);
    let writer_result = run_writer(
        batch_rx,
        flush_threshold_entries,
        &segments_dir,
        writer_segments,
        &writer_counters,
    );

    for h in worker_handles {
        h.join().expect("worker panicked");
    }
    let reader_err = reader_handle.join().expect("reader panicked");
    status_done.store(true, Ordering::Relaxed);
    let _ = status_handle.join();

    bar.finish_with_message("parse done");

    if let Err(e) = reader_err {
        return Err(e.context("reader thread"));
    }
    writer_result.context("writer thread")?;

    let segs = segments.lock().unwrap().clone();
    Ok(segs)
}

fn run_worker(
    chunk_rx: Receiver<Vec<u8>>,
    batch_tx: Sender<LocalMap>,
    counters: &Counters,
    stop: &AtomicBool,
    limit: u64,
    min_rating: i32,
    max_plies: u32,
) {
    let mut walker = Walker::new(min_rating, max_plies);
    let mut games_in_chunk: u32 = 0;
    let local_flush_games: u32 = 2_000;
    let mut games_since_local_flush: u32 = 0;

    while let Ok(chunk) = chunk_rx.recv() {
        if stop.load(Ordering::Relaxed) {
            break;
        }

        // Workers do their own line-level boundary detection so this work
        // is parallelized across cores.
        let scan_result = scanner::scan_games(&chunk[..], |bytes| {
            walker.process_game(bytes);
            games_in_chunk += 1;
            let n = counters.games_total.fetch_add(1, Ordering::Relaxed) + 1;
            if limit > 0 && n >= limit {
                stop.store(true, Ordering::Relaxed);
                return Ok(false);
            }
            Ok(true)
        });
        let _ = scan_result;

        // Flush worker-local stat counters in bulk.
        if walker.stats_parsed > 0 || walker.stats_skipped > 0 || walker.tuples_emitted > 0 {
            counters
                .games_parsed
                .fetch_add(walker.stats_parsed, Ordering::Relaxed);
            counters
                .games_skipped
                .fetch_add(walker.stats_skipped, Ordering::Relaxed);
            counters
                .tuples_emitted
                .fetch_add(walker.tuples_emitted, Ordering::Relaxed);
            walker.stats_parsed = 0;
            walker.stats_skipped = 0;
            walker.tuples_emitted = 0;
        }

        games_since_local_flush += games_in_chunk;
        games_in_chunk = 0;
        if games_since_local_flush >= local_flush_games {
            let map = walker.drain_local();
            if !map.is_empty() && batch_tx.send(map).is_err() {
                return;
            }
            games_since_local_flush = 0;
        }
    }

    let map = walker.drain_local();
    if !map.is_empty() {
        let _ = batch_tx.send(map);
    }
}

fn run_writer(
    batch_rx: Receiver<LocalMap>,
    flush_threshold_entries: usize,
    segments_dir: &PathBuf,
    segments: Arc<std::sync::Mutex<Vec<PathBuf>>>,
    counters: &Counters,
) -> Result<()> {
    let mut agg: Aggregator = FxHashMap::default();
    agg.reserve(1 << 22);

    let mut next_segment_idx: usize = 0;

    let mut do_flush = |agg: &mut Aggregator, reason: &str| -> Result<()> {
        if agg.is_empty() {
            return Ok(());
        }
        let t0 = Instant::now();
        let size = agg.len();
        let drained = std::mem::take(agg);

        let path = segments_dir.join(format!("seg_{:05}.bin", next_segment_idx));
        next_segment_idx += 1;

        let n = write_segment(&path, drained)?;

        counters.flushes.fetch_add(1, Ordering::Relaxed);
        counters.rows_written.fetch_add(n as u64, Ordering::Relaxed);
        counters.agg_size.store(0, Ordering::Relaxed);

        eprintln!(
            "\n[flush {}] segment={:?} rows={} duration={:?}",
            reason,
            path.file_name().unwrap_or_default(),
            size,
            t0.elapsed()
        );

        segments.lock().unwrap().push(path);
        agg.reserve(1 << 22);
        Ok(())
    };

    while let Ok(batch) = batch_rx.recv() {
        for (k, v) in batch {
            *agg.entry(k).or_insert(0) += v;
        }
        counters.agg_size.store(agg.len() as u64, Ordering::Relaxed);

        if agg.len() >= flush_threshold_entries {
            do_flush(&mut agg, "ram-threshold")?;
        }
    }

    do_flush(&mut agg, "final")?;
    Ok(())
}

fn write_meta_sidecar(
    args: &Args,
    parse_dur: Duration,
    merge_dur: Duration,
    stats: &store::MergeStats,
) -> Result<()> {
    use std::io::Write;
    let path = args.output.with_extension("meta");
    let mut f = File::create(&path).with_context(|| format!("create {:?}", path))?;
    writeln!(f, "source_dump={}", args.input.display())?;
    writeln!(f, "parsed_at_unix={}", unix_now())?;
    writeln!(f, "min_avg_rating={}", args.min_avg_rating)?;
    writeln!(f, "max_plies={}", args.max_plies)?;
    writeln!(f, "parse_duration_secs={}", parse_dur.as_secs())?;
    writeln!(f, "merge_duration_secs={}", merge_dur.as_secs())?;
    writeln!(f, "input_records={}", stats.input_records)?;
    writeln!(f, "output_records={}", stats.output_records)?;
    Ok(())
}

fn unix_now() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn h_count(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.2}B", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}
