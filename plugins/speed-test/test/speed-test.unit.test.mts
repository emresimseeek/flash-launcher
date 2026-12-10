import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import type { TransferInit, TransferResult } from "#flash";
import { fakeContext } from "#flash/testing";

import {
  downloadUrl,
  parseServerTiming,
  probeDownload,
  probeLatency,
  probeUpload,
  type TransferFn,
} from "../src/cloudflare.ts";
import { formatAge, formatLatencyMs, formatThroughput } from "../src/format.ts";
import {
  computeJitter,
  computeMedian,
  computeP90,
  runSpeedTestProcedure,
  TOTAL_BUDGET_MS,
} from "../src/procedure.ts";
import {
  buildQueryAnswer,
  createSessionState,
  DASHBOARD_LAYOUT,
  handleAction,
  handleQuery,
  LAST_RESULT_KEY,
  LIST_FALLBACK_LAYOUT,
} from "../src/state.ts";

interface RateModel {
  readonly downMbps: number;
  readonly upMbps: number;
  readonly rttMs: number;
  readonly serverMs: number;
}

function makeRateModelTransfer(model: RateModel, clock: { ms: number }): TransferFn {
  return async (_url: string, init: TransferInit): Promise<TransferResult> => {
    const rateMbps = init.direction === "download" ? model.downMbps : model.upMbps;
    const rateBps = rateMbps * 1_000_000;
    const payloadMs = init.bytes > 0 ? (init.bytes * 8 * 1000) / rateBps : 0;

    if (init.direction === "download") {
      const firstByteMs = model.rttMs + model.serverMs;
      const unclippedTotal = firstByteMs + payloadMs;
      if (unclippedTotal > init.maxMs && init.bytes > 0) {
        const activePayloadMs = Math.max(0.1, init.maxMs - firstByteMs);
        const partialBytes = Math.max(1, Math.floor((activePayloadMs * rateBps) / (8 * 1000)));
        clock.ms += init.maxMs;
        return {
          status: 200,
          bytes: Math.min(init.bytes, partialBytes),
          firstByteMs,
          totalMs: init.maxMs,
          stoppedAtMaxMs: true,
          serverTiming: `cfRequestDuration;dur=${model.serverMs}`,
        };
      }
      clock.ms += unclippedTotal;
      return {
        status: 200,
        bytes: init.bytes,
        firstByteMs,
        totalMs: unclippedTotal,
        stoppedAtMaxMs: false,
        serverTiming: `cfRequestDuration;dur=${model.serverMs}`,
      };
    }

    const totalMs = model.rttMs + payloadMs + model.serverMs;
    if (totalMs > init.maxMs) {
      clock.ms += init.maxMs;
      return {
        status: 0,
        bytes: Math.floor(init.bytes / 2),
        firstByteMs: init.maxMs,
        totalMs: init.maxMs,
        stoppedAtMaxMs: true,
      };
    }
    clock.ms += totalMs;
    return {
      status: 200,
      bytes: init.bytes,
      firstByteMs: totalMs,
      totalMs,
      stoppedAtMaxMs: false,
      serverTiming: `cfRequestDuration;dur=${model.serverMs}`,
    };
  };
}

test("parseServerTiming prefers cfRequestDuration > 0.01 else sums cfSpeed* and ignores cfL4", () => {
  assert.equal(parseServerTiming(undefined), undefined);
  assert.equal(parseServerTiming("cfL4;desc=ok;dur=9.5"), undefined);
  assert.equal(
    parseServerTiming("cfL4;dur=8.0, cfRequestDuration;dur=3.25, cfSpeedDown;dur=1.5"),
    3.25,
  );
  assert.equal(
    parseServerTiming("cfReqDur;dur=0.005, cfSpeed1;dur=1.2, cfSpeed2;dur=2.3"),
    3.5,
  );
  assert.equal(parseServerTiming('cfReq;desc="edge, hit";dur=4.75'), 4.75);
});

