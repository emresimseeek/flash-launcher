import {
  probeDownload,
  probeLatency,
  probeUpload,
  type ProbeOutcome,
  type TransferFn,
} from "./cloudflare.ts";

export const TOTAL_BUDGET_MS = 8500;
export const LATENCY_SAMPLES = 8;
export const LATENCY_BUDGET_MS = 1200;
export const DIRECTION_BUDGET_MS = 3000;
export const STOP_REQUEST_MS = 1000;
export const MAX_PROGRESS_UPDATES = 20;
export const LATENCY_UPDATE_BUDGET = 2;
export const DOWNLOAD_UPDATE_BUDGET = 8;
export const UPLOAD_UPDATE_BUDGET = 8;
export const FINAL_UPDATE_BUDGET = 2;

const LATENCY_CALL_MAX_MS = 500;
const TARGET_STEP_MS = 1200;
const MAX_STEP_PREDICT_MS = 1500;
const MIN_DIRECTION_TIME_MS = 120;
const MAX_STEPS_PER_DIRECTION = 6;

export const DOWNLOAD_RUNGS: readonly number[] = [
  100_000,
  250_000,
  1_000_000,
  2_500_000,
  10_000_000,
  25_000_000,
  50_000_000,
  100_000_000,
];

export const UPLOAD_RUNGS: readonly number[] = [
  100_000,
  250_000,
  1_000_000,
  2_500_000,
  10_000_000,
  25_000_000,
  50_000_000,
];

export type SpeedTestPhase = "latency" | "download" | "upload";

export interface ProgressSnapshot {
  readonly phase: SpeedTestPhase;
  readonly latencyMs?: number;
  readonly jitterMs?: number;
  readonly downloadBps?: number;
  readonly uploadBps?: number;
  readonly downloadSeries?: readonly number[];
  readonly uploadSeries?: readonly number[];
  readonly latencySeries?: readonly number[];
}

export interface SpeedTestMeasurement {
  readonly downloadBps?: number;
  readonly uploadBps?: number;
  readonly latencyMs?: number;
  readonly jitterMs?: number;
  readonly downloadSeries?: readonly number[];
  readonly uploadSeries?: readonly number[];
  readonly latencySeries?: readonly number[];
  readonly testedAtMs: number;
}

export class SpeedTestFailureError extends Error {
  readonly reason: "timeout" | "refused" | "failed";

  constructor(reason: "timeout" | "refused" | "failed", message: string) {
    super(message);
    this.name = "SpeedTestFailureError";
    this.reason = reason;
  }
}

export interface RunProcedureOptions {
  readonly transfer: TransferFn;
  readonly now?: () => number;
  readonly signal?: AbortSignal;
  readonly onProgress?: (snapshot: ProgressSnapshot) => void;
}

/** Computes median of `values`; returns `0` when empty. */
export function computeMedian(values: readonly number[]): number {
  const finite = values.filter(Number.isFinite);
  if (finite.length === 0) {
    return 0;
  }
  const sorted = finite.sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  if (sorted.length % 2 === 1) {
    return sorted[mid]!;
  }
  return (sorted[mid - 1]! + sorted[mid]!) / 2;
}

/** Computes mean absolute consecutive delta (`getJitter` definition); `0` when fewer than 2 points. */
export function computeJitter(samplesInOrder: readonly number[]): number {
  const finite = samplesInOrder.filter(Number.isFinite);
  if (finite.length < 2) {
    return 0;
  }
  let deltaSum = 0;
  for (let i = 1; i < finite.length; i++) {
    deltaSum += Math.abs(finite[i]! - finite[i - 1]!);
  }
  return deltaSum / (finite.length - 1);
}

/** Computes nearest-rank p90 of `values`; returns `0` when empty. */
export function computeP90(values: readonly number[]): number {
  const finite = values.filter(Number.isFinite);
  if (finite.length === 0) {
    return 0;
  }
  const sorted = finite.sort((a, b) => a - b);
  const rank = Math.min(sorted.length - 1, Math.max(0, Math.ceil(0.9 * sorted.length) - 1));
  return sorted[rank]!;
}

/** Chooses the next ladder size from measured `bps` without exceeding remaining direction budget. */
export function pickNextRung(
  rungs: readonly number[],
  bps: number,
  remainingMs: number,
): number {
  const first = rungs[0]!;
  if (!Number.isFinite(bps) || bps <= 0) {
    return first;
  }
  const budgetCapMs = Math.min(MAX_STEP_PREDICT_MS, remainingMs * 0.8);
  let chosen = first;
  for (const rung of rungs) {
    const predictedMs = (rung * 8 * 1000) / bps;
    if (predictedMs <= budgetCapMs || rung === first) {
      chosen = rung;
      if (predictedMs >= TARGET_STEP_MS) {
        break;
      }
    } else {
      break;
    }
  }
  return chosen;
}

