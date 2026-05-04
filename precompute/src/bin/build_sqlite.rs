//! Convert tree_extended.json into a SQLite database for browser sqlite-wasm.
//!
//! Schema:
//!   positions(fen TEXT PRIMARY KEY, popular_moves TEXT, engine_moves TEXT)
//!
//! `popular_moves` and `engine_moves` are stored as JSON-text. The browser
//! does `SELECT popular_moves, engine_moves FROM positions WHERE fen = ?`
//! and `JSON.parse`s the two strings on demand. This minimizes both file
//! size and import work — there are no per-record IDB writes; the .sqlite
//! file is downloaded as one blob and mounted via OPFS.
//!
//! Build:
//!   cargo build --release --bin build_sqlite
//! Run:
//!   ./target/release/build_sqlite \
//!     --input  precompute/data/tree_extended.json \
//!     --output precompute/data/tree.sqlite

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use rusqlite::{params, Connection};
use serde::Deserialize;

#[derive(Parser, Debug)]
struct Args {
    #[arg(long, default_value = "precompute/data/tree_extended.json")]
    input: PathBuf,
    #[arg(long, default_value = "precompute/data/tree.sqlite")]
    output: PathBuf,
}

#[derive(Deserialize)]
struct TreeNode {
    #[serde(default)]
    popular_moves: serde_json::Value,
    #[serde(default)]
    engine_moves: serde_json::Value,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let start = Instant::now();

    if args.output.exists() {
        std::fs::remove_file(&args.output)
            .with_context(|| format!("delete existing {:?}", args.output))?;
    }

    eprintln!("opening {:?}", args.input);
    let f = File::open(&args.input).with_context(|| format!("open {:?}", args.input))?;
    let reader = BufReader::with_capacity(1 << 20, f);
    eprintln!("loading json into memory...");
    let tree: std::collections::HashMap<String, TreeNode> =
        serde_json::from_reader(reader).context("parse tree json")?;
    eprintln!(
        "  {} nodes, parsed in {:.1}s",
        tree.len(),
        start.elapsed().as_secs_f64()
    );

    eprintln!("creating sqlite db at {:?}", args.output);
    let mut conn = Connection::open(&args.output)?;

    // Speed pragmas. The output is read-only at runtime so durability doesn't matter.
    conn.execute_batch(
        "PRAGMA journal_mode = OFF;
         PRAGMA synchronous = OFF;
         PRAGMA temp_store = MEMORY;
         PRAGMA page_size = 4096;
         PRAGMA cache_size = -200000;",
    )?;

    conn.execute(
        "CREATE TABLE positions (
            fen           TEXT PRIMARY KEY,
            popular_moves TEXT NOT NULL,
            engine_moves  TEXT NOT NULL
         ) WITHOUT ROWID",
        [],
    )?;

    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO positions (fen, popular_moves, engine_moves) VALUES (?, ?, ?)",
        )?;
        let mut written = 0usize;
        let total = tree.len();
        let insert_start = Instant::now();
        for (fen, node) in &tree {
            let pop = serde_json::to_string(&node.popular_moves)?;
            let eng = serde_json::to_string(&node.engine_moves)?;
            stmt.execute(params![fen, pop, eng])?;
            written += 1;
            if written % 250_000 == 0 {
                eprintln!("  inserted {} / {}", written, total);
            }
        }
        eprintln!(
            "  inserted all {} rows in {:.1}s",
            written,
            insert_start.elapsed().as_secs_f64()
        );
    }
    tx.commit()?;

    eprintln!("vacuuming...");
    conn.execute_batch("VACUUM;")?;

    let size = std::fs::metadata(&args.output)?.len();
    eprintln!(
        "done in {:.1}s, {} bytes ({:.1} MiB)",
        start.elapsed().as_secs_f64(),
        size,
        size as f64 / 1_048_576.0
    );

    Ok(())
}