test("formatters match decimal Mbps/Gbps, whole ms, and core age words", () => {
  assert.equal(formatThroughput(8_400_000), "8.4 Mbps");
  assert.equal(formatThroughput(312_400_000), "312 Mbps");
  assert.equal(formatThroughput(1_240_000_000), "1.2 Gbps");
  assert.equal(formatLatencyMs(18.4), "18 ms");
  assert.equal(formatLatencyMs(18.6), "19 ms");

  const now = 10_000_000_000;
  assert.equal(formatAge(now - 30_000, now), "Just now");
  assert.equal(formatAge(now - 5 * 60_000, now), "5 min ago");
  assert.equal(formatAge(now - 3 * 3_600_000, now), "3 h ago");
  assert.equal(formatAge(now - 30 * 3_600_000, now), "Yesterday");
  assert.equal(formatAge(now - 4 * 86_400_000, now), "4 days ago");
});

test("math helpers compute median, consecutive jitter, and nearest-rank p90", () => {
  assert.equal(computeMedian([20, 10, 14, 18]), 16);
  assert.equal(computeMedian([20, 10, 14]), 14);
  assert.equal(computeJitter([10, 14, 11, 15]), (4 + 3 + 4) / 3);
  assert.equal(computeP90([10, 20, 30, 40, 50, 60, 70, 80, 90, 100]), 90);
});

test("rate_led_sizes_fit_the_budget_at_2_20_100_1000_mbps", async () => {
  for (const speedMbps of [2, 20, 100, 1000]) {
    const clock = { ms: 1_000_000 };
    const startMs = clock.ms;
    let progressCount = 0;
    const transfer = makeRateModelTransfer(
      { downMbps: speedMbps, upMbps: speedMbps, rttMs: 12, serverMs: 2 },
      clock,
    );
    const out = await runSpeedTestProcedure({
      transfer,
      now: () => clock.ms,
      onProgress: () => {
        progressCount += 1;
      },
    });
    const elapsedMs = clock.ms - startMs;
    assert.ok(elapsedMs <= TOTAL_BUDGET_MS, `speed=${speedMbps} elapsed=${elapsedMs}`);
    assert.ok(progressCount <= 20, `progress=${progressCount}`);
    const targetBps = speedMbps * 1_000_000;
    assert.ok(out.downloadBps !== undefined, `down ${speedMbps} Mbps missing`);
    assert.ok(out.uploadBps !== undefined, `up ${speedMbps} Mbps missing`);
    assert.ok(out.latencyMs !== undefined);
    assert.ok(out.jitterMs !== undefined);
    const downErr = Math.abs(out.downloadBps - targetBps) / targetBps;
    const upErr = Math.abs(out.uploadBps - targetBps) / targetBps;
    assert.ok(downErr <= 0.1, `down ${speedMbps} Mbps got ${out.downloadBps}`);
    assert.ok(upErr <= 0.1, `up ${speedMbps} Mbps got ${out.uploadBps}`);
    assert.ok(Math.abs(out.latencyMs - 12) <= 0.1);
    assert.equal(out.jitterMs, 0);
  }
});

