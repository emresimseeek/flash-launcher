import type { TransferInit, TransferResult } from "#flash";

export const CLOUDFLARE_HOST = "speed.cloudflare.com";
export const DOWNLOAD_BASE_URL = "https://speed.cloudflare.com/__down";
export const UPLOAD_URL = "https://speed.cloudflare.com/__up";

const MIN_CF_REQ_DUR_MS = 0.01;
const MIN_DURATION_MS = 0.001;

export type TransferFn = (url: string, init: TransferInit) => Promise<TransferResult>;

export interface ProbeOutcome {
  readonly ok: boolean;
  readonly timedOut: boolean;
  readonly refused: boolean;
  readonly stoppedAtMaxMs: boolean;
  readonly status: number;
  readonly bytes: number;
  readonly pingMs: number;
  readonly durationMs: number;
  readonly bps: number;
}

/** Builds the Cloudflare speed test download URL for `bytes`. */
export function downloadUrl(bytes: number): string {
  const safeBytes = Math.max(0, Math.trunc(bytes));
  return `${DOWNLOAD_BASE_URL}?bytes=${safeBytes}`;
}

/**
 * Extracts Cloudflare edge processing time (ms) from a raw `Server-Timing` header value.
 * Prefers `cfReq`/`cfRequest`/`cfRequestDuration`/`cfReqDur` (`dur > 0.01`), otherwise sums
 * positive `cfSpeed*` durations, ignoring unrelated metrics such as `cfL4`.
 */
export function parseServerTiming(header: string | undefined): number | undefined {
  if (!header) {
    return undefined;
  }
  let cfSpeedSum = 0;
  let hasCfSpeed = false;

  for (const entry of splitHeaderEntries(header)) {
    const parts = entry.split(";");
    const metric = parts[0]?.trim().toLowerCase() ?? "";
    if (!metric) {
      continue;
    }
    const dur = extractDurParam(parts.slice(1));
    if (dur === undefined) {
      continue;
    }
    if (
      metric === "cfreq" ||
      metric === "cfrequest" ||
      metric === "cfrequestduration" ||
      metric === "cfreqdur"
    ) {
      if (dur > MIN_CF_REQ_DUR_MS) {
        return dur;
      }
      continue;
    }
    if (metric.startsWith("cfspeed") && dur > 0) {
      cfSpeedSum += dur;
      hasCfSpeed = true;
    }
  }

  return hasCfSpeed ? cfSpeedSum : undefined;
}

function splitHeaderEntries(raw: string): string[] {
  const entries: string[] = [];
  let start = 0;
  let inQuotes = false;
  let escaped = false;
  for (let i = 0; i < raw.length; i++) {
    const ch = raw[i];
    if (escaped) {
      escaped = false;
      continue;
    }
    if (ch === "\\" && inQuotes) {
      escaped = true;
      continue;
    }
    if (ch === '"') {
      inQuotes = !inQuotes;
      continue;
    }
    if (ch === "," && !inQuotes) {
      entries.push(raw.slice(start, i));
      start = i + 1;
    }
  }
  entries.push(raw.slice(start));
  return entries;
}

function extractDurParam(params: readonly string[]): number | undefined {
  for (const param of params) {
    const eq = param.indexOf("=");
    if (eq < 0) {
      continue;
    }
    const key = param.slice(0, eq).trim().toLowerCase();
    if (key !== "dur") {
      continue;
    }
    const rawVal = param.slice(eq + 1).trim().replace(/^"(.*)"$/, "$1");
    if (!rawVal) {
      continue;
    }
    const num = Number(rawVal);
    if (Number.isFinite(num)) {
      return num;
    }
  }
  return undefined;
}

function hasFiniteTimings(res: TransferResult): boolean {
  return (
    Number.isFinite(res.firstByteMs) &&
    Number.isFinite(res.totalMs) &&
    res.firstByteMs >= 0 &&
    res.totalMs >= 0
  );
}

