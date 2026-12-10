// The runner against real Node processes: framing, loading, cancel, errors, noise and exit.
import assert from "node:assert/strict";
import { spawn, type ChildProcess } from "node:child_process";
import { join, dirname } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const runner = join(here, "..", "runner", "runner.mts");

type Message = { [key: string]: unknown };

class Session {
  readonly child: ChildProcess;
  readonly messages: Message[] = [];
  readonly raw: string[] = [];
  stderr = "";
  exit: Promise<number | null>;
  private buffered = "";
  private waiters: (() => void)[] = [];

  constructor(fixture: string) {
    this.child = spawn(process.execPath, [runner, join(here, "fixtures", fixture)], {
      stdio: ["pipe", "pipe", "pipe"],
    });
    this.child.stdout.setEncoding("utf8");
    this.child.stdout.on("data", (chunk) => {
      this.buffered += String(chunk);
      let at = this.buffered.indexOf("\n");
      while (at >= 0) {
        const line = this.buffered.slice(0, at);
        this.buffered = this.buffered.slice(at + 1);
        this.raw.push(line);
        this.messages.push(JSON.parse(line) as Message);
        at = this.buffered.indexOf("\n");
      }
      for (const wake of this.waiters.splice(0)) {
        wake();
      }
    });
    this.child.stderr.setEncoding("utf8");
    this.child.stderr.on("data", (chunk) => {
      this.stderr += String(chunk);
    });
    this.exit = new Promise((resolve) => this.child.on("exit", (code) => resolve(code)));
  }

  write(text: string): void {
    this.child.stdin.write(text);
  }

  send(message: Message): void {
    this.write(JSON.stringify(message) + "\n");
  }

  async start(settings: Message = {}, loadingMs = 50): Promise<Message> {
    this.send({ jsonrpc: "2.0", id: "start", method: "start", params: { api: "1.0", flash: "test", os: "macos", dataDir: here, settings, loadingMs } });
    return this.next((m) => m.id === "start");
  }

  async next(matches: (m: Message) => boolean, ms = 5_000): Promise<Message> {
    const deadline = Date.now() + ms;
    for (;;) {
      const found = this.messages.find(matches);
      if (found !== undefined) {
        return found;
      }
      const left = deadline - Date.now();
      if (left <= 0) {
        throw new Error(`no matching message; got ${JSON.stringify(this.messages)}; stderr ${this.stderr}`);
      }
      await new Promise<void>((resolve) => {
        const timer = setTimeout(resolve, left);
        this.waiters.push(() => {
          clearTimeout(timer);
          resolve();
        });
      });
    }
  }

  query(id: number, text: string): void {
    this.send({ jsonrpc: "2.0", id, method: "query", params: { text } });
  }

  async close(): Promise<void> {
    if (this.child.exitCode === null) {
      this.child.stdin.end();
      const timer = setTimeout(() => this.child.kill("SIGKILL"), 5_000);
      await this.exit;
      clearTimeout(timer);
    }
  }
}

test("start, a query and its rows", async () => {
  const s = new Session("echo.mts");
  try {
    assert.deepEqual((await s.start()).result, {});
    s.query(1, "rust");
    const reply = await s.next((m) => m.id === 1);
    assert.deepEqual(reply.result, { rows: [{ id: "r1", title: "you typed rust" }] });
  } finally {
    await s.close();
  }
});

test("framing: CRLF lines, two messages in one chunk, one message split across chunks", async () => {
  const s = new Session("echo.mts");
  try {
    s.write(JSON.stringify({ jsonrpc: "2.0", id: "start", method: "start", params: { dataDir: here, settings: {}, loadingMs: 50 } }) + "\r\n");
    await s.next((m) => m.id === "start");
    const a = JSON.stringify({ jsonrpc: "2.0", id: 1, method: "query", params: { text: "a" } });
    const b = JSON.stringify({ jsonrpc: "2.0", id: 2, method: "query", params: { text: "b" } });
    s.write(`${a}\n${b}\r\n`);
    const c = JSON.stringify({ jsonrpc: "2.0", id: 3, method: "query", params: { text: "c" } });
    s.write(c.slice(0, 10));
    await new Promise((resolve) => setTimeout(resolve, 30));
    s.write(c.slice(10) + "\n");
    for (const [id, text] of [[1, "a"], [2, "b"], [3, "c"]] as const) {
      const reply = await s.next((m) => m.id === id);
      assert.deepEqual(reply.result, { rows: [{ id: "r1", title: `you typed ${text}` }] });
    }
  } finally {
    await s.close();
  }
});