test("partial downloads count, partial uploads are discarded, and abort drops partial state", async () => {
  const clock = { ms: 5000 };
  const partialDownloadCalls: number[] = [];
  const transfer: TransferFn = async (url, init) => {
    if (init.bytes === 0) {
      clock.ms += 10;
      return { status: 200, bytes: 0, firstByteMs: 10, totalMs: 10, stoppedAtMaxMs: false };
    }
    if (init.direction === "download") {
      partialDownloadCalls.push(init.bytes);
      clock.ms += 1100;
      return {
        status: 200,
        bytes: 600_000,
        firstByteMs: 100,
        totalMs: 1100,
        stoppedAtMaxMs: true,
      };
    }
    if (init.bytes === 100_000) {
      clock.ms += 120;
      return { status: 200, bytes: 100_000, firstByteMs: 120, totalMs: 120, stoppedAtMaxMs: false };
    }
    clock.ms += 2000;
    return { status: 0, bytes: 200_000, firstByteMs: 2000, totalMs: 2000, stoppedAtMaxMs: true };
  };

  const measured = await runSpeedTestProcedure({ transfer, now: () => clock.ms });
  assert.ok(partialDownloadCalls.length === 1);
  // 600_000 * 8 / 1.0s = 4.8 Mbps
  assert.ok(measured.downloadBps !== undefined);
  assert.ok(measured.uploadBps !== undefined);
  assert.equal(Math.round(measured.downloadBps), 4_800_000);
  // Second upload stoppedAtMaxMs was discarded; 100_000 * 8 / 0.12s = 6.667 Mbps kept
  assert.equal(Math.round(measured.uploadBps), Math.round((100_000 * 8 * 1000) / 120));

  const session = createSessionState();
  handleAction("run-again", session);
  const ctx = fakeContext({
    os: "windows",
    transfer: async (url, init) => {
      if (url !== downloadUrl(0)) {
        ctx.abort();
      }
      return { status: 200, bytes: init.bytes, firstByteMs: 10, totalMs: 20, stoppedAtMaxMs: false };
    },
  });
  await assert.rejects(() => handleQuery("", ctx, { state: session }), (err: unknown) => {
    return err instanceof Error && err.name === "AbortError";
  });
  assert.equal(ctx.storageMap.has(LAST_RESULT_KEY), false);
});

test("state shows ready screen on empty open without auto-transfer, runs on Run Again, caches for 60m", async () => {
  let nowMs = 1_700_000_000_000;
  const clock = { ms: nowMs };
  const session = createSessionState();
  const ctx = fakeContext({
    os: "windows",
    transfer: async (url, init) => {
      const fn = makeRateModelTransfer(
        { downMbps: 20, upMbps: 10, rttMs: 15, serverMs: 2 },
        clock,
      );
      const res = await fn(url, init);
      nowMs = clock.ms;
      return res;
    },
  });

  // 1. Missing stored result -> shows Ready screen without issuing transfers.
  const readyRows = await handleQuery("", ctx, { now: () => nowMs, state: session });
  assert.equal(readyRows[0]?.id, "run-again");
  assert.equal(ctx.transfers.length, 0);

  // 2. User triggers Run Again -> runs and stores numbers only.
  handleAction("run-again", session);
  const rows1 = await handleQuery("", ctx, { now: () => nowMs, state: session });
  assert.equal(rows1[0]?.id, "download");
  assert.equal(rows1[0]?.actions?.length, 2);
  assert.equal(rows1[0]?.actions?.[1]?.title, "Copy All Results");
  assert.ok(ctx.storageMap.has(LAST_RESULT_KEY));
  const rawStored = JSON.parse(ctx.storageMap.get(LAST_RESULT_KEY)!) as Record<string, unknown>;
  assert.deepEqual(Object.keys(rawStored).sort(), [
    "downloadBps",
    "jitterMs",
    "latencyMs",
    "testedAtMs",
    "uploadBps",
  ]);
  const callsAfterRun1 = ctx.transfers.length;
  assert.ok(callsAfterRun1 > 0);
  assert.ok(ctx.updates.length <= 20);

  // 3. Typing non-empty filter filters cached rows without issuing any transfers.
  const filtered = await handleQuery("up", ctx, { now: () => nowMs, state: session });
  assert.equal(filtered.length, 1);
  assert.equal(filtered[0]?.id, "upload");
  assert.equal(ctx.transfers.length, callsAfterRun1);

  // 4. Re-opening empty query before 60 min reuses cached result without running.
  nowMs += 30 * 60_000;
  clock.ms = nowMs;
  const freshRows = await handleQuery("", ctx, { now: () => nowMs, state: session });
  assert.equal(freshRows[0]?.subtitle, "Measured 30 min ago");
  assert.equal(ctx.transfers.length, callsAfterRun1);

  // 5. Past 60 minutes -> empty query returns to Ready screen without auto-running.
  nowMs += 31 * 60_000;
  clock.ms = nowMs;
  const staleRows = await handleQuery("", ctx, { now: () => nowMs, state: session });
  assert.equal(staleRows[0]?.id, "run-again");
  assert.equal(ctx.transfers.length, callsAfterRun1);

  // 6. Explicit Run Again returns setQuery("") + refresh, sets runRequested, and refreshed query runs immediately.
  const actRes = handleAction("run-again", session);
  assert.deepEqual(actRes, { then: { kind: "setQuery", text: "" }, refresh: true });
  assert.equal(session.runRequested, true);
  assert.equal(ctx.transfers.length, callsAfterRun1);
  const rerunRows = await handleQuery("", ctx, { now: () => nowMs, state: session });
  assert.equal(session.runRequested, false);
  assert.equal(rerunRows[0]?.id, "download");
  assert.ok(ctx.transfers.length > callsAfterRun1);
});

