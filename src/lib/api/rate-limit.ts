// Per-host rate-limited fetch.
//
// Lichess asks clients to make only one request at a time per service and to
// pause for at least 60 seconds after a 429 response. We enforce both with a
// promise chain per host plus a shared backoff timestamp.

export type Host = "explorer" | "lichess";

const BACKOFF_MS = 60_000;

const lastChain: Record<Host, Promise<unknown>> = {
  explorer: Promise.resolve(),
  lichess: Promise.resolve(),
};

const backoffUntil: Record<Host, number> = {
  explorer: 0,
  lichess: 0,
};

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function rateLimitedFetch(
  host: Host,
  fetchFn: () => Promise<Response>,
): Promise<Response> {
  const next = lastChain[host].then(async () => {
    const wait = backoffUntil[host] - Date.now();
    if (wait > 0) await sleep(wait);
    const res = await fetchFn();
    if (res.status === 429) {
      backoffUntil[host] = Date.now() + BACKOFF_MS;
    }
    return res;
  });

  // Swallow rejection on the chain so a single failed request doesn't poison
  // the queue for everyone else.
  lastChain[host] = next.catch(() => undefined);

  return next;
}
