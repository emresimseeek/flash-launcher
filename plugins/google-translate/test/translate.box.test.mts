import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";

import { startPlugin } from "#flash/testing";

const PLUGIN_DIR = fileURLToPath(new URL("..", import.meta.url));
const FIXTURE = fileURLToPath(new URL("./fixtures/translate.json", import.meta.url));
const SLOW_FIXTURE = fileURLToPath(new URL("./fixtures/slow.json", import.meta.url));
// Runs against the WASM sandbox when plugin.wasm is built, else Node harness with --net-fixture.
const USE_BOX = process.env["FLASH_TEST_BOX"] === "1" || existsSync(join(PLUGIN_DIR, "plugin.wasm"));

test("google translate answers keyless and keyed fixtures, checks privacy, and respects input", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: FIXTURE,
  });
  try {
    const res = await session.query("günaydın, nasılsın");
    assert.equal(res.state, "ready");
    assert.equal(res.failed, undefined);
    assert.equal(res.rows[0]!.title, "good morning, how are you");
    assert.equal(res.rows[0]!.subtitle, "Turkish → English");

    const mdRes = await session.query("*a* [b](c)\nline 2");
    assert.equal(mdRes.rows[0]!.title, "*a* [b](c)\nline 2");
    assert.equal(mdRes.rows[0]!.subtitle, "German → English");

    // Non-editable selection puts Copy Translation before Paste Translation.
    await session.input("sel-not-editable", "selection", false);
    const selRes = await session.query("");
    assert.equal(selRes.rows[0]!.title, "translated selection");
    assert.equal(selRes.rows[0]!.actions?.[0]?.kind, "copyText");
    assert.equal(selRes.rows[0]!.actions?.[1]?.kind, "pasteText");
    await session.input(null);

    const probeRes = await session.query("privacyprobe-source-marker");
    assert.equal(probeRes.rows[0]!.title, "privacyprobe-target-marker");

    // Setting apiKey sends keyed POST with X-goog-api-key header and no key= in URL.
    await session.setSettings({ apiKey: "test-key-not-real" });
    const keyedRes = await session.query("merhaba");
    assert.equal(keyedRes.rows[0]!.title, "good morning from key");
    assert.ok(keyedRes.rows[0]!.subtitle?.includes("your key"));

    const logs = await session.log();
    for (const line of logs) {
      assert.equal(line.includes("privacyprobe-source-marker"), false);
      assert.equal(line.includes("privacyprobe-target-marker"), false);
      assert.equal(line.includes("test-key-not-real"), false);
      assert.equal(line.includes("günaydın"), false);
    }

    const reqs = session.requests();
    const keyedReq = reqs.find(
      (r) => r.urlWithoutQuery === "https://translation.googleapis.com/language/translate/v2",
    );
    assert.ok(keyedReq !== undefined);
    assert.equal(keyedReq.method, "POST");
    assert.ok(keyedReq.headerNames.includes("x-goog-api-key"));
    assert.equal(reqs.every((r) => !r.denied), true);
  } finally {
    await session.close();
  }
});

test("google translate stays READY across a 2000 ms slow-server fixture", async () => {
  const session = await startPlugin(PLUGIN_DIR, {
    box: USE_BOX,
    netFixture: SLOW_FIXTURE,
  });
  try {
    const res = await session.query("slow check");
    assert.equal(res.state, "ready");
    assert.equal(res.failed, undefined);
    assert.equal(res.rows[0]!.title, "slow reply ok");
  } finally {
    await session.close();
  }
});