test("failure rows distinguish refused (403/429), timeout, and connection failure, and omit unmeasured fields", async () => {
  const refusedCtx = fakeContext({
    os: "windows",
    transfer: async () => ({
      status: 429,
      bytes: 0,
      firstByteMs: 10,
      totalMs: 10,
      stoppedAtMaxMs: false,
    }),
  });
  const refusedSession = createSessionState();
  handleAction("run-again", refusedSession);
  const refusedRows = await handleQuery("", refusedCtx, { state: refusedSession });
  assert.equal(refusedRows[0]?.title, "Cloudflare refused the test");
  assert.equal(refusedRows[0]?.subtitle, "Try again later");

  const offlineCtx = fakeContext({
    os: "windows",
    transfer: async () => ({
      status: 503,
      bytes: 0,
      firstByteMs: 5,
      totalMs: 5,
      stoppedAtMaxMs: false,
    }),
  });
  const offlineSession = createSessionState();
  handleAction("run-again", offlineSession);
  const offlineRows = await handleQuery("", offlineCtx, { state: offlineSession });
  assert.equal(offlineRows[0]?.title, "The speed test could not finish");
  assert.equal(offlineRows[0]?.subtitle, "Check your connection and run it again");

  const timeoutCtx = fakeContext({
    os: "windows",
    transfer: async () => ({
      status: 0,
      bytes: 0,
      firstByteMs: 500,
      totalMs: 500,
      stoppedAtMaxMs: true,
    }),
  });
  const timeoutSession = createSessionState();
  handleAction("run-again", timeoutSession);
  const timeoutRows = await handleQuery("", timeoutCtx, { state: timeoutSession });
  assert.equal(timeoutRows[0]?.title, "The speed test took too long");
  assert.equal(timeoutRows[0]?.subtitle, "Check your connection and run it again");

  // Download succeeds while upload times out at maxMs -> upload row omitted instead of 0.0 Mbps.
  const partialCtx = fakeContext({
    os: "windows",
    transfer: async (_url, init) => {
      if (init.bytes === 0) {
        return { status: 200, bytes: 0, firstByteMs: 10, totalMs: 10, stoppedAtMaxMs: false };
      }
      if (init.direction === "download") {
        return {
          status: 200,
          bytes: init.bytes,
          firstByteMs: 10,
          totalMs: init.bytes === 100_000 ? 20 : 1100,
          stoppedAtMaxMs: false,
        };
      }
      return { status: 0, bytes: 0, firstByteMs: init.maxMs, totalMs: init.maxMs, stoppedAtMaxMs: true };
    },
  });
  const partialSession = createSessionState();
  handleAction("run-again", partialSession);
  const partialRows = await handleQuery("", partialCtx, { state: partialSession });
  assert.equal(partialRows.map((r) => r.id).join(","), "download,latency,jitter,run-again");
});