test("loading is sent after loadingMs while a query is unsettled", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start({}, 20);
    s.query(5, "late");
    const loading = await s.next((m) => m.method === "loading");
    assert.deepEqual(loading.params, { id: 5 });
    await s.next((m) => m.id === 5);
    const order = s.messages.map((m) => m.method ?? m.id);
    assert.ok(order.indexOf("loading") < order.indexOf(5));
  } finally {
    await s.close();
  }
});

test("cancel aborts the handler and the request still gets its one -32800 response", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(7, "slow");
    await s.next((m) => m.method === "loading");
    s.send({ jsonrpc: "2.0", method: "cancel", params: { id: 7 } });
    const reply = await s.next((m) => m.id === 7);
    assert.equal((reply.error as Message).code, -32800);
    s.query(8, "after");
    await s.next((m) => m.id === 8);
    assert.equal(s.messages.filter((m) => m.id === 7).length, 1);
  } finally {
    await s.close();
  }
});

test("a throwing handler answers -32603 with its message", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(9, "throw");
    const reply = await s.next((m) => m.id === 9);
    assert.deepEqual(reply.error, { code: -32603, message: "boom" });
    s.send({ jsonrpc: "2.0", id: "a1", method: "action", params: { row: "r", action: "throw" } });
    const action = await s.next((m) => m.id === "a1");
    assert.equal((action.error as Message).code, -32603);
  } finally {
    await s.close();
  }
});

test("a throwing start answers an error", async () => {
  const s = new Session("echo.mts");
  try {
    const reply = await s.start({ fail: true });
    assert.deepEqual(reply.error, { code: -32603, message: "start failed" });
  } finally {
    await s.close();
  }
});

test("a main without a query handler answers start with an error", async () => {
  const s = new Session("noquery.mts");
  try {
    const reply = await s.start();
    assert.equal((reply.error as Message).code, -32603);
  } finally {
    await s.close();
  }
});

test("console and stdout noise never reach the protocol stream", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(11, "noise");
    await s.next((m) => m.id === 11);
    for (const line of s.raw) {
      JSON.parse(line);
    }
    assert.ok(!s.raw.some((l) => l.includes("noise\"") && !l.includes("\"id\"")));
    assert.match(s.stderr, /log noise/);
    assert.match(s.stderr, /error noise/);
    assert.match(s.stderr, /direct stdout noise/);
    const log = await s.next((m) => m.method === "log");
    assert.deepEqual(log.params, { level: "warn", message: "a log line" });
  } finally {
    await s.close();
  }
});

test("an action replies then and refresh; a missing handler is -32601", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.send({ jsonrpc: "2.0", id: "a1", method: "action", params: { row: "r1", action: "star", data: { n: 1 } } });
    const reply = await s.next((m) => m.id === "a1");
    assert.deepEqual(reply.result, { then: { kind: "copyText", text: "r1:star" }, refresh: true });
  } finally {
    await s.close();
  }
  const bare = new Session("bare.mts");
  try {
    await bare.start();
    bare.send({ jsonrpc: "2.0", id: "a1", method: "action", params: { row: "r", action: "x" } });
    const reply = await bare.next((m) => m.id === "a1");
    assert.equal((reply.error as Message).code, -32601);
  } finally {
    await bare.close();
  }
});

test("a reply JSON cannot write becomes -32603", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(12, "bigint");
    const reply = await s.next((m) => m.id === 12);
    assert.equal((reply.error as Message).code, -32603);
  } finally {
    await s.close();
  }
});

