import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { startPlugin } from "#flash/testing";

const HERE = dirname(fileURLToPath(import.meta.url));
const PLUGIN_DIR = join(HERE, "..");
const FIXTURE = join(HERE, "fixtures", "cloudflare.json");
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));

test("speed-test shows ready screen on open, runs on Enter over net.transfer, filters cached rows, and re-runs", async () => {
  const h = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: FIXTURE,
    os: "windows",
  });
  try {
    // 1. First empty query shows Ready screen without issuing net.transfer calls.
    const ready = await h.query("");
    assert.equal(ready.rows.map((r) => r.id).join(","), "run-again");
    assert.equal(h.requests().length, 0);

    // 2. Activating Start Speed Test runs the fixture net.transfer measurement.
    const firstRun = await h.run(ready.rows[0]!, 0);
    assert.equal(firstRun.refresh, true);
    const initialRows = firstRun.rows ?? (await h.query("")).rows;
    assert.equal(initialRows.map((r) => r.id).join(","), "download,upload,latency,jitter,run-again");
    assert.equal(initialRows[0]?.title, "Download: 80 Mbps");
    assert.equal(initialRows[1]?.title, "Upload: 80 Mbps");
    assert.equal(initialRows[2]?.title, "Latency: 16 ms");
    assert.equal(initialRows[3]?.title, "Jitter: 4 ms");

    const countAfterRun1 = h.requests().length;
    assert.ok(countAfterRun1 >= 12);

    // 2. Non-empty text filters cached rows without issuing any net.transfer calls.
    const filtered = await h.query("jitter");
    assert.equal(filtered.rows.length, 1);
    assert.equal(filtered.rows[0]?.id, "jitter");
    assert.equal(h.requests().length, countAfterRun1);

    // 3. Returning to empty query shows cached rows, and Run Again runs a fresh measurement.
    const cached = await h.query("");
    assert.equal(h.requests().length, countAfterRun1);
    const runAgainRow = cached.rows[4];
    assert.ok(runAgainRow);
    const rerun = await h.run(runAgainRow, 0);
    assert.equal(rerun.refresh, true);
    assert.deepEqual(rerun.then, { kind: "setQuery", text: "" });
    assert.ok(h.requests().length > countAfterRun1);
    const refreshed = rerun.rows ?? (await h.query("")).rows;
    assert.equal(refreshed[0]?.title, "Download: 200 Mbps");
    assert.equal(refreshed[1]?.title, "Upload: 200 Mbps");

    // 4. Running Run Again while query text is non-empty ("jitter") still triggers a fresh run.
    const countBeforeRun3 = h.requests().length;
    const filteredRunAgain = await h.query("run");
    assert.equal(filteredRunAgain.rows[0]?.id, "run-again");
    const rerunFiltered = await h.run(filteredRunAgain.rows[0]!, 0);
    assert.equal(rerunFiltered.refresh, true);
    assert.deepEqual(rerunFiltered.then, { kind: "setQuery", text: "" });
    assert.ok(h.requests().length > countBeforeRun3);
    assert.equal(rerunFiltered.rows?.[0]?.id, "download");
  } finally {
    await h.close();
  }
});