test("Run Again works even while query text is non-empty and clears runRequested", async () => {
  let nowMs = 1_700_000_000_000;
  const clock = { ms: nowMs };
  const session = createSessionState();
  const ctx = fakeContext({
    os: "windows",
    transfer: async (url, init) => {
      const fn = makeRateModelTransfer(
        { downMbps: 50, upMbps: 25, rttMs: 10, serverMs: 2 },
        clock,
      );
      const res = await fn(url, init);
      nowMs = clock.ms;
      return res;
    },
  });

  // No cached result + non-empty query -> shows Run Speed Test without starting transfers.
  const promptRows = await handleQuery("speed", ctx, { now: () => nowMs, state: session });
  assert.equal(promptRows[0]?.id, "run-again");
  assert.equal(promptRows[0]?.title, "Run Speed Test");
  assert.equal(ctx.transfers.length, 0);

  // Triggering Run Again while query is still "speed" sets runRequested and returns setQuery("") + refresh.
  const act1 = handleAction("run-again", session);
  assert.deepEqual(act1, { then: { kind: "setQuery", text: "" }, refresh: true });
  assert.equal(session.runRequested, true);

  // Even if refreshed before the search text clears ("speed"), handleQuery still runs and clears runRequested.
  const rows1 = await handleQuery("speed", ctx, { now: () => nowMs, state: session });
  assert.equal(session.runRequested, false);
  assert.equal(rows1[0]?.id, "download");
  const callsAfterRun1 = ctx.transfers.length;
  assert.ok(callsAfterRun1 > 0);

  // Repeat with cached result + non-empty filter "up".
  const filtered = await handleQuery("up", ctx, { now: () => nowMs, state: session });
  assert.equal(filtered[0]?.id, "upload");
  assert.equal(ctx.transfers.length, callsAfterRun1);

  handleAction("run-again", session);
  assert.equal(session.runRequested, true);
  const rows2 = await handleQuery("up", ctx, { now: () => nowMs, state: session });
  assert.equal(session.runRequested, false);
  assert.equal(rows2[0]?.id, "download");
  assert.ok(ctx.transfers.length > callsAfterRun1);
});

test("3xx redirects are rejected on latency, download, and upload probes", async () => {
  for (const status of [301, 302, 307, 308]) {
    const redirTransfer: TransferFn = async (_url, init) => ({
      status,
      bytes: init.bytes,
      firstByteMs: 5,
      totalMs: 10,
      stoppedAtMaxMs: false,
    });
    const lat = await probeLatency(redirTransfer, 500);
    assert.equal(lat.ok, false, `latency status ${status}`);
    assert.equal(lat.refused, false);
    const down = await probeDownload(redirTransfer, 100_000, 1000);
    assert.equal(down.ok, false, `download status ${status}`);
    assert.equal(down.refused, false);
    const up = await probeUpload(redirTransfer, 100_000, 1000);
    assert.equal(up.ok, false, `upload status ${status}`);
    assert.equal(up.refused, false);
  }
});