/** Returns true for host `AbortError` and Box `-32800` capability cancellation errors. */
export function isAbortLike(err: unknown): boolean {
  if (!err || typeof err !== "object") {
    return false;
  }
  const e = err as { name?: unknown; numericCode?: unknown; code?: unknown };
  return e.name === "AbortError" || e.numericCode === -32800 || e.code === -32800;
}

function isTimeoutLike(err: unknown): boolean {
  if (!err || typeof err !== "object") {
    return false;
  }
  const e = err as { name?: unknown; code?: unknown; message?: unknown };
  if (e.name === "TimeoutError" || e.code === "TIMEOUT") {
    return true;
  }
  return typeof e.message === "string" && e.message.toLowerCase().includes("timeout");
}

function checkAborted(signal: AbortSignal | undefined): void {
  if (signal?.aborted) {
    const err = new Error("Aborted");
    err.name = "AbortError";
    throw err;
  }
}

/** Runs the full latency -> download -> upload Cloudflare speed test within 8.5 s total budget. */
export async function runSpeedTestProcedure(
  options: RunProcedureOptions,
): Promise<SpeedTestMeasurement> {
  const now = options.now ?? (() => Date.now());
  const startedMs = now();
  const totalDeadlineMs = startedMs + TOTAL_BUDGET_MS;
  let updatesSent = 0;
  const phaseCounts: Record<SpeedTestPhase, number> = {
    latency: 0,
    download: 0,
    upload: 0,
  };
  const phaseLimit = (phase: SpeedTestPhase): number => {
    switch (phase) {
      case "latency":
        return LATENCY_UPDATE_BUDGET;
      case "download":
        return DOWNLOAD_UPDATE_BUDGET;
      case "upload":
        return UPLOAD_UPDATE_BUDGET;
    }
  };

  const emit = (snap: ProgressSnapshot): void => {
    if (
      !options.onProgress ||
      updatesSent >= MAX_PROGRESS_UPDATES ||
      phaseCounts[snap.phase] >= phaseLimit(snap.phase)
    ) {
      return;
    }
    phaseCounts[snap.phase] += 1;
    updatesSent += 1;
    options.onProgress(snap);
  };

  const remainingTotal = (): number => Math.max(0, totalDeadlineMs - now());

  emit({ phase: "latency" });

  // Phase 1: 8 latency probes
  const latencyDeadline = Math.min(totalDeadlineMs, startedMs + LATENCY_BUDGET_MS);
  const pings: number[] = [];
  let sawTimeout = false;
  let sawRefused = false;

  for (let i = 0; i < LATENCY_SAMPLES; i++) {
    checkAborted(options.signal);
    const rem = Math.min(LATENCY_CALL_MAX_MS, latencyDeadline - now(), remainingTotal());
    if (rem < 1) {
      sawTimeout = true;
      break;
    }
    try {
      const outcome = await probeLatency(options.transfer, Math.ceil(rem));
      checkAborted(options.signal);
      if (outcome.ok) {
        pings.push(outcome.pingMs);
      } else if (outcome.refused) {
        sawRefused = true;
        break;
      } else if (outcome.timedOut) {
        sawTimeout = true;
      }
    } catch (err) {
      if (isAbortLike(err) || options.signal?.aborted) {
        throw err;
      }
      if (isTimeoutLike(err)) {
        sawTimeout = true;
      }
    }
  }

  if (pings.length === 0) {
    const reason = sawRefused ? "refused" : sawTimeout ? "timeout" : "failed";
    const msg =
      reason === "refused"
        ? "Cloudflare refused the test"
        : reason === "timeout"
          ? "The speed test took too long"
          : "The speed test could not finish";
    throw new SpeedTestFailureError(reason, msg);
  }

  const latencyMs = computeMedian(pings);
  const jitterMs = computeJitter(pings);
  const latencySeries = [...pings];
  emit({ phase: "download", latencyMs, jitterMs, latencySeries });

  // Phase 2: download ladder
  const downloadResult = await measureDirection({
    phase: "download",
    rungs: DOWNLOAD_RUNGS,
    rungsBudgetMs: Math.min(DIRECTION_BUDGET_MS, Math.max(0, remainingTotal())),
    runStep: (bytes, maxMs) => probeDownload(options.transfer, bytes, maxMs),
    now,
    signal: options.signal,
    onSample: (bps, samples) =>
      emit({
        phase: "download",
        latencyMs,
        jitterMs,
        downloadBps: bps,
        downloadSeries: samples,
        latencySeries,
      }),
  });

  const downloadBps = downloadResult.bps;
  const uploadResult =
    downloadBps <= 0 && downloadResult.sawRefused
      ? { bps: 0, samples: [] as number[], sawTimeout: false, sawRefused: true }
      : await (() => {
          emit({
            phase: "upload",
            latencyMs,
            jitterMs,
            ...(downloadBps > 0 ? { downloadBps } : {}),
            ...(downloadResult.samples.length > 0 ? { downloadSeries: downloadResult.samples } : {}),
            latencySeries,
          });
          return measureDirection({
            phase: "upload",
            rungs: UPLOAD_RUNGS,
            rungsBudgetMs: Math.min(DIRECTION_BUDGET_MS, Math.max(0, remainingTotal())),
            runStep: (bytes, maxMs) => probeUpload(options.transfer, bytes, maxMs),
            now,
            signal: options.signal,
            onSample: (bps, samples) =>
              emit({
                phase: "upload",
                latencyMs,
                jitterMs,
                ...(downloadBps > 0 ? { downloadBps } : {}),
                ...(downloadResult.samples.length > 0
                  ? { downloadSeries: downloadResult.samples }
                  : {}),
                uploadBps: bps,
                uploadSeries: samples,
                latencySeries,
              }),
          });
        })();

  if (downloadBps <= 0 && uploadResult.bps <= 0) {
    const refused = sawRefused || downloadResult.sawRefused || uploadResult.sawRefused;
    const timedOut = downloadResult.sawTimeout || uploadResult.sawTimeout || sawTimeout;
    const reason = refused ? "refused" : timedOut ? "timeout" : "failed";
    const msg =
      reason === "refused"
        ? "Cloudflare refused the test"
        : reason === "timeout"
          ? "The speed test took too long"
          : "The speed test could not finish";
    throw new SpeedTestFailureError(reason, msg);
  }

  return {
    ...(downloadBps > 0 ? { downloadBps } : {}),
    ...(uploadResult.bps > 0 ? { uploadBps: uploadResult.bps } : {}),
    ...(downloadResult.samples.length > 0 ? { downloadSeries: downloadResult.samples } : {}),
    ...(uploadResult.samples.length > 0 ? { uploadSeries: uploadResult.samples } : {}),
    latencyMs,
    jitterMs,
    latencySeries,
    testedAtMs: Math.round(now()),
  };
}

