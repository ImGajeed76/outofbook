//! Sorted binary segment writer + k-way merger.
//!
//! Each ETL flush writes a numbered "segment" file containing records sorted
//! ascending by (fen, uci). Segments are sequential I/O, so a flush of 100M
//! records is essentially memory-bandwidth-limited (~2-5 GB/s on NVMe).
//!
//! After all parsing finishes, the merger streams every segment in lockstep
//! through a min-heap, accumulating counts on equal keys, and writes one
//! final sorted output file. The output is the canonical positions database.
//!
//! Record layout (little-endian):
//!     u16 fen_len
//!     fen bytes (UTF-8)
//!     u8  uci_len
//!     uci bytes (ASCII)
//!     u64 count
//!
//! The format is intentionally minimal so a future indexer (sparse FEN
//! offsets) or Phase B reader can mmap and binary-search by FEN.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use rustc_hash::FxHashMap;

pub type Aggregator = FxHashMap<(String, String), u64>;

/// Drains an aggregator into a sorted segment file. Consumes the map.
pub fn write_segment(path: &Path, agg: Aggregator) -> Result<usize> {
    if agg.is_empty() {
        return Ok(0);
    }
    let mut entries: Vec<((String, String), u64)> = agg.into_iter().collect();
    entries.sort_unstable_by(|a, b| match a.0.0.cmp(&b.0.0) {
        Ordering::Equal => a.0.1.cmp(&b.0.1),
        other => other,
    });

    let n = entries.len();
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .with_context(|| format!("create segment {:?}", path))?;
    let mut writer = BufWriter::with_capacity(8 * 1024 * 1024, file);

    for ((fen, uci), count) in entries {
        write_record(&mut writer, fen.as_bytes(), uci.as_bytes(), count)?;
    }
    writer.flush()?;
    Ok(n)
}

fn write_record<W: Write>(w: &mut W, fen: &[u8], uci: &[u8], count: u64) -> Result<()> {
    if fen.len() > u16::MAX as usize {
        bail!("fen too long");
    }
    if uci.len() > u8::MAX as usize {
        bail!("uci too long");
    }
    w.write_u16::<LittleEndian>(fen.len() as u16)?;
    w.write_all(fen)?;
    w.write_u8(uci.len() as u8)?;
    w.write_all(uci)?;
    w.write_u64::<LittleEndian>(count)?;
    Ok(())
}

/// Streaming reader over one segment file.
struct SegmentReader {
    inner: BufReader<File>,
    buf_fen: Vec<u8>,
    buf_uci: Vec<u8>,
}

impl SegmentReader {
    fn open(path: &Path) -> Result<Self> {
        let f = File::open(path).with_context(|| format!("open segment {:?}", path))?;
        Ok(Self {
            inner: BufReader::with_capacity(8 * 1024 * 1024, f),
            buf_fen: Vec::with_capacity(96),
            buf_uci: Vec::with_capacity(8),
        })
    }

    /// Reads the next record. Returns Ok(None) at clean EOF.
    fn next_record(&mut self) -> Result<Option<Record>> {
        let fen_len = match self.inner.read_u16::<LittleEndian>() {
            Ok(v) => v as usize,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        self.buf_fen.resize(fen_len, 0);
        self.inner.read_exact(&mut self.buf_fen)?;

        let uci_len = self.inner.read_u8()? as usize;
        self.buf_uci.resize(uci_len, 0);
        self.inner.read_exact(&mut self.buf_uci)?;

        let count = self.inner.read_u64::<LittleEndian>()?;
        Ok(Some(Record {
            fen: self.buf_fen.clone(),
            uci: self.buf_uci.clone(),
            count,
        }))
    }
}

#[derive(Eq, PartialEq)]
struct Record {
    fen: Vec<u8>,
    uci: Vec<u8>,
    count: u64,
}

/// Heap entry. We invert the ordering so BinaryHeap (max-heap) behaves as a
/// min-heap on (fen, uci, source).
struct HeapEntry {
    record: Record,
    source: usize,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.record == other.record && self.source == other.source
    }
}
impl Eq for HeapEntry {}
impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse: smallest (fen, uci, source) at top.
        match other.record.fen.cmp(&self.record.fen) {
            Ordering::Equal => match other.record.uci.cmp(&self.record.uci) {
                Ordering::Equal => other.source.cmp(&self.source),
                ord => ord,
            },
            ord => ord,
        }
    }
}

/// Result of a merge run.
pub struct MergeStats {
    pub input_records: u64,
    pub output_records: u64,
}

/// Streams all `segment_paths` in lockstep via a min-heap, accumulating
/// counts on equal (fen, uci) keys, and writes one sorted output file.
pub fn merge_segments(segment_paths: &[PathBuf], output_path: &Path) -> Result<MergeStats> {
    let mut readers: Vec<SegmentReader> = segment_paths
        .iter()
        .map(|p| SegmentReader::open(p))
        .collect::<Result<_>>()?;

    let mut heap: BinaryHeap<HeapEntry> = BinaryHeap::with_capacity(readers.len());
    for (i, r) in readers.iter_mut().enumerate() {
        if let Some(rec) = r.next_record()? {
            heap.push(HeapEntry { record: rec, source: i });
        }
    }

    let out_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(output_path)
        .with_context(|| format!("create output {:?}", output_path))?;
    let mut out = BufWriter::with_capacity(16 * 1024 * 1024, out_file);

    let mut input_records: u64 = 0;
    let mut output_records: u64 = 0;

    while let Some(top) = heap.pop() {
        input_records += 1;
        let HeapEntry {
            record: mut current,
            source: cur_source,
        } = top;

        // Pull next record from this source into the heap.
        if let Some(rec) = readers[cur_source].next_record()? {
            heap.push(HeapEntry {
                record: rec,
                source: cur_source,
            });
        }

        // Drain any heap entries with the same (fen, uci), summing counts.
        while let Some(peek) = heap.peek() {
            if peek.record.fen == current.fen && peek.record.uci == current.uci {
                let next = heap.pop().unwrap();
                input_records += 1;
                current.count = current.count.saturating_add(next.record.count);
                if let Some(rec) = readers[next.source].next_record()? {
                    heap.push(HeapEntry {
                        record: rec,
                        source: next.source,
                    });
                }
            } else {
                break;
            }
        }

        write_record(&mut out, &current.fen, &current.uci, current.count)?;
        output_records += 1;
    }

    out.flush()?;
    Ok(MergeStats {
        input_records,
        output_records,
    })
}

/// Removes all files at the given paths, ignoring errors.
pub fn cleanup_segments(paths: &[PathBuf]) {
    for p in paths {
        let _ = std::fs::remove_file(p);
    }
}