/** Runs one 0-byte download probe to measure idle latency minus edge processing time. */
export async function probeLatency(transfer: TransferFn, maxMs: number): Promise<ProbeOutcome> {
  const res = await transfer(downloadUrl(0), { direction: "download", bytes: 0, maxMs });
  if (res.stoppedAtMaxMs || res.status < 200 || res.status >= 300 || !hasFiniteTimings(res)) {
    return {
      ok: false,
      timedOut: res.stoppedAtMaxMs,
      refused: res.status === 403 || res.status === 429,
      stoppedAtMaxMs: res.stoppedAtMaxMs,
      status: res.status,
      bytes: Number.isFinite(res.bytes) ? res.bytes : 0,
      pingMs: 0,
      durationMs: Number.isFinite(res.totalMs) ? res.totalMs : 0,
      bps: 0,
    };
  }
  const serverMs = parseServerTiming(res.serverTiming) ?? 0;
  const rawPing = res.firstByteMs - serverMs;
  const pingMs = rawPing > 0 ? rawPing : Math.max(0, res.firstByteMs);
  return {
    ok: true,
    timedOut: false,
    refused: false,
    stoppedAtMaxMs: false,
    status: res.status,
    bytes: res.bytes,
    pingMs,
    durationMs: res.totalMs,
    bps: 0,
  };
}

/** Runs one streaming download step, counting partial bytes when `maxMs` is reached. */
export async function probeDownload(
  transfer: TransferFn,
  bytes: number,
  maxMs: number,
): Promise<ProbeOutcome> {
  const res = await transfer(downloadUrl(bytes), { direction: "download", bytes, maxMs });
  if (
    res.status < 200 ||
    res.status >= 300 ||
    !Number.isFinite(res.bytes) ||
    res.bytes <= 0 ||
    !hasFiniteTimings(res)
  ) {
    return {
      ok: false,
      timedOut: res.stoppedAtMaxMs,
      refused: res.status === 403 || res.status === 429,
      stoppedAtMaxMs: res.stoppedAtMaxMs,
      status: res.status,
      bytes: Number.isFinite(res.bytes) ? res.bytes : 0,
      pingMs: 0,
      durationMs: Number.isFinite(res.totalMs) ? res.totalMs : 0,
      bps: 0,
    };
  }
  const payloadMs = res.totalMs - res.firstByteMs;
  const serverMs = parseServerTiming(res.serverTiming) ?? 0;
  const effectiveMs = payloadMs >= 1 ? payloadMs : Math.max(1, res.totalMs - serverMs);
  const bps = (res.bytes * 8 * 1000) / Math.max(effectiveMs, 1);
  return {
    ok: true,
    timedOut: false,
    refused: false,
    stoppedAtMaxMs: res.stoppedAtMaxMs,
    status: res.status,
    bytes: res.bytes,
    pingMs: 0,
    durationMs: effectiveMs,
    bps,
  };
}

/** Runs one streaming upload step; partial cutoffs before completion are discarded. */
export async function probeUpload(
  transfer: TransferFn,
  bytes: number,
  maxMs: number,
): Promise<ProbeOutcome> {
  const res = await transfer(UPLOAD_URL, { direction: "upload", bytes, maxMs });
  if (
    res.stoppedAtMaxMs ||
    res.status < 200 ||
    res.status >= 300 ||
    !Number.isFinite(res.bytes) ||
    res.bytes <= 0 ||
    !hasFiniteTimings(res)
  ) {
    return {
      ok: false,
      timedOut: res.stoppedAtMaxMs,
      refused: res.status === 403 || res.status === 429,
      stoppedAtMaxMs: res.stoppedAtMaxMs,
      status: res.status,
      bytes: Number.isFinite(res.bytes) ? res.bytes : 0,
      pingMs: 0,
      durationMs: Number.isFinite(res.totalMs) ? res.totalMs : 0,
      bps: 0,
    };
  }
  const serverMs = parseServerTiming(res.serverTiming);
  const wireMs =
    serverMs !== undefined && res.firstByteMs > serverMs
      ? res.firstByteMs - serverMs
      : res.firstByteMs;
  const effectiveMs = Math.max(wireMs, MIN_DURATION_MS);
  const bps = (res.bytes * 8 * 1000) / effectiveMs;
  return {
    ok: true,
    timedOut: false,
    refused: false,
    stoppedAtMaxMs: false,
    status: res.status,
    bytes: res.bytes,
    pingMs: 0,
    durationMs: effectiveMs,
    bps,
  };
}
