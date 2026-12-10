import type {
  ActionResult,
  BadgeTone,
  BlockProgress,
  Layout,
  MetadataEntry,
  QueryAnswer,
  QueryContext,
  Row,
  Storage,
} from "#flash";

import { CLOUDFLARE_HOST, type TransferFn } from "./cloudflare.ts";
import { formatAge, formatLatencyMs, formatThroughput } from "./format.ts";
import {
  isAbortLike,
  runSpeedTestProcedure,
  SpeedTestFailureError,
  type ProgressSnapshot,
  type SpeedTestMeasurement,
} from "./procedure.ts";

export const LAST_RESULT_KEY = "lastResult";
export const STALE_AFTER_MS = 60 * 60 * 1000;

export const RUN_AGAIN_ACTION_ID = "run-again";

export interface SpeedTestSessionState {
  running: boolean;
  runRequested: boolean;
  runToken: number;
  activeSignal?: AbortSignal;
}

export function createSessionState(): SpeedTestSessionState {
  return {
    running: false,
    runRequested: false,
    runToken: 0,
  };
}

const defaultSessionState: SpeedTestSessionState = createSessionState();

interface StoredNumericResult {
  downloadBps?: number;
  uploadBps?: number;
  latencyMs?: number;
  jitterMs?: number;
  testedAtMs: number;
}

function isFiniteNonNeg(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v) && v >= 0;
}

function isOptionalFiniteNonNeg(v: unknown): boolean {
  return v === undefined || isFiniteNonNeg(v);
}

/** Parses stored JSON from `ctx.storage`, accepting only finite numeric measurement fields. */
export function parseStoredResult(raw: string | undefined): SpeedTestMeasurement | undefined {
  if (!raw) {
    return undefined;
  }
  try {
    const parsed = JSON.parse(raw) as Partial<StoredNumericResult>;
    if (
      !parsed ||
      typeof parsed !== "object" ||
      !isFiniteNonNeg(parsed.testedAtMs) ||
      !isOptionalFiniteNonNeg(parsed.downloadBps) ||
      !isOptionalFiniteNonNeg(parsed.uploadBps) ||
      !isOptionalFiniteNonNeg(parsed.latencyMs) ||
      !isOptionalFiniteNonNeg(parsed.jitterMs)
    ) {
      return undefined;
    }
    if (
      parsed.downloadBps === undefined &&
      parsed.uploadBps === undefined &&
      parsed.latencyMs === undefined &&
      parsed.jitterMs === undefined
    ) {
      return undefined;
    }
    return {
      ...(parsed.downloadBps !== undefined ? { downloadBps: parsed.downloadBps } : {}),
      ...(parsed.uploadBps !== undefined ? { uploadBps: parsed.uploadBps } : {}),
      ...(parsed.latencyMs !== undefined ? { latencyMs: parsed.latencyMs } : {}),
      ...(parsed.jitterMs !== undefined ? { jitterMs: parsed.jitterMs } : {}),
      testedAtMs: parsed.testedAtMs,
    };
  } catch {
    return undefined;
  }
}

/** Serializes only numeric result values into `ctx.storage` (zero location or host metadata). */
export async function saveResult(
  storage: Storage,
  result: SpeedTestMeasurement,
): Promise<void> {
  const payload: StoredNumericResult = {
    ...(result.downloadBps !== undefined ? { downloadBps: result.downloadBps } : {}),
    ...(result.uploadBps !== undefined ? { uploadBps: result.uploadBps } : {}),
    ...(result.latencyMs !== undefined ? { latencyMs: result.latencyMs } : {}),
    ...(result.jitterMs !== undefined ? { jitterMs: result.jitterMs } : {}),
    testedAtMs: result.testedAtMs,
  };
  await storage.set(LAST_RESULT_KEY, JSON.stringify(payload));
}

export async function loadResult(storage: Storage): Promise<SpeedTestMeasurement | undefined> {
  return parseStoredResult(await storage.get(LAST_RESULT_KEY));
}

function speedTone(bps: number): BadgeTone {
  const mbps = bps / 1_000_000;
  if (mbps >= 100) return "success";
  if (mbps >= 25) return "accent";
  return "warning";
}