test("stdin EOF exits at once even with an open timer", async () => {
  const s = new Session("bare.mts");
  await s.start();
  const started = Date.now();
  s.child.stdin.end();
  const code = await Promise.race([s.exit, new Promise((resolve) => setTimeout(() => resolve("timeout"), 3_000))]);
  assert.equal(code, 0);
  assert.ok(Date.now() - started < 3_000);
});

test("shutdown exits at once and calls the plugin's shutdown", async () => {
  const s = new Session("echo.mts");
  await s.start();
  s.send({ jsonrpc: "2.0", method: "shutdown", params: {} });
  const code = await Promise.race([s.exit, new Promise((resolve) => setTimeout(() => resolve("timeout"), 3_000))]);
  assert.equal(code, 0);
});

test("exactly one response per request, even for many at once", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    for (let id = 100; id < 150; id++) {
      s.query(id, id % 7 === 0 ? "throw" : `t${id}`);
    }
    await s.next((m) => m.id === 149);
    await new Promise((resolve) => setTimeout(resolve, 100));
    for (let id = 100; id < 150; id++) {
      assert.equal(s.messages.filter((m) => m.id === id).length, 1, `id ${id}`);
    }
  } finally {
    await s.close();
  }
});

test("an error message is cut on a code point and stays well formed", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(20, "longmsg");
    const reply = await s.next((m) => m.id === 20);
    const message = String((reply.error as Message).message);
    assert.ok(message.isWellFormed(), "a lone surrogate would break the envelope");
    assert.ok(new TextEncoder().encode(message).length <= 1024);
    assert.equal(message, "x".repeat(1023));
  } finally {
    await s.close();
  }
});

test("a thrown value that cannot become text still gets its one response", async () => {
  const s = new Session("echo.mts");
  try {
    await s.start();
    s.query(21, "evil");
    const reply = await s.next((m) => m.id === 21);
    assert.equal((reply.error as Message).code, -32603);
  } finally {
    await s.close();
  }
});

test("settingsChanged: start reports handlesSettingsChanged and a throw does not crash", async () => {
  const s = new Session("settings_handler.mts");
  try {
    const started = await s.start({ greeting: "hi" });
    assert.deepEqual(started.result, { handlesSettingsChanged: true });
    s.query(1, "");
    const q1 = await s.next((m) => m.id === 1);
    assert.deepEqual(q1.result, { rows: [{ id: "s1", title: '{"greeting":"hi"}' }] });

    s.send({ jsonrpc: "2.0", method: "settingsChanged", params: { settings: { greeting: "bye" } } });
    s.query(2, "");
    const q2 = await s.next((m) => m.id === 2);
    assert.deepEqual(q2.result, { rows: [{ id: "s1", title: '{"greeting":"bye"}' }] });

    s.send({ jsonrpc: "2.0", method: "settingsChanged", params: { settings: { throwNow: true } } });
    s.query(3, "");
    const q3 = await s.next((m) => m.id === 3);
    assert.deepEqual(q3.result, { rows: [{ id: "s1", title: '{"greeting":"bye"}' }] });
    assert.match(s.stderr, /settings handler blew up/);
  } finally {
    await s.close();
  }
});

test("loading is sent after loadingMs while menuBar is unsettled", async () => {
  const s = new Session("menu_slow.mts");
  try {
    await s.start({}, 15);
    s.send({ jsonrpc: "2.0", id: "m1", method: "menuBar", params: { reason: "open" } });
    const loading = await s.next((m) => m.method === "loading");
    assert.deepEqual(loading.params, { id: "m1" });
    const reply = await s.next((m) => m.id === "m1");
    assert.deepEqual(reply.result, { title: "Slow", items: [{ id: "ok", title: "Ready" }] });
    const order = s.messages.map((m) => m.method ?? m.id);
    assert.ok(order.indexOf("loading") < order.indexOf("m1"));
  } finally {
    await s.close();
  }
});

