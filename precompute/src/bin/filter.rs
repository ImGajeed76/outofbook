//! Filters a sorted positions binary by per-FEN popularity.
//!
//! Memory-maps the input and walks records in place: zero per-record
//! allocations, slice-only comparisons. The filter threshold for a position
//! is `max(--min-count, --min-pct * total_at_position)`. Surviving records
//! are written byte-for-byte to the output.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use memmap2::Mmap;

#[derive(Parser, Debug)]
#[command(name = "filter", version, about = "Filter positions.bin by popularity")]
struct Args {
    #[arg(long)]
    input: PathBuf,
    #[arg(long)]
    output: PathBuf,
    /// Absolute floor: every kept row must have at least this many games.
    #[arg(long, default_value_t = 50)]
    min_count: u64,
    /// Relative floor: every kept row must have at least this fraction of
    /// the total games seen at its FEN. 0.005 = 0.5%.
    #[arg(long, default_value_t = 0.005)]
    min_pct: f64,
}

fn main() -> Result<()> {
    let args = Args::parse();

    let in_file = File::open(&args.input).with_context(|| format!("open {:?}", args.input))?;
    let mmap = unsafe { Mmap::map(&in_file).context("mmap input")? };
    // Hint the kernel that we'll read the whole thing sequentially.
    #[cfg(unix)]
    {
        let _ = mmap.advise(memmap2::Advice::Sequential);
    }
    let bytes: &[u8] = &mmap;
    let total_bytes = bytes.len();

    let bar = ProgressBar::new(total_bytes as u64);
    bar.set_style(
        ProgressStyle::with_template(
            "{msg}\n  [{bar:40.cyan/blue}] {bytes}/{total_bytes}  {bytes_per_sec}  ETA {eta}",
        )?
        .progress_chars("=>-"),
    );

    if let Some(parent) = args.output.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let out_file = File::create(&args.output).with_context(|| format!("create {:?}", args.output))?;
    let mut writer = BufWriter::with_capacity(64 * 1024 * 1024, out_file);

    let mut offset: usize = 0;
    let mut group_start: usize = 0;
    let mut current_fen_off: usize = 0;
    let mut current_fen_len: usize = 0;
    let mut group_total: u64 = 0;

    let mut total_in: u64 = 0;
    let mut total_out: u64 = 0;
    let mut groups_seen: u64 = 0;
    let mut groups_kept: u64 = 0;

    let mut last_bar_pos: usize = 0;
    let started = Instant::now();
    let mut first = true;

    while offset < total_bytes {
        let record_start = offset;

        // fen_len: u16 LE
        if offset + 2 > total_bytes {
            bail!("truncated record at {}", offset);
        }
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2;
        let fen_off = offset;
        offset += fen_len;

        // uci_len: u8
        let uci_len = bytes[offset] as usize;
        offset += 1 + uci_len;

        // count: u64 LE
        let count =
            u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        offset += 8;

        total_in += 1;

        let new_fen = &bytes[fen_off..fen_off + fen_len];
        let cur_fen = &bytes[current_fen_off..current_fen_off + current_fen_len];

        if first || new_fen != cur_fen {
            if !first {
                let written = emit_group(
                    &mut writer,
                    bytes,
                    group_start,
                    record_start,
                    group_total,
                    args.min_count,
                    args.min_pct,
                )?;
                groups_seen += 1;
                if written > 0 {
                    groups_kept += 1;
                }
                total_out += written;
            }
            current_fen_off = fen_off;
            current_fen_len = fen_len;
            group_start = record_start;
            group_total = 0;
            first = false;
        }
        group_total += count;

        // Update progress bar in coarse increments to avoid contention.
        if record_start - last_bar_pos >= 256 * 1024 * 1024 {
            bar.set_position(record_start as u64);
            bar.set_message(format!(
                "in={:.1}M out={:.1}M groups={:.1}M kept={:.1}M",
                total_in as f64 / 1e6,
                total_out as f64 / 1e6,
                groups_seen as f64 / 1e6,
                groups_kept as f64 / 1e6,
            ));
            last_bar_pos = record_start;
        }
    }

    // Final group.
    if !first {
        let written = emit_group(
            &mut writer,
            bytes,
            group_start,
            total_bytes,
            group_total,
            args.min_count,
            args.min_pct,
        )?;
        groups_seen += 1;
        if written > 0 {
            groups_kept += 1;
        }
        total_out += written;
    }

    writer.flush()?;
    bar.finish_with_message("done");

    let elapsed = started.elapsed();
    let dropped = total_in - total_out;
    let pct = if total_in > 0 {
        100.0 * dropped as f64 / total_in as f64
    } else {
        0.0
    };
    eprintln!("\nFiltered in {:?}", elapsed);
    eprintln!("  input_records   = {}", total_in);
    eprintln!("  output_records  = {}", total_out);
    eprintln!("  dropped_records = {} ({:.1}%)", dropped, pct);
    eprintln!("  groups_seen     = {}", groups_seen);
    eprintln!(
        "  groups_kept     = {} ({} dropped)",
        groups_kept,
        groups_seen - groups_kept
    );
    let out_size = std::fs::metadata(&args.output)?.len();
    eprintln!(
        "  input_size      = {:.2} GiB",
        total_bytes as f64 / (1u64 << 30) as f64
    );
    eprintln!(
        "  output_size     = {:.2} GiB",
        out_size as f64 / (1u64 << 30) as f64
    );

    Ok(())
}

fn emit_group<W: Write>(
    writer: &mut W,
    bytes: &[u8],
    start: usize,
    end: usize,
    group_total: u64,
    min_count: u64,
    min_pct: f64,
) -> Result<u64> {
    let pct_threshold = (group_total as f64 * min_pct).floor() as u64;
    let threshold = min_count.max(pct_threshold);

    let mut offset = start;
    let mut written = 0u64;
    while offset < end {
        let record_start = offset;
        let fen_len = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize;
        offset += 2 + fen_len;
        let uci_len = bytes[offset] as usize;
        offset += 1 + uci_len;
        let count = u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        offset += 8;

        if count >= threshold {
            // Write the record's exact bytes; one buffered I/O per record.
            writer.write_all(&bytes[record_start..offset])?;
            written += 1;
        }
    }
    Ok(written)
}