function latencyTone(ms: number): BadgeTone {
  if (ms <= 30) return "success";
  if (ms <= 80) return "accent";
  return "warning";
}

function throughputProgress(bps: number): number {
  const mbps = Math.max(0, bps / 1_000_000);
  return Math.min(1, Math.log10(mbps + 1) / 3);
}

function latencyProgress(ms: number): number {
  return Math.max(0.05, Math.min(1, 1 - ms / 200));
}

export const DASHBOARD_LAYOUT: Layout = { kind: "dashboard", columns: 6 };
export const LIST_FALLBACK_LAYOUT: Layout = { kind: "list", splitView: true };

/** Selects the featured hero row id for hosts without API 1.14 gauge/placement visuals. */
export function selectHeroRowId(rows: readonly Row[]): string | undefined {
  if (rows.some((r) => r.visual?.kind === "gauge")) {
    return undefined;
  }
  for (const preferred of ["download", "progress", "upload", "latency", "jitter", RUN_AGAIN_ACTION_ID]) {
    if (rows.some((r) => r.id === preferred && r.metric !== undefined)) {
      return preferred;
    }
  }
  return undefined;
}

/** Builds a `QueryAnswer` using the API 1.14 6-column Bento dashboard when advertised, else split-view list. */
export function buildQueryAnswer(rows: Row[], ctx: QueryContext): QueryAnswer {
  const emptyView = {
    title: "No speed measurements yet",
    description: "Clear the filter or run a Cloudflare speed test.",
    icon: "bolt",
  };
  if (ctx.views.includes("dashboard")) {
    const hero = selectHeroRowId(rows);
    return {
      rows,
      layout: DASHBOARD_LAYOUT,
      backdrop: "studio",
      ...(hero !== undefined ? { hero } : {}),
      emptyView,
    };
  }
  return {
    rows,
    layout: LIST_FALLBACK_LAYOUT,
    emptyView,
  };
}

function buildMeasurementDetail(
  heading: string,
  note: string,
  dl: string | undefined,
  ul: string | undefined,
  lat: string | undefined,
  jit: string | undefined,
  age: string,
): Row["detail"] {
  const metadata: MetadataEntry[] = [
    ...(dl ? [{ label: "Download", text: dl }] : []),
    ...(ul ? [{ label: "Upload", text: ul }] : []),
    ...(lat ? [{ label: "Latency", text: lat }] : []),
    ...(jit ? [{ label: "Jitter", text: jit }] : []),
    { label: "Measured", text: age },
    { label: "Server", text: CLOUDFLARE_HOST },
  ];
  const lines = [`# ${heading}`, "", note, "", "| Metric | Result |", "| --- | --- |"];
  if (dl) lines.push(`| Download | **${dl}** |`);
  if (ul) lines.push(`| Upload | **${ul}** |`);
  if (lat) lines.push(`| Latency | **${lat}** |`);
  if (jit) lines.push(`| Jitter | **${jit}** |`);
  return { markdown: lines.join("\n"), metadata };
}