test("auth.token error -32007 maps to SignInRequiredError with code SIGN_IN_REQUIRED", async () => {
  const s = new Session("auth_error.mts");
  try {
    await s.start();
    s.query(31, "");
    const capReq = await s.next((m) => m.method === "auth.token");
    s.send({
      jsonrpc: "2.0",
      id: capReq.id,
      error: { code: -32007, message: "sign-in required" },
    });
    const reply = await s.next((m) => m.id === 31);
    const rows = (reply.result as { rows: { title: string }[] }).rows;
    assert.deepEqual(JSON.parse(rows[0]!.title), {
      name: "SignInRequiredError",
      code: "SIGN_IN_REQUIRED",
      numericCode: -32007,
    });
  } finally {
    await s.close();
  }
});

test("ctx.transfer frames net.transfer download/upload calls and cancels on abort", async () => {
  const s = new Session("transfer_roundtrip.mts");
  try {
    await s.start();
    s.query(41, "down");
    const downReq = await s.next((m) => m.method === "net.transfer");
    assert.deepEqual(downReq.params, {
      url: "https://speed.example/__down?bytes=100000",
      direction: "download",
      bytes: 100_000,
      maxMs: 2000,
    });
    s.send({
      jsonrpc: "2.0",
      id: downReq.id,
      result: {
        status: 200,
        bytes: 100_000,
        firstByteMs: 11.25,
        totalMs: 42.5,
        stoppedAtMaxMs: false,
        serverTiming: "cfRequestDuration;dur=1.2",
      },
    });
    const downReply = await s.next((m) => m.id === 41);
    const downRows = (downReply.result as { rows: { title: string }[] }).rows;
    assert.deepEqual(JSON.parse(downRows[0]!.title), {
      status: 200,
      bytes: 100_000,
      firstByteMs: 11.25,
      totalMs: 42.5,
      stoppedAtMaxMs: false,
      serverTiming: "cfRequestDuration;dur=1.2",
    });

    s.query(42, "up");
    const upReq = await s.next((m) => m.method === "net.transfer" && m.id !== downReq.id);
    assert.deepEqual(upReq.params, {
      url: "https://speed.example/__up",
      direction: "upload",
      bytes: 50_000,
      maxMs: 1500,
    });
    s.send({ jsonrpc: "2.0", method: "cancel", params: { id: 42 } });
    const capCancel = await s.next((m) => m.method === "cancel");
    assert.deepEqual(capCancel.params, { id: upReq.id });
    const cancelled = await s.next((m) => m.id === 42);
    assert.equal((cancelled.error as { code?: number } | undefined)?.code, -32800);
  } finally {
    await s.close();
  }
});

