#!/usr/bin/env python3
"""Convert tree_extended.json into a gzipped NDJSON file for browser streaming.

Input  : precompute/data/tree_extended.json   (single big JSON object: FEN -> node)
Output : static/tree.ndjson.gz                (one position per line)

Each line:
{
  "fen": "<FEN>",
  "side": "w" | "b",
  "depth": <int>,
  "engine_cp": <int|null>,
  "engine_mate": <int|null>,
  "engine_moves": [{"uci": "...", "cp"?: <int>, "mate"?: <int>}],
  "popular_moves": [{"uci": "...", "count": <int>}],
  "evaluated": <bool>
}

Run from the repo root:
    python3 precompute/convert_to_ndjson.py
"""
import gzip
import json
import os
import sys
import time

INPUT = "precompute/data/tree_extended.json"
OUTPUT = "static/tree.ndjson.gz"


def main():
    if not os.path.exists(INPUT):
        print(f"missing input: {INPUT}", file=sys.stderr)
        sys.exit(1)
    os.makedirs(os.path.dirname(OUTPUT), exist_ok=True)

    print(f"loading {INPUT} ...", file=sys.stderr)
    t0 = time.time()
    with open(INPUT, "rb") as f:
        tree = json.load(f)
    print(f"  {len(tree):,} nodes in {time.time() - t0:.1f}s", file=sys.stderr)

    print(f"writing {OUTPUT} ...", file=sys.stderr)
    t0 = time.time()
    written = 0
    # gzip level 9: this is a one-time file, the size win is worth it
    with gzip.open(OUTPUT, "wb", compresslevel=9) as out:
        for fen, node in tree.items():
            rec = {"fen": fen, **node}
            line = json.dumps(rec, separators=(",", ":"), ensure_ascii=False)
            out.write(line.encode("utf-8"))
            out.write(b"\n")
            written += 1
            if written % 200_000 == 0:
                print(f"  {written:,} / {len(tree):,}", file=sys.stderr)
    dt = time.time() - t0
    size = os.path.getsize(OUTPUT)
    print(f"  done in {dt:.1f}s, {written:,} lines, {size / 1_048_576:.1f} MiB",
          file=sys.stderr)


if __name__ == "__main__":
    main()
