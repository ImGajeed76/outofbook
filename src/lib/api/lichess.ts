import * as cache from "$lib/cache/local";
import { getToken } from "./auth";
import { rateLimitedFetch, type Host } from "./rate-limit";
import type {
  CloudEvalResponse,
  LichessGamesResponse,
  MastersResponse,
  RatingBucket,
  Speed,
} from "./types";

const EXPLORER_BASE = "https://explorer.lichess.ovh";
const LICHESS_BASE = "https://lichess.org";

type Outcome<T> = T | "not-found" | null;

async function fetchJson<T>(host: Host, url: string): Promise<Outcome<T>> {
  // Network failures (offline, DNS, CORS) and malformed JSON throw. Catch
  // here so callers stay in plain conditional flow.
  try {
    const headers: Record<string, string> = {};
    const token = getToken();
    if (token) headers.Authorization = `Bearer ${token}`;
    const res = await rateLimitedFetch(host, () => fetch(url, { headers }));
    if (res.status === 404) return "not-found";
    if (!res.ok) return null;
    return (await res.json()) as T;
  } catch {
    return null;
  }
}

export async function fetchMasters(fen: string): Promise<MastersResponse | null> {
  const cacheKey = `masters:${fen}`;
  const cached = cache.read<MastersResponse>(cacheKey);
  if (cached) return cached;

  const url = new URL(`${EXPLORER_BASE}/masters`);
  url.searchParams.set("fen", fen);
  url.searchParams.set("moves", "12");
  url.searchParams.set("topGames", "0");

  const result = await fetchJson<MastersResponse>("explorer", url.toString());
  if (result === null || result === "not-found") return null;
  cache.write(cacheKey, result);
  return result;
}

export async function fetchLichessGames(
  fen: string,
  options: { speeds: readonly Speed[]; ratings: readonly RatingBucket[] },
): Promise<LichessGamesResponse | null> {
  const filterKey = `${[...options.ratings].join(",")}|${[...options.speeds].join(",")}`;
  const cacheKey = `lichess:${filterKey}:${fen}`;
  const cached = cache.read<LichessGamesResponse>(cacheKey);
  if (cached) return cached;

  const url = new URL(`${EXPLORER_BASE}/lichess`);
  url.searchParams.set("fen", fen);
  url.searchParams.set("moves", "12");
  url.searchParams.set("speeds", options.speeds.join(","));
  url.searchParams.set("ratings", options.ratings.join(","));
  url.searchParams.set("topGames", "0");
  url.searchParams.set("recentGames", "0");

  const result = await fetchJson<LichessGamesResponse>("explorer", url.toString());
  if (result === null || result === "not-found") return null;
  cache.write(cacheKey, result);
  return result;
}

export type CloudEvalOutcome = CloudEvalResponse | "not-found" | null;

export async function fetchCloudEval(fen: string, multiPv = 3): Promise<CloudEvalOutcome> {
  const cacheKey = `cloud:${multiPv}:${fen}`;
  const cached = cache.read<CloudEvalResponse | { notFound: true }>(cacheKey);
  if (cached) {
    if ("notFound" in cached) return "not-found";
    return cached;
  }

  const url = new URL(`${LICHESS_BASE}/api/cloud-eval`);
  url.searchParams.set("fen", fen);
  url.searchParams.set("multiPv", String(multiPv));

  const result = await fetchJson<CloudEvalResponse>("lichess", url.toString());
  if (result === "not-found") {
    cache.write(cacheKey, { notFound: true });
    return "not-found";
  }
  if (result === null) return null;
  cache.write(cacheKey, result);
  return result;
}
