// Thin localStorage wrapper. All keys live under a single prefix so we can
// inspect / clear our entries without touching anything else the page may use.

const PREFIX = "oob:cache:";

type Entry<T> = { data: T; cachedAt: number };

function isAvailable(): boolean {
  return typeof localStorage !== "undefined";
}

export function read<T>(key: string): T | null {
  if (!isAvailable()) return null;
  const raw = localStorage.getItem(PREFIX + key);
  if (!raw) return null;
  // localStorage values can be hand-edited or written by older versions of the
  // app. Treat any parse failure as a cache miss rather than blowing up.
  try {
    const entry = JSON.parse(raw) as Entry<T>;
    return entry.data;
  } catch {
    return null;
  }
}

export function write<T>(key: string, data: T): void {
  if (!isAvailable()) return;
  const entry: Entry<T> = { data, cachedAt: Date.now() };
  // setItem can throw on quota exceeded or when storage is disabled (private
  // browsing on some browsers). Treat as cache-miss-going-forward.
  try {
    localStorage.setItem(PREFIX + key, JSON.stringify(entry));
  } catch {
    /* ignore */
  }
}

export function clear(): void {
  if (!isAvailable()) return;
  const toRemove: string[] = [];
  for (let i = 0; i < localStorage.length; i++) {
    const key = localStorage.key(i);
    if (key?.startsWith(PREFIX)) toRemove.push(key);
  }
  for (const key of toRemove) localStorage.removeItem(key);
}
