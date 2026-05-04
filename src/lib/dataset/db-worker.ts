/// <reference lib="webworker" />
/**
 * Single Web Worker that owns the SQLite database.
 *
 * Responsibilities:
 *   - Initialize sqlite-wasm and install the OPFS SAHPool VFS.
 *   - Check if the dataset has already been imported (DB file exists in pool).
 *   - Import: fetch tree.sqlite.gz, gunzip into memory, hand bytes to SAHPool.
 *   - Query: lookup positions by FEN.
 *
 * The main thread talks via postMessage. Each request has an `id`; the worker
 * replies with the same `id`. Progress events are unsolicited messages with
 * `id === "progress"`.
 */

import sqlite3InitModule from "@sqlite.org/sqlite-wasm";

const DB_PATH = "/tree.sqlite";
const POOL_NAME = "outofbook-pool";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnySqlite3 = any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnyPool = any;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type AnyDb = any;

let sqlite3: AnySqlite3 | null = null;
let pool: AnyPool | null = null;
let db: AnyDb | null = null;
let queryStmt: unknown = null;

async function ensureSqlite(): Promise<void> {
  if (sqlite3) return;
  // The published types claim 0 args, but the runtime accepts a config object.
  sqlite3 = await (sqlite3InitModule as unknown as (opts: unknown) => Promise<AnySqlite3>)({
    print: () => {},
    printErr: console.error,
  });
  pool = await sqlite3.installOpfsSAHPoolVfs({
    name: POOL_NAME,
    initialCapacity: 6,
  });
}

function isPresent(): boolean {
  if (!pool) return false;
  return (pool.getFileNames() as string[]).includes(DB_PATH);
}

function ensureDb(): AnyDb {
  if (db) return db;
  if (!pool) throw new Error("pool not initialized");
  if (!isPresent()) throw new Error("database not imported yet");
  db = new pool.OpfsSAHPoolDb(DB_PATH);
  return db;
}

type ProgressMsg = {
  stage: "downloading" | "mounting";
  bytesDownloaded: number;
  bytesTotal: number;
};

async function importFromUrl(url: string, onProgress: (p: ProgressMsg) => void): Promise<void> {
  await ensureSqlite();
  if (!pool) throw new Error("pool missing");

  // Wipe any existing file first (lets us re-import on a version change).
  if (isPresent()) {
    await pool.wipeFiles();
  }
  if (db) {
    db.close();
    db = null;
  }
  queryStmt = null;

  const response = await fetch(url);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  if (!response.body) throw new Error("response has no body");

  const lenHeader = response.headers.get("content-length");
  const bytesTotal = lenHeader ? Number(lenHeader) : 0;

  let bytesDownloaded = 0;
  const lastReport = { t: 0 };

  const counted = response.body.pipeThrough(
    new TransformStream<Uint8Array, Uint8Array>({
      transform(chunk, ctrl) {
        bytesDownloaded += chunk.byteLength;
        const now = performance.now();
        if (now - lastReport.t > 100) {
          lastReport.t = now;
          onProgress({ stage: "downloading", bytesDownloaded, bytesTotal });
        }
        ctrl.enqueue(chunk);
      },
    }),
  ) as unknown as ReadableStream<Uint8Array>;

  const decompressed = counted.pipeThrough(
    new DecompressionStream("gzip") as unknown as ReadableWritablePair<Uint8Array, Uint8Array>,
  );

  // Collect all decompressed bytes. SQLite needs the whole DB as a buffer to
  // importDb. Peak memory ~600 MB for our dataset; acceptable on desktop.
  const reader = decompressed.getReader();
  const buffers: Uint8Array[] = [];
  let totalBytes = 0;
  try {
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (!value) continue;
      buffers.push(value);
      totalBytes += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }

  // Final progress tick before mounting.
  onProgress({
    stage: "downloading",
    bytesDownloaded: bytesTotal || bytesDownloaded,
    bytesTotal: bytesTotal || bytesDownloaded,
  });

  const merged = new Uint8Array(totalBytes);
  let offset = 0;
  for (const buf of buffers) {
    merged.set(buf, offset);
    offset += buf.byteLength;
  }
  // Free the chunk array; merged holds all the bytes now.
  buffers.length = 0;

  onProgress({
    stage: "mounting",
    bytesDownloaded: bytesTotal || totalBytes,
    bytesTotal: bytesTotal || totalBytes,
  });

  await pool.importDb(DB_PATH, merged);
}

type QueryRow = {
  popular_moves: string;
  engine_moves: string;
};

export type TreeNodeRecord = {
  fen: string;
  popular_moves: { uci: string; count: number }[];
  engine_moves: { uci: string; cp?: number; mate?: number }[];
};

function getNode(fen: string): TreeNodeRecord | null {
  const handle = ensureDb();
  if (!queryStmt) {
    queryStmt = handle.prepare("SELECT popular_moves, engine_moves FROM positions WHERE fen = ?");
  }
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const stmt = queryStmt as any;
  stmt.reset(true);
  stmt.bind([fen]);
  if (!stmt.step()) return null;
  const row = stmt.get({}) as QueryRow;
  stmt.reset(true);
  return {
    fen,
    popular_moves: JSON.parse(row.popular_moves),
    engine_moves: JSON.parse(row.engine_moves),
  };
}

type InMsg =
  | { id: number; type: "isReady" }
  | { id: number; type: "import"; url: string }
  | { id: number; type: "getNode"; fen: string };

self.onmessage = async (e: MessageEvent<InMsg>) => {
  const m = e.data;
  try {
    let result: unknown;
    if (m.type === "isReady") {
      await ensureSqlite();
      result = isPresent();
    } else if (m.type === "import") {
      await importFromUrl(m.url, (p) => {
        (self as unknown as Worker).postMessage({ id: "progress", progress: p });
      });
      result = undefined;
    } else if (m.type === "getNode") {
      result = getNode(m.fen);
    }
    (self as unknown as Worker).postMessage({ id: m.id, ok: true, result });
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    (self as unknown as Worker).postMessage({ id: m.id, ok: false, error: message });
  }
};
