const MBPS_DIVISOR = 1_000_000;
const GBPS_THRESHOLD_MBPS = 1000;
const MS_PER_MINUTE = 60_000;
const MS_PER_HOUR = 3_600_000;
const MS_PER_DAY = 86_400_000;

/** Formats a decimal throughput in `bps` (`1 Mbps = 1_000_000 bps`). */
export function formatThroughput(bps: number): string {
  if (!Number.isFinite(bps) || bps <= 0) {
    return "0.0 Mbps";
  }
  const mbps = bps / MBPS_DIVISOR;
  if (mbps >= GBPS_THRESHOLD_MBPS) {
    return `${(mbps / 1000).toFixed(1)} Gbps`;
  }
  if (mbps >= 10) {
    return `${Math.round(mbps)} Mbps`;
  }
  return `${mbps.toFixed(1)} Mbps`;
}

/** Formats milliseconds rounded to the nearest whole number. */
export function formatLatencyMs(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) {
    return "0 ms";
  }
  return `${Math.round(ms)} ms`;
}

/** Formats an elapsed age matching Flash core clock age wording. */
export function formatAge(testedAtMs: number, nowMs: number): string {
  const diffMs = Math.max(0, nowMs - testedAtMs);
  if (diffMs < MS_PER_MINUTE) {
    return "Just now";
  }
  if (diffMs < MS_PER_HOUR) {
    const mins = Math.floor(diffMs / MS_PER_MINUTE);
    return `${mins} min ago`;
  }
  if (diffMs < MS_PER_DAY) {
    const hours = Math.floor(diffMs / MS_PER_HOUR);
    return `${hours} h ago`;
  }
  if (diffMs < 2 * MS_PER_DAY) {
    return "Yesterday";
  }
  const days = Math.floor(diffMs / MS_PER_DAY);
  return `${days} days ago`;
}