function metricRows(m: SpeedTestMeasurement, nowMs: number): Array<{ row: Row; keywords: string }> {
  const age = formatAge(m.testedAtMs, nowMs);
  const summaryParts: string[] = [];
  const dl = m.downloadBps !== undefined ? formatThroughput(m.downloadBps) : undefined;
  const ul = m.uploadBps !== undefined ? formatThroughput(m.uploadBps) : undefined;
  const lat = m.latencyMs !== undefined ? formatLatencyMs(m.latencyMs) : undefined;
  const jit = m.jitterMs !== undefined ? formatLatencyMs(m.jitterMs) : undefined;

  if (dl !== undefined) {
    summaryParts.push(`Download ${dl}`);
  }
  if (ul !== undefined) {
    summaryParts.push(`Upload ${ul}`);
  }
  if (lat !== undefined) {
    summaryParts.push(`Latency ${lat}`);
  }
  if (jit !== undefined) {
    summaryParts.push(`Jitter ${jit}`);
  }
  const copyAllText = summaryParts.join(" · ");

  const entries: Array<{ row: Row; keywords: string }> = [];
  if (dl !== undefined) {
    entries.push({
      keywords: "download speed mbps gbps rate",
      row: {
        id: "download",
        title: `Download: ${dl}`,
        subtitle: `Measured ${age}`,
        section: "Throughput",
        icon: "download",
        cell: { x: 0, y: 0, w: 2, h: 2 },
        badges: [{ text: dl, tone: speedTone(m.downloadBps!) }],
        metric: {
          value: dl,
          progress: throughputProgress(m.downloadBps!),
          tone: "accent",
          ...(m.downloadSeries && m.downloadSeries.length > 0
            ? { series: [...m.downloadSeries] }
            : {}),
        },
        detail: buildMeasurementDetail(
          `Download: ${dl}`,
          "Sustained downstream throughput measured via Cloudflare.",
          dl,
          ul,
          lat,
          jit,
          age,
        ),
        actions: [
          { kind: "copyText", title: "Copy Download Speed", text: dl },
          { kind: "copyText", title: "Copy All Results", text: copyAllText },
        ],
      },
    });
  }
  if (ul !== undefined) {
    entries.push({
      keywords: "upload speed mbps gbps rate",
      row: {
        id: "upload",
        title: `Upload: ${ul}`,
        subtitle: `Measured ${age}`,
        section: "Throughput",
        icon: "upload",
        cell: { x: 2, y: 0, w: 2, h: 2 },
        badges: [{ text: ul, tone: "purple" }],
        metric: {
          value: ul,
          progress: throughputProgress(m.uploadBps!),
          tone: "purple",
          ...(m.uploadSeries && m.uploadSeries.length > 0 ? { series: [...m.uploadSeries] } : {}),
        },
        detail: buildMeasurementDetail(
          `Upload: ${ul}`,
          "Sustained upstream throughput measured via Cloudflare.",
          dl,
          ul,
          lat,
          jit,
          age,
        ),
        actions: [
          { kind: "copyText", title: "Copy Upload Speed", text: ul },
          { kind: "copyText", title: "Copy All Results", text: copyAllText },
        ],
      },
    });
  }
  if (lat !== undefined) {
    entries.push({
      keywords: "latency ping ms delay",
      row: {
        id: "latency",
        title: `Latency: ${lat}`,
        subtitle: `Idle ping · ${CLOUDFLARE_HOST}`,
        section: "Responsiveness",
        icon: "clock",
        cell: { x: 4, y: 0, w: 1, h: 2 },
        badges: [{ text: lat, tone: latencyTone(m.latencyMs!) }],
        metric: {
          value: lat,
          progress: latencyProgress(m.latencyMs!),
          tone: latencyTone(m.latencyMs!),
          ...(m.latencySeries && m.latencySeries.length > 0
            ? { series: [...m.latencySeries] }
            : {}),
        },
        detail: buildMeasurementDetail(
          `Latency: ${lat}`,
          `Unloaded round-trip median against \`${CLOUDFLARE_HOST}\`.`,
          dl,
          ul,
          lat,
          jit,
          age,
        ),
        actions: [
          { kind: "copyText", title: "Copy Latency", text: lat },
          { kind: "copyText", title: "Copy All Results", text: copyAllText },
        ],
      },
    });
  }
  if (jit !== undefined) {
    entries.push({
      keywords: "jitter variation stability ms",
      row: {
        id: "jitter",
        title: `Jitter: ${jit}`,
        subtitle: "Latency stability",
        section: "Responsiveness",
        icon: "clock",
        cell: { x: 5, y: 0, w: 1, h: 2 },
        badges: [{ text: jit, tone: latencyTone(m.jitterMs!) }],
        metric: {
          value: jit,
          progress: latencyProgress(m.jitterMs! * 2),
          tone: latencyTone(m.jitterMs!),
        },
        detail: buildMeasurementDetail(
          `Jitter: ${jit}`,
          "Mean variation between consecutive latency probes.",
          dl,
          ul,
          lat,
          jit,
          age,
        ),
        actions: [
          { kind: "copyText", title: "Copy Jitter", text: jit },
          { kind: "copyText", title: "Copy All Results", text: copyAllText },
        ],
      },
    });
  }
  const gaugeBps = m.downloadBps ?? m.uploadBps ?? 0;
  const gaugeMbps = Math.max(0, gaugeBps / 1_000_000);
  const gaugeIsUpload = m.downloadBps === undefined && m.uploadBps !== undefined;
  entries.push({
    keywords: "run again retry refresh test speed",
    row: {
      id: RUN_AGAIN_ACTION_ID,
      title: "Run Again",
      subtitle: `Last run ${age} (${CLOUDFLARE_HOST})`,
      section: "Actions",
      icon: "gauge",
      cell: { x: 0, y: 1, w: 6, h: 5 },
      visual: {
        kind: "gauge",
        value: gaugeMbps,
        unit: "Mbps",
        scale: "speedMbps",
        tone: gaugeIsUpload ? "purple" : "accent",
        label: `Measured ${age} · Press Enter to re-test`,
      },
      detail: buildMeasurementDetail(
        "Run Speed Test Again",
        "Starts a fresh Cloudflare latency, download, and upload transfer probe.",
        dl,
        ul,
        lat,
        jit,
        age,
      ),
      actions: [
        { kind: "run", id: RUN_AGAIN_ACTION_ID, title: "Run Again", shortcut: "cmd+r", icon: "refresh" },
        ...(copyAllText ? [{ kind: "copyText" as const, title: "Copy All Results", text: copyAllText, icon: "copy" }] : []),
        ...(dl ? [{ kind: "copyText" as const, title: "Copy Download Speed", text: dl, icon: "download" }] : []),
        ...(ul ? [{ kind: "copyText" as const, title: "Copy Upload Speed", text: ul, icon: "upload" }] : []),
        ...(lat ? [{ kind: "copyText" as const, title: "Copy Latency", text: lat, icon: "clock" }] : []),
        ...(jit ? [{ kind: "copyText" as const, title: "Copy Jitter", text: jit, icon: "clock" }] : []),
      ],
    },
  });
  return entries;
}