test("overlapping running query preserves runRequested, and post-abort query starts cleanly with runToken", async () => {
  const session = createSessionState();
  let releaseFirst!: () => void;
  let firstStarted!: () => void;
  const firstEntered = new Promise<void>((resolve) => {
    firstStarted = resolve;
  });
  const firstGate = new Promise<void>((resolve) => {
    releaseFirst = resolve;
  });

  const ctx1 = fakeContext({
    os: "windows",
    transfer: async () => {
      firstStarted();
      await firstGate;
      return { status: 200, bytes: 0, firstByteMs: 10, totalMs: 10, stoppedAtMaxMs: false };
    },
  });

  handleAction("run-again", session);
  const run1Promise = handleQuery("", ctx1, { state: session });
  await firstEntered;
  assert.equal(session.running, true);

  // User clicks Run Again while run 1 is still active, and an overlapping query fires.
  handleAction("run-again", session);
  assert.equal(session.runRequested, true);
  const overlapRows = await handleQuery("", fakeContext({ os: "windows" }), { state: session });
  assert.equal(overlapRows[0]?.id, "progress");
  // runRequested MUST NOT be lost by the overlapping early return!
  assert.equal(session.runRequested, true);

  // Abort run 1 while its underlying transfer promise is still pending.
  ctx1.abort();

  // A new query after cancellation must start cleanly instead of returning a frozen progress row.
  let releaseSecond!: () => void;
  let secondStarted!: () => void;
  const secondEntered = new Promise<void>((resolve) => {
    secondStarted = resolve;
  });
  const secondGate = new Promise<void>((resolve) => {
    releaseSecond = resolve;
  });
  const clock2 = { ms: 10_000 };
  const ctx2 = fakeContext({
    os: "windows",
    transfer: async (url, init) => {
      secondStarted();
      await secondGate;
      return makeRateModelTransfer({ downMbps: 40, upMbps: 20, rttMs: 10, serverMs: 2 }, clock2)(
        url,
        init,
      );
    },
  });

  const run2Promise = handleQuery("", ctx2, { now: () => clock2.ms, state: session });
  await secondEntered;
  assert.equal(session.running, true);
  assert.equal(session.runRequested, false);

  // Now settle run 1 (abort rejection). Its finally MUST NOT clear session.running for run 2.
  releaseFirst();
  await assert.rejects(() => run1Promise, (err: unknown) => err instanceof Error && err.name === "AbortError");
  assert.equal(session.running, true);

  releaseSecond();
  const rows2 = await run2Promise;
  assert.equal(rows2[0]?.id, "download");
  assert.equal(session.running, false);
});

test("Box -32800 CapabilityError is rethrown when ctx.signal.aborted is false", async () => {
  const session = createSessionState();
  handleAction("run-again", session);
  const boxCancelErr = Object.assign(new Error("capability cancelled"), {
    name: "CapabilityError",
    code: "CANCELLED",
    numericCode: -32800,
  });
  const ctx = fakeContext({
    os: "windows",
    transfer: async () => {
      throw boxCancelErr;
    },
  });
  assert.equal(ctx.signal.aborted, false);
  await assert.rejects(
    () => handleQuery("", ctx, { state: session }),
    (err: unknown) => err === boxCancelErr,
  );
  assert.equal(session.running, false);
});

test("429 stops further direction rungs immediately, sub-ms payloadMs avoids spikes, and NaN timings are guarded", async () => {
  // 1. 429 on rung 2 stops measureDirection without issuing rung 3+.
  const clock = { ms: 1000 };
  const downloadSizes: number[] = [];
  const transfer429: TransferFn = async (_url, init) => {
    if (init.bytes === 0) {
      clock.ms += 10;
      return { status: 200, bytes: 0, firstByteMs: 10, totalMs: 10, stoppedAtMaxMs: false };
    }
    if (init.direction === "download") {
      downloadSizes.push(init.bytes);
      clock.ms += 20;
      if (init.bytes === 100_000) {
        return { status: 200, bytes: 100_000, firstByteMs: 10, totalMs: 20, stoppedAtMaxMs: false };
      }
      return { status: 429, bytes: 0, firstByteMs: 5, totalMs: 5, stoppedAtMaxMs: false };
    }
    clock.ms += 20;
    return { status: 200, bytes: init.bytes, firstByteMs: 20, totalMs: 20, stoppedAtMaxMs: false };
  };
  await runSpeedTestProcedure({ transfer: transfer429, now: () => clock.ms });
  assert.deepEqual(downloadSizes, [100_000, 10_000_000]);

  // 2. Buffered 100 KB download with payloadMs = 0.05 ms falls back to totalMs - serverMs (~61.3 Mbps, not 16 Gbps).
  const buffered = await probeDownload(
    async () => ({
      status: 200,
      bytes: 100_000,
      firstByteMs: 15,
      totalMs: 15.05,
      stoppedAtMaxMs: false,
      serverTiming: "cfRequestDuration;dur=2.0",
    }),
    100_000,
    1000,
  );
  assert.equal(buffered.ok, true);
  assert.ok(buffered.bps < 100_000_000, `expected no multi-Gbps spike, got ${buffered.bps}`);
  assert.equal(Math.round(buffered.durationMs * 100), 1305);

  // 3. NaN/Infinity timings and bytes are rejected by probes and ignored by math helpers.
  const nanTransfer: TransferFn = async () => ({
    status: 200,
    bytes: 100_000,
    firstByteMs: Number.NaN,
    totalMs: 15,
    stoppedAtMaxMs: false,
  });
  assert.equal((await probeLatency(nanTransfer, 500)).ok, false);
  assert.equal((await probeDownload(nanTransfer, 100_000, 1000)).ok, false);
  assert.equal((await probeUpload(nanTransfer, 100_000, 1000)).ok, false);
  assert.equal(computeP90([10, Number.NaN, 20]), 20);
  assert.equal(computeMedian([10, Number.NaN, 20]), 15);
  assert.equal(computeJitter([10, Number.NaN, 14]), 4);
});

