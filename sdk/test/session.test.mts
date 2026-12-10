// startPlugin against a stand-in harness: the request record and the reply timeout.
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import { startPlugin } from "../types/testing.mts";

const HERE = dirname(fileURLToPath(import.meta.url));
const FAKE_HARNESS = join(HERE, "fixtures", "fake_harness.mts");

// startPlugin runs `<FLASH_CLI> harness ... <folder>` with no cwd of its own. With FLASH_CLI set
// to Node, `harness` resolves against this process's cwd, so a small file named `harness` there
// stands in for the real CLI on every OS without a shell.
const WORK = mkdtempSync(join(tmpdir(), "flash-fake-harness-"));
writeFileSync(join(WORK, "harness"), `import(${JSON.stringify(pathToFileURL(FAKE_HARNESS).href)});\n`);
const PLUGIN = join(WORK, "plugin");
const SILENT = join(WORK, "silent");
const NET_FIXTURE = join(WORK, "net.json");

const previousCwd = process.cwd();
const previousCli = process.env["FLASH_CLI"];
process.chdir(WORK);
process.env["FLASH_CLI"] = process.execPath;
after(() => {
  process.chdir(previousCwd);
  if (previousCli === undefined) {
    delete process.env["FLASH_CLI"];
  } else {
    process.env["FLASH_CLI"] = previousCli;
  }
  rmSync(WORK, { recursive: true, force: true });
});

test("requests() without netFixture throws instead of reporting no requests", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN);
  try {
    assert.throws(() => session.requests(), /netFixture/);
  } finally {
    await session.close();
  }
});

test("requests() is empty before the first record and returns the recorded list after", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN, { netFixture: NET_FIXTURE });
  try {
    assert.deepEqual(session.requests(), []);
    await session.query("record-one");
    const reqs = session.requests();
    assert.equal(reqs.length, 1);
    assert.equal(reqs[0]?.urlWithoutQuery, "https://example.com/a");
  } finally {
    await session.close();
  }
});

test("requests() throws on a request record that is not JSON", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN, { netFixture: NET_FIXTURE });
  try {
    await session.query("record-garbage");
    assert.throws(() => session.requests(), /request record/);
  } finally {
    await session.close();
  }
});

test("requests() throws on a request record that is not a list", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN, { netFixture: NET_FIXTURE });
  try {
    await session.query("record-object");
    assert.throws(() => session.requests(), /not a list/);
  } finally {
    await session.close();
  }
});

test("a reply that never comes fails the request and every later one", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN, { timeoutMs: 3000 });
  try {
    assert.equal((await session.query("fine")).state, "ready");
    await assert.rejects(session.query("hang"), /did not answer query within 3000 ms/);
    await assert.rejects(session.query("fine"), /did not answer query within 3000 ms/);
  } finally {
    await session.close();
  }
});

test("a harness that never sends its handshake fails startPlugin", { timeout: 20_000 }, async () => {
  await assert.rejects(startPlugin(SILENT, { timeoutMs: 300 }), /did not answer the handshake within 300 ms/);
});

test("timeoutMs must be a timer-sized number of 0 or more", async () => {
  for (const timeoutMs of [-1, Number.NaN, Number.POSITIVE_INFINITY, 2 ** 31]) {
    await assert.rejects(startPlugin(PLUGIN, { timeoutMs }), /timeoutMs/);
  }
});

test("timeoutMs 0 turns the reply timeout off", { timeout: 20_000 }, async () => {
  const session = await startPlugin(PLUGIN, { timeoutMs: 0 });
  try {
    assert.equal((await session.query("fine")).state, "ready");
  } finally {
    await session.close();
  }
});