export function buildResultRows(m: SpeedTestMeasurement, nowMs: number): Row[] {
  return metricRows(m, nowMs).map((entry) => entry.row);
}

export function filterRows(
  rows: ReadonlyArray<{ row: Row; keywords: string }>,
  queryText: string,
): Row[] {
  const needle = queryText.trim().toLowerCase();
  if (!needle) {
    return rows.map((entry) => entry.row);
  }
  return rows
    .filter((entry) => {
      const haystack = `${entry.row.title} ${entry.row.subtitle ?? ""} ${entry.keywords}`.toLowerCase();
      return haystack.includes(needle);
    })
    .map((entry) => entry.row);
}

export function buildPhaseProgress(snap: ProgressSnapshot): BlockProgress {
  if (snap.phase === "latency") {
    return { permille: 180, label: "Measuring latency...", tone: "accent" };
  }
  if (snap.phase === "download") {
    return { permille: 550, label: "Measuring download speed...", tone: "accent" };
  }
  return { permille: 880, label: "Measuring upload speed...", tone: "purple" };
}

export function buildProgressRows(snap: ProgressSnapshot): Row[] {
  const phaseLabel =
    snap.phase === "latency"
      ? "Measuring latency..."
      : snap.phase === "download"
        ? "Measuring download speed..."
        : "Measuring upload speed...";
  const phaseProgress = snap.phase === "latency" ? 0.2 : snap.phase === "download" ? 0.6 : 0.9;
  const activeBps =
    snap.phase === "upload" ? (snap.uploadBps ?? 0) : snap.phase === "download" ? (snap.downloadBps ?? 0) : 0;
  const activeMbps = Math.max(0, activeBps / 1_000_000);
  const liveHeroValue =
    snap.phase === "upload" && snap.uploadBps !== undefined
      ? formatThroughput(snap.uploadBps)
      : snap.downloadBps !== undefined
        ? formatThroughput(snap.downloadBps)
        : snap.latencyMs !== undefined
          ? formatLatencyMs(snap.latencyMs)
          : "Measuring...";
  const liveSeries =
    snap.phase === "upload" && snap.uploadSeries?.length
      ? [...snap.uploadSeries]
      : snap.downloadSeries?.length
        ? [...snap.downloadSeries]
        : snap.latencySeries?.length
          ? [...snap.latencySeries]
          : undefined;
  const rows: Row[] = [
    {
      id: "progress",
      title: phaseLabel,
      subtitle: `Probing ${CLOUDFLARE_HOST} · uses data on your plan`,
      icon: "gauge",
      cell: { x: 0, y: 1, w: 6, h: 5 },
      visual: {
        kind: "gauge",
        value: activeMbps,
        unit: "Mbps",
        scale: "speedMbps",
        tone: snap.phase === "upload" ? "purple" : "accent",
        label:
          snap.phase === "upload"
            ? "Uploading · Cloudflare"
            : snap.phase === "download"
              ? "Downloading · Cloudflare"
              : "Measuring Ping · Cloudflare",
      },
      metric: {
        value: liveHeroValue,
        progress: phaseProgress,
        tone: snap.phase === "upload" ? "purple" : "accent",
        ...(liveSeries ? { series: liveSeries } : {}),
      },
    },
  ];
  if (snap.latencyMs !== undefined) {
    const lat = formatLatencyMs(snap.latencyMs);
    rows.push({
      id: "latency-live",
      title: `Latency: ${lat}`,
      subtitle: snap.jitterMs !== undefined ? `Jitter ${formatLatencyMs(snap.jitterMs)}` : "Idle ping",
      icon: "clock",
      cell: { x: 0, y: 0, w: 2, h: 2 },
      metric: {
        value: lat,
        progress: latencyProgress(snap.latencyMs),
        tone: latencyTone(snap.latencyMs),
        ...(snap.latencySeries?.length ? { series: [...snap.latencySeries] } : {}),
      },
    });
  }
  if (snap.downloadBps !== undefined) {
    const dl = formatThroughput(snap.downloadBps);
    rows.push({
      id: "download-live",
      title: `Download: ${dl}`,
      subtitle: snap.phase === "download" ? "Measuring..." : "Measured",
      icon: "download",
      cell: { x: 2, y: 0, w: 2, h: 2 },
      metric: {
        value: dl,
        progress: throughputProgress(snap.downloadBps),
        tone: "accent",
        ...(snap.downloadSeries?.length ? { series: [...snap.downloadSeries] } : {}),
      },
    });
  }
  if (snap.uploadBps !== undefined) {
    const ul = formatThroughput(snap.uploadBps);
    rows.push({
      id: "upload-live",
      title: `Upload: ${ul}`,
      subtitle: "Measuring...",
      icon: "upload",
      cell: { x: 4, y: 0, w: 2, h: 2 },
      metric: {
        value: ul,
        progress: throughputProgress(snap.uploadBps),
        tone: "purple",
        ...(snap.uploadSeries?.length ? { series: [...snap.uploadSeries] } : {}),
      },
    });
  }
  return rows;
}

