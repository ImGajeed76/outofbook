/**
 * Main-thread client for the dataset worker. Spawns a single Worker on
 * first use and exposes a typed RPC interface (isReady, importDataset,
 * getNode). Progress events are delivered via the importDataset callback.
 */

import DbWorker from "./db-worker?worker";
import type { TreeNodeRecord } from "./db-worker";

export type { TreeNodeRecord };

export type ImportProgress = {
  stage: "downloading" | "mounting";
  bytesDownloaded: number;
  bytesTotal: number;
};

export const DATASET_URL = "https://data.outofbook.app/tree.sqlite.gz";

type Pending = {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
};

let worker: Worker | null = null;
let nextId = 0;
const pending = new Map<number, Pending>();
let progressHandler: ((p: ImportProgress) => void) | null = null;

function getWorker(): Worker {
  if (worker) return worker;
  worker = new DbWorker();
  worker.onmessage = (e: MessageEvent) => {
    const data = e.data as
      | { id: "progress"; progress: ImportProgress }
      | { id: number; ok: true; result: unknown }
      | { id: number; ok: false; error: string };
    if (data.id === "progress") {
      progressHandler?.(data.progress);
      return;
    }
    const p = pending.get(data.id);
    if (!p) return;
    pending.delete(data.id);
    if (data.ok) p.resolve(data.result);
    else p.reject(new Error(data.error));
  };
  worker.onerror = (e) => {
    const err = new Error(e.message || "worker error");
    for (const p of pending.values()) p.reject(err);
    pending.clear();
  };
  return worker;
}

function call<T>(payload: Record<string, unknown>): Promise<T> {
  const w = getWorker();
  const id = ++nextId;
  return new Promise<T>((resolve, reject) => {
    pending.set(id, { resolve: resolve as (v: unknown) => void, reject });
    w.postMessage({ id, ...payload });
  });
}

export function isDatasetReady(): Promise<boolean> {
  return call<boolean>({ type: "isReady" });
}

export async function importDataset(opts: {
  url?: string;
  onProgress?: (p: ImportProgress) => void;
}): Promise<void> {
  progressHandler = opts.onProgress ?? null;
  try {
    await call<void>({ type: "import", url: opts.url ?? DATASET_URL });
  } finally {
    progressHandler = null;
  }
}

export function getNode(fen: string): Promise<TreeNodeRecord | null> {
  return call<TreeNodeRecord | null>({ type: "getNode", fen });
}
