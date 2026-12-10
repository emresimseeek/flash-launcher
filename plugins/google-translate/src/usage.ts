// Monthly character usage tracking for the Google Cloud Translation free tier.

import type { Storage } from "#flash";

/** Google Cloud Translation grants the first 500,000 characters per calendar month free. */
export const FREE_CHARS_MONTH = 500_000;
/** Warn at 90% (450,000 characters) of the monthly free allotment. */
export const FREE_CHARS_WARN = 450_000;

const KEY_PREFIX = "keyChars:";

/** Returns the UTC calendar month storage key `keyChars:YYYY-MM`. */
export function monthStorageKey(nowMs: number): string {
  const ym = new Date(nowMs).toISOString().slice(0, 7);
  return `${KEY_PREFIX}${ym}`;
}

/** Formats non-negative integers with ASCII space thousand separators (e.g. `452 000`). */
export function formatCount(value: number): string {
  const whole = Math.max(0, Math.trunc(value)).toString();
  return whole.replace(/\B(?=(\d{3})+(?!\d))/g, " ");
}

/** Reads the current UTC month's recorded character count (defaults to 0). */
export async function readMonthlyUsage(
  storage: Pick<Storage, "get">,
  nowMs: number,
): Promise<number> {
  const raw = await storage.get(monthStorageKey(nowMs));
  if (raw === undefined) {
    return 0;
  }
  const parsed = Number(raw);
  return Number.isFinite(parsed) && parsed >= 0 ? Math.trunc(parsed) : 0;
}

/**
 * Adds `addChars` to the current month's character counter and drops any prior month's key.
 * Returns the updated total.
 */
export async function recordMonthlyUsage(
  storage: Pick<Storage, "get" | "set" | "delete" | "keys">,
  nowMs: number,
  addChars: number,
): Promise<number> {
  const currentKey = monthStorageKey(nowMs);
  const existing = await readMonthlyUsage(storage, nowMs);
  const next = existing + Math.max(0, Math.trunc(addChars));
  await storage.set(currentKey, String(next));

  const keys = await storage.keys();
  for (const key of keys) {
    if (key.startsWith(KEY_PREFIX) && key !== currentKey) {
      await storage.delete(key);
    }
  }
  return next;
}