export function buildErrorRows(err: unknown): Row[] {
  if (err instanceof SpeedTestFailureError && err.reason === "refused") {
    return [
      {
        id: RUN_AGAIN_ACTION_ID,
        title: "Cloudflare refused the test",
        subtitle: "Try again later",
        actions: [{ kind: "run", id: RUN_AGAIN_ACTION_ID, title: "Run Again" }],
      },
    ];
  }
  const title =
    err instanceof SpeedTestFailureError && err.reason === "timeout"
      ? "The speed test took too long"
      : "The speed test could not finish";
  return [
    {
      id: RUN_AGAIN_ACTION_ID,
      title,
      subtitle: "Check your connection and run it again",
      actions: [{ kind: "run", id: RUN_AGAIN_ACTION_ID, title: "Run Again" }],
    },
  ];
}

export interface SpeedTestDeps {
  readonly now?: () => number;
  readonly transfer?: TransferFn;
  readonly state?: SpeedTestSessionState;
}

export function isStale(m: SpeedTestMeasurement | undefined, nowMs: number): boolean {
  if (!m) {
    return true;
  }
  return Math.max(0, nowMs - m.testedAtMs) > STALE_AFTER_MS;
}

async function runAndPersist(
  ctx: QueryContext,
  deps: SpeedTestDeps,
  onProgress?: (rows: Row[], progress: BlockProgress) => void,
  isCurrent: () => boolean = () => true,
): Promise<SpeedTestMeasurement> {
  const transfer = deps.transfer ?? ((url, init) => ctx.transfer(url, init));
  const result = await runSpeedTestProcedure({
    transfer,
    now: deps.now,
    signal: ctx.signal,
    onProgress: onProgress
      ? (snap) => {
          if (!ctx.signal.aborted && isCurrent()) {
            onProgress(buildProgressRows(snap), buildPhaseProgress(snap));
          }
        }
      : undefined,
  });
  if (!ctx.signal.aborted && isCurrent()) {
    await saveResult(ctx.storage, result);
  }
  return result;
}