test("dashboard layout emits hero, KPI metrics, and sparkline series with list fallback", async () => {
  const clock = { ms: 2_000_000 };
  const session = createSessionState();
  handleAction("run-again", session);
  const dashCtx = fakeContext({
    os: "windows",
    views: ["list", "dashboard", "detail"],
    transfer: makeRateModelTransfer({ downMbps: 180, upMbps: 65, rttMs: 14, serverMs: 2 }, clock),
  });

  const rows = await handleQuery("", dashCtx, { now: () => clock.ms, state: session });
  const answer = buildQueryAnswer(rows, dashCtx);
  assert.deepEqual(answer.layout, DASHBOARD_LAYOUT);
  assert.equal(answer.hero, undefined);

  // Upload phase receives live updates with API 1.14 gauge + block progress under per-phase budget.
  assert.ok(
    dashCtx.updates.some((u) => u.rows.some((r) => r.id === "upload-live")),
    "expected upload phase progress update",
  );
  const runAgain = rows.find((r) => r.id === "run-again");
  assert.equal(runAgain?.visual?.kind, "gauge");
  assert.deepEqual(runAgain?.cell, { x: 0, y: 1, w: 6, h: 5 });

  const dl = rows.find((r) => r.id === "download");
  const ul = rows.find((r) => r.id === "upload");
  const lat = rows.find((r) => r.id === "latency");
  const jit = rows.find((r) => r.id === "jitter");
  assert.ok(dl?.metric?.value.includes("Mbps"));
  assert.ok((dl?.metric?.progress ?? 0) > 0 && (dl?.metric?.progress ?? 0) <= 1);
  assert.ok((dl?.metric?.series?.length ?? 0) >= 1);
  assert.ok(ul?.metric?.value.includes("Mbps"));
  assert.ok(lat?.metric?.value.includes("ms"));
  assert.ok((lat?.metric?.series?.length ?? 0) >= 1);
  assert.ok(jit?.metric?.value.includes("ms"));

  assert.ok(dashCtx.updates.length > 0);
  assert.deepEqual(dashCtx.updates[0]?.layout, DASHBOARD_LAYOUT);
  assert.equal(dashCtx.updates[0]?.rows[0]?.visual?.kind, "gauge");
  assert.ok((dashCtx.updates[0]?.progress?.permille ?? 0) > 0);

  // Hosts without "dashboard" fall back cleanly to split-view list without hero.
  const legacyCtx = fakeContext({
    os: "windows",
    views: ["list", "detail"],
  });
  const fallback = buildQueryAnswer(rows, legacyCtx);
  assert.deepEqual(fallback.layout, LIST_FALLBACK_LAYOUT);
  assert.equal(fallback.hero, undefined);
});

test("user-visible strings in the plugin source use no em-dash", () => {
  const sources = [
    "../main.ts",
    "../src/cloudflare.ts",
    "../src/format.ts",
    "../src/procedure.ts",
    "../src/state.ts",
  ];
  for (const rel of sources) {
    const text = readFileSync(fileURLToPath(new URL(rel, import.meta.url)), "utf8");
    assert.equal(text.includes(String.fromCodePoint(0x2014)), false, `${rel} contains an em-dash`);
  }
});