interface DirectionOptions {
  readonly phase: "download" | "upload";
  readonly rungs: readonly number[];
  readonly rungsBudgetMs: number;
  readonly runStep: (bytes: number, maxMs: number) => Promise<ProbeOutcome>;
  readonly now: () => number;
  readonly signal?: AbortSignal;
  readonly onSample: (liveP90Bps: number, samples: readonly number[]) => void;
}

interface DirectionSummary {
  readonly bps: number;
  readonly samples: readonly number[];
  readonly sawTimeout: boolean;
  readonly sawRefused: boolean;
}

async function measureDirection(opts: DirectionOptions): Promise<DirectionSummary> {
  const dirStart = opts.now();
  const dirDeadline = dirStart + opts.rungsBudgetMs;
  const maxRung = opts.rungs[opts.rungs.length - 1]!;
  const rates: number[] = [];
  let nextSize = opts.rungs[0]!;
  let sawTimeout = false;
  let sawRefused = false;

  for (let attempt = 0; attempt < MAX_STEPS_PER_DIRECTION; attempt++) {
    checkAborted(opts.signal);
    const rem = dirDeadline - opts.now();
    if (rem < MIN_DIRECTION_TIME_MS && rates.length > 0) {
      break;
    }
    if (rem < 1) {
      sawTimeout = true;
      break;
    }

    let outcome: ProbeOutcome;
    try {
      outcome = await opts.runStep(nextSize, Math.max(1, Math.floor(rem)));
      checkAborted(opts.signal);
    } catch (err) {
      if (isAbortLike(err) || opts.signal?.aborted) {
        throw err;
      }
      if (isTimeoutLike(err)) {
        sawTimeout = true;
      }
      break;
    }

    if (outcome.ok) {
      rates.push(outcome.bps);
      opts.onSample(computeP90(rates), [...rates]);
    } else {
      if (outcome.refused) {
        sawRefused = true;
      }
      if (outcome.timedOut) {
        sawTimeout = true;
      }
    }

    if (outcome.refused) {
      break;
    }
    if (outcome.stoppedAtMaxMs) {
      break;
    }
    if (!outcome.ok && rates.length === 0) {
      break;
    }

    const elapsedDir = opts.now() - dirStart;
    if (outcome.durationMs >= STOP_REQUEST_MS) {
      break;
    }
    if (nextSize === maxRung && (elapsedDir >= STOP_REQUEST_MS || rates.length >= 2)) {
      break;
    }

    const afterRem = dirDeadline - opts.now();
    if (afterRem < MIN_DIRECTION_TIME_MS) {
      break;
    }
    nextSize = pickNextRung(opts.rungs, computeP90(rates), afterRem);
  }

  return { bps: computeP90(rates), samples: rates, sawTimeout, sawRefused };
}
