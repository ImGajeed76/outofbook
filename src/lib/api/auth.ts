// Lichess explorer and cloud-eval require a personal Bearer token now.
// Token is stored only in the browser's localStorage; we never send it
// anywhere except to lichess hosts in the Authorization header.

const KEY = "oob:lichess-token";

function isAvailable(): boolean {
  return typeof localStorage !== "undefined";
}

export function getToken(): string | null {
  if (!isAvailable()) return null;
  const value = localStorage.getItem(KEY);
  return value && value.trim().length > 0 ? value.trim() : null;
}

export function setToken(token: string): void {
  if (!isAvailable()) return;
  const trimmed = token.trim();
  if (!trimmed) return;
  try {
    localStorage.setItem(KEY, trimmed);
  } catch {
    /* quota exceeded or storage disabled */
  }
}

export function clearToken(): void {
  if (!isAvailable()) return;
  localStorage.removeItem(KEY);
}

export function hasToken(): boolean {
  return getToken() !== null;
}
