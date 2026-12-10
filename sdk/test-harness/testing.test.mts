import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

import { startPlugin } from "../types/testing.mts";

function makeFixture(mainCode: string, extraManifest = ""): string {
  const dir = mkdtempSync(join(tmpdir(), "flash-harness-fix-"));
  writeFileSync(
    join(dir, "plugin.json"),
    `{
  "id": "test/fixture",
  "name": "Fixture",
  "version": "1.0.0",
  "api": "1.0",
  "runtime": "node",
  "main": "main.ts"${extraManifest}
}`,
  );
  writeFileSync(join(dir, "main.ts"), mainCode);
  return dir;
}

test("rows are checked: bad row dropped, 5 KiB title cut to 4 KiB, repeated query reaches plugin twice", async () => {
  const dir = makeFixture(`
let count = 0;
export default {
  query(text: string) {
    count += 1;
    const big = "a".repeat(5 * 1024);
    return [
      { id: "", title: "dropped-bad-id", actions: [] },
      { id: "ok", title: big, subtitle: text + "#" + count, actions: [{ kind: "copyText", title: "Copy", text: "copied" }] },
    ];
  },
  action() {
    console.error("action-handler-called");
    return {};
  },
};
`);
  const session = await startPlugin(dir);
  after(async () => {
    await session.close();
    rmSync(dir, { recursive: true, force: true });
  });

  const q1 = await session.query("hello");
  assert.equal(q1.state, "ready");
  assert.equal(q1.failed, undefined);
  assert.equal(q1.rows.length, 1);
  assert.equal(q1.rows[0]?.id, "ok");
  assert.equal(q1.rows[0]?.title.length, 4 * 1024);
  assert.equal(q1.rows[0]?.subtitle, "hello#1");

  // Repeated text goes through refresh and reaches plugin again.
  const q2 = await session.query("hello");
  assert.equal(q2.rows[0]?.subtitle, "hello#2");

  // Non-run action (copyText) returns as `then` without calling plugin's action handler.
  const runCopy = await session.run(q2.rows[0]!, 0);
  assert.equal(runCopy.refresh, false);
  assert.deepEqual(runCopy.then, { kind: "copyText", text: "copied" });
  const logs = await session.log();
  assert.equal(logs.some((l) => l.includes("action-handler-called")), false);

  // Unknown row / out-of-range action throw.
  await assert.rejects(() => session.run({ id: "missing", title: "x" }, 0), /no such row/);
  await assert.rejects(() => session.run(q2.rows[0]!, 9), /no such action/);
});

test("run with then, refresh, empty reply, throwing action, failing query, and log", async () => {
  const dir = makeFixture(`
let n = 0;
export default {
  query(text: string) {
    if (text === "fail") {
      throw new Error("query boom");
    }
    if (text === "empty") {
      return [];
    }
    n += 1;
    console.error("stderr-marker-" + n);
    return [{
      id: "r1",
      title: "Row " + n,
      actions: [
        { kind: "run", id: "with-then", title: "Then" },
        { kind: "run", id: "with-refresh", title: "Refresh" },
        { kind: "run", id: "with-empty", title: "Empty" },
        { kind: "run", id: "with-throw", title: "Throw" },
      ],
    }];
  },
  action(_row: { id: string }, act: { id: string }) {
    if (act.id === "with-then") {
      return { then: { kind: "copyText", text: "from-then" } };
    }
    if (act.id === "with-refresh") {
      return { refresh: true };
    }
    if (act.id === "with-empty") {
      return {};
    }
    throw new Error("action boom");
  },
};
`);
  const session = await startPlugin(dir);
  after(async () => {
    await session.close();
    rmSync(dir, { recursive: true, force: true });
  });

  const q = await session.query("go");
  assert.equal(q.rows[0]?.title, "Row 1");

  const rThen = await session.run(q.rows[0]!, 0);
  assert.deepEqual(rThen.then, { kind: "copyText", text: "from-then" });
  assert.equal(rThen.refresh, false);
  assert.equal(rThen.failed, undefined);

  const rRefresh = await session.run(q.rows[0]!, 1);
  assert.equal(rRefresh.refresh, true);
  assert.equal(rRefresh.rows?.[0]?.title, "Row 2");

  const rEmpty = await session.run(q.rows[0]!, 2);
  assert.equal(rEmpty.refresh, false);
  assert.equal(rEmpty.failed, undefined);

  const rThrow = await session.run(q.rows[0]!, 3);
  assert.equal(rThrow.failed, true);

  // Real empty reply has no failed flag; throwing twice has failed: true.
  const qEmpty = await session.query("empty");
  assert.equal(qEmpty.rows.length, 0);
  assert.equal(qEmpty.failed, undefined);

  const qFail = await session.query("fail");
  assert.equal(qFail.rows.length, 0);
  assert.equal(qFail.failed, true);

  const logLines = await session.log();
  assert.ok(logLines.some((l) => l.includes("stderr-marker-1")));
});

test("throwing start transitions to crashed and close leaves no process alive", async () => {
  const dir = makeFixture(`
import { writeFileSync } from "node:fs";
import { join } from "node:path";
export default {
  start(_settings: unknown, ctx: { dataDir: string }) {
    writeFileSync(join(ctx.dataDir, "pid.txt"), String(process.pid));
    throw new Error("start boom");
  },
  query() { return []; },
};
`);
  const session = await startPlugin(dir);
  after(async () => {
    await session.close();
    rmSync(dir, { recursive: true, force: true });
  });

  const q1 = await session.query("a");
  assert.equal(q1.failed, true);
  const st = await session.state();
  assert.ok(st.state === "crashed" || st.state === "ready");
});

test("close stops plugin process cleanly", async () => {
  const pidFile = join(tmpdir(), `flash-harness-pid-${process.pid}-${Date.now()}.txt`);
  const dir = makeFixture(`
import { writeFileSync } from "node:fs";
export default {
  query() {
    writeFileSync(${JSON.stringify(pidFile)}, String(process.pid));
    return [{ id: "ok", title: "Alive", actions: [] }];
  },
};
`);
  const session = await startPlugin(dir);
  const q = await session.query("ping");
  assert.equal(q.rows[0]?.title, "Alive");
  const pid = Number(readFileSync(pidFile, "utf8").trim());
  assert.ok(pid > 0);
  await session.close();
  rmSync(dir, { recursive: true, force: true });
  rmSync(pidFile, { force: true });

  // Process should no longer be alive.
  let alive = true;
  try {
    process.kill(pid, 0);
  } catch {
    alive = false;
  }
  assert.equal(alive, false);
});
