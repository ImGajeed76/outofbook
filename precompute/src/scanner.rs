//! Streaming PGN game-boundary scanner.
//!
//! Reads bytes from any `Read` source and invokes a callback once per
//! detected game with the game's raw bytes (as a borrowed slice). A game
//! ends when a tag line appears after move text has been seen, or at EOF.
//!
//! When invoked on a mid-stream chunk (where the first lines may belong to
//! the tail of a previous chunk's game), the scanner skips bytes until the
//! first tag line is seen. The partial game at the head of the chunk is
//! lost; the partial game at the tail is emitted with whatever moves we
//! captured. In our pipeline that's <0.1% of games and the cost is bounded.

use anyhow::Result;
use std::io::{BufRead, BufReader, Read};

/// Reads `reader` and invokes `on_game` once per detected game with a
/// borrowed slice of the game's bytes. Returning `Ok(false)` stops scanning.
pub fn scan_games<R, F>(reader: R, mut on_game: F) -> Result<()>
where
    R: Read,
    F: FnMut(&[u8]) -> Result<bool>,
{
    let mut buf = BufReader::with_capacity(4 * 1024 * 1024, reader);
    let mut current: Vec<u8> = Vec::with_capacity(4096);
    let mut line: Vec<u8> = Vec::with_capacity(256);
    let mut have_moves = false;
    let mut started = false;

    loop {
        line.clear();
        let n = buf.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }

        let is_tag = line.first() == Some(&b'[');

        if is_tag {
            if started && have_moves {
                if !on_game(&current)? {
                    return Ok(());
                }
                current.clear();
                have_moves = false;
            }
            started = true;
            current.extend_from_slice(&line);
        } else if started {
            current.extend_from_slice(&line);
            if line.iter().any(|b| !b.is_ascii_whitespace()) {
                have_moves = true;
            }
        }
        // Pre-started: silently drop bytes (mid-game tail at chunk start).
    }

    if started && !current.is_empty() && have_moves {
        on_game(&current)?;
    }
    Ok(())
}