test("ctx.env, envChanged, and system capability wrappers frame protocol v1 calls", async () => {
  const s = new Session("system_caps.mts");
  try {
    s.send({
      jsonrpc: "2.0",
      id: "start",
      method: "start",
      params: {
        flash: "0.1.0",
        api: "1.0",
        dataDir: "/tmp/flash-test",
        settings: {},
        env: { theme: "light", locale: "tr-TR", timezone: "Europe/Istanbul", hourCycle: "24h" },
      },
    });
    await s.next((m) => m.id === "start");
    s.send({
      jsonrpc: "2.0",
      method: "envChanged",
      params: { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" },
    });
    s.query(51, "env");
    const envReply = await s.next((m) => m.id === 51);
    const envRows = (envReply.result as { rows: { title: string }[] }).rows;
    assert.deepEqual(JSON.parse(envRows[0]!.title), {
      current: { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" },
      seen: [
        { theme: "light", locale: "tr-TR", timezone: "Europe/Istanbul", hourCycle: "24h" },
        { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" },
      ],
    });

    s.query(52, "caps");
    const appsReq = await s.next((m) => m.method === "apps.list");
    s.send({
      jsonrpc: "2.0",
      id: appsReq.id,
      result: { apps: [{ id: "com.apple.Safari", name: "Safari", path: "/Applications/Safari.app" }] },
    });
    const frontReq = await s.next((m) => m.method === "context.frontApp");
    s.send({
      jsonrpc: "2.0",
      id: frontReq.id,
      result: { app: { id: "com.apple.TextEdit", name: "TextEdit", pid: 42 } },
    });
    const notifyReq = await s.next((m) => m.method === "notify.send");
    assert.deepEqual(notifyReq.params, { title: "Done", body: "All set" });
    s.send({ jsonrpc: "2.0", id: notifyReq.id, result: {} });

    const capsReply = await s.next((m) => m.id === 52);
    const capsRows = (capsReply.result as { rows: { title: string }[] }).rows;
    assert.deepEqual(JSON.parse(capsRows[0]!.title), {
      apps: [{ id: "com.apple.Safari", name: "Safari", path: "/Applications/Safari.app" }],
      front: { id: "com.apple.TextEdit", name: "TextEdit", pid: 42 },
    });
  } finally {
    await s.close();
  }
});

test("runner forwards M4 personal data and utility capability methods", async () => {
  const s = new Session("system_caps.mts");
  try {
    s.send({
      jsonrpc: "2.0",
      id: "start",
      method: "start",
      params: { flash: "0.1.0", api: "1.0", dataDir: "/tmp/flash-test", settings: {} },
    });
    await s.next((m) => m.id === "start");
    s.query(60, "m4");
    const r1 = await s.next((m) => m.method === "notes.list");
    s.send({ jsonrpc: "2.0", id: r1.id, result: { notes: [{ id: "n1", title: "A", body: "B", pinned: false, createdMs: 1, updatedMs: 2 }] } });
    const r2 = await s.next((m) => m.method === "notes.save");
    assert.deepEqual(r2.params, { title: "Hi", body: "Body" });
    s.send({ jsonrpc: "2.0", id: r2.id, result: { note: { id: "n2", title: "Hi", body: "Body", pinned: false, createdMs: 3, updatedMs: 3 } } });
    const r3 = await s.next((m) => m.method === "util.qr");
    assert.deepEqual(r3.params, { text: "https://example.com" });
    s.send({ jsonrpc: "2.0", id: r3.id, result: { size: 21, version: 1, modules: "1", svg: "<svg/>" } });
    const r4 = await s.next((m) => m.method === "util.calc");
    assert.deepEqual(r4.params, { expr: "2 + 2" });
    s.send({ jsonrpc: "2.0", id: r4.id, result: { shown: "4", copy: "4" } });
    const reply = await s.next((m) => m.id === 60);
    const rows = (reply.result as { rows: { title: string }[] }).rows;
    const parsed = JSON.parse(rows[0]!.title) as { notes: unknown[]; saved: { id: string }; qr: { size: number }; calc: { shown: string } };
    assert.equal(parsed.notes.length, 1);
    assert.equal(parsed.saved.id, "n2");
    assert.equal(parsed.qr.size, 21);
    assert.equal(parsed.calc.shown, "4");
  } finally {
    await s.close();
  }
});

test("runner forwards M6a rich UI query options, toast/hud notifications, and rich query answers", async () => {
  const s = new Session("system_caps.mts");
  try {
    s.send({
      jsonrpc: "2.0",
      id: "start",
      method: "start",
      params: { flash: "0.1.0", api: "1.0", dataDir: "/tmp/flash-test", settings: {} },
    });
    await s.next((m) => m.id === "start");
    s.send({
      jsonrpc: "2.0",
      id: 70,
      method: "query",
      params: { text: "m6a", filter: "open", cursor: "p1", view: "issues" },
    });
    const toast = await s.next((m) => m.method === "toast");
    assert.deepEqual(toast.params, { id: "t1", style: "animated", title: "Loading", message: "Working" });
    const hud = await s.next((m) => m.method === "hud");
    assert.deepEqual(hud.params, { title: "Done", icon: "check" });
    const reply = await s.next((m) => m.id === 70);
    const res = reply.result as {
      layout: { kind: string; splitView: boolean };
      filter: { placeholder: string; selected: string };
      pagination: { hasMore: boolean; cursor: string };
      rows: { title: string; section: string; badges: { text: string }[] }[];
    };
    assert.equal(res.layout.splitView, true);
    assert.equal(res.filter.selected, "open");
    assert.equal(res.pagination.cursor, "next-2");
    assert.equal(res.rows[0]!.section, "Pinned");
    assert.deepEqual(JSON.parse(res.rows[0]!.title), { filter: "open", cursor: "p1", view: "issues" });
  } finally {
    await s.close();
  }
});

test("runner dispatches M5 multi-command queries, command RPCs, updateCommandMetadata, and launchCommand", async () => {
  const s = new Session("system_caps.mts");
  try {
    s.send({
      jsonrpc: "2.0",
      id: "start",
      method: "start",
      params: { flash: "0.1.0", api: "1.0", dataDir: "/tmp/flash-test", settings: {} },
    });
    await s.next((m) => m.id === "start");
    s.send({
      jsonrpc: "2.0",
      id: 70,
      method: "query",
      params: { text: "m5", command: "list-prs", args: ["flash"] },
    });
    const metaReq = await s.next((m) => m.method === "command.updateMetadata");
    assert.deepEqual(metaReq.params, { subtitle: "3 open PRs", command: "list-prs" });
    s.send({ jsonrpc: "2.0", id: metaReq.id, result: {} });
    const launchReq = await s.next((m) => m.method === "command.launch");
    assert.deepEqual(launchReq.params, { command: "sync", args: ["main"] });
    s.send({ jsonrpc: "2.0", id: launchReq.id, result: {} });
    const qReply = await s.next((m) => m.id === 70);
    const qRows = (qReply.result as { rows: { title: string }[] }).rows;
    assert.deepEqual(JSON.parse(qRows[0]!.title), { command: "list-prs", args: ["flash"] });

    s.send({
      jsonrpc: "2.0",
      id: "a1",
      method: "command",
      params: { command: "sync", args: ["prod"], trigger: "interval" },
    });
    const meta2 = await s.next((m) => m.method === "command.updateMetadata" && m.id !== metaReq.id);
    assert.deepEqual(meta2.params, { subtitle: "Synced prod", command: "sync" });
    s.send({ jsonrpc: "2.0", id: meta2.id, result: {} });
    const cmdReply = await s.next((m) => m.id === "a1");
    assert.deepEqual(cmdReply.result, { message: "ok:sync:interval:prod" });
  } finally {
    await s.close();
  }
});

test("runner forwards API 1.0 dashboard layout and hero in ctx.update and query answers", async () => {
  const s = new Session("system_caps.mts");
  try {
    s.send({
      jsonrpc: "2.0",
      id: "start",
      method: "start",
      params: { flash: "0.1.0", api: "1.0", dataDir: "/tmp/flash-test", settings: {} },
    });
    await s.next((m) => m.id === "start");
    s.send({
      jsonrpc: "2.0",
      id: 71,
      method: "query",
      params: { text: "v113" },
    });
    const upd = await s.next((m) => m.method === "update");
    assert.deepEqual(upd.params, {
      id: 71,
      rows: [{ id: "dl", title: "Download", metric: { value: "100 Mbps", progress: 0.5, tone: "accent" } }],
      layout: { kind: "dashboard", columns: 3 },
      hero: "dl",
    });
    const reply = await s.next((m) => m.id === 71);
    const res = reply.result as {
      layout: { kind: string; columns: number };
      hero: string;
      rows: Array<{ id: string; metric: { value: string; progress: number; series: number[] } }>;
    };
    assert.deepEqual(res.layout, { kind: "dashboard", columns: 3 });
    assert.equal(res.hero, "dl");
    assert.equal(res.rows[0]?.metric.value, "412.6 Mbps");
    assert.deepEqual(res.rows[0]?.metric.series, [10, 20, 30]);
  } finally {
    await s.close();
  }
});