export function buildReadyRows(): Row[] {
  return [
    {
      id: RUN_AGAIN_ACTION_ID,
      title: "Run Speed Test",
      subtitle: `Press Enter to measure download, upload, and latency (${CLOUDFLARE_HOST})`,
      section: "Speed Test",
      icon: "gauge",
      cell: { x: 0, y: 0, w: 6, h: 5 },
      visual: {
        kind: "gauge",
        value: 0,
        unit: "Mbps",
        scale: "speedMbps",
        tone: "accent",
        label: "Ready · Press Enter to GO",
      },
      metric: {
        value: "Ready",
        progress: 0,
        tone: "accent",
      },
      actions: [{ kind: "run", id: RUN_AGAIN_ACTION_ID, title: "Start Speed Test" }],
    },
  ];
}

/** Handles `query(text, ctx)` without starting a transfer until the user triggers Run / Enter. */
export async function handleQuery(
  text: string,
  ctx: QueryContext,
  deps: SpeedTestDeps = {},
): Promise<Row[]> {
  const now = deps.now ?? (() => Date.now());
  const session = deps.state ?? defaultSessionState;
  const trimmed = text.trim();
  const cached = await loadResult(ctx.storage);

  const forceRun = session.runRequested;
  if (!forceRun && trimmed.length > 0) {
    if (cached) {
      return filterRows(metricRows(cached, now()), trimmed);
    }
    return filterRows(
      [
        {
          keywords: "run start retry test speed",
          row: {
            id: RUN_AGAIN_ACTION_ID,
            title: "Run Speed Test",
            subtitle: `Press Enter to test (${CLOUDFLARE_HOST})`,
            actions: [{ kind: "run", id: RUN_AGAIN_ACTION_ID, title: "Run Again" }],
          },
        },
      ],
      trimmed,
    );
  }

  if (session.running && !session.activeSignal?.aborted) {
    return cached
      ? buildResultRows(cached, now())
      : buildProgressRows({ phase: "latency" });
  }

  session.runRequested = false;

  if (!forceRun) {
    if (cached && !isStale(cached, now())) {
      return buildResultRows(cached, now());
    }
    return buildReadyRows();
  }

  const token = (session.runToken ?? 0) + 1;
  session.runToken = token;
  session.running = true;
  session.activeSignal = ctx.signal;
  try {
    const fresh = await runAndPersist(
      ctx,
      deps,
      (rows, progress) => {
        if (ctx.views.includes("dashboard")) {
          const hero = selectHeroRowId(rows);
          ctx.update(rows, DASHBOARD_LAYOUT, {
            ...(hero !== undefined ? { hero } : {}),
            progress,
          });
        } else {
          ctx.update(rows);
        }
      },
      () => session.runToken === token,
    );
    return buildResultRows(fresh, now());
  } catch (err) {
    if (ctx.signal.aborted || isAbortLike(err)) {
      throw err;
    }
    return buildErrorRows(err);
  } finally {
    if (session.runToken === token) {
      session.running = false;
      session.activeSignal = undefined;
    }
  }
}

/** Marks `runRequested` in RAM, clears the query, and requests a refresh so progress streams live. */
export function handleAction(
  actId: string,
  state: SpeedTestSessionState = defaultSessionState,
): ActionResult {
  if (actId !== RUN_AGAIN_ACTION_ID) {
    return {};
  }
  state.runRequested = true;
  return { then: { kind: "setQuery", text: "" }, refresh: true };
}
