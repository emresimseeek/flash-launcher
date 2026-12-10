import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

interface MockHost {
  call(
    reqId: string,
    method: string,
    params: string,
    body?: Uint8Array,
  ): Promise<{ result: string; body?: Uint8Array }>;
  log(level: number, message: string): void;
  sleep(reqId: string, ms: number): Promise<void>;
  loading(id: string): void;
  update(id: bigint, payload: string): void;
}

interface BoxAdapter {
  dispatch(method: string, id: string, paramsJson: string): Promise<string>;
  notify(method: string, paramsJson: string): void;
}

interface BoxModule {
  createBoxAdapter(plugin: unknown): BoxAdapter;
  installBoxGlobals(): void;
}

const HERE = dirname(fileURLToPath(import.meta.url));
const BOX_SOURCE_PATH = join(HERE, "..", "box", "box.mts");
const TEMP_DIR = mkdtempSync(join(tmpdir(), "flash-box-unit-"));
const TEMP_BOX_PATH = join(TEMP_DIR, "box-under-test.mts");
const HOST_KEY = "__flashBoxTestMockHost";
const GLOBAL_NAMES = [
  "AbortController",
  "AbortSignal",
  "DOMException",
  "Headers",
  "Response",
  "fetch",
  "setTimeout",
  "clearTimeout",
  "console",
] as const;

const savedGlobals = new Map<string, unknown>();
const g = globalThis as Record<string, unknown>;
for (const name of GLOBAL_NAMES) {
  savedGlobals.set(name, g[name]);
}
const nativeSetTimeout = globalThis.setTimeout;

const mockHost: MockHost = {
  async call() {
    return { result: "{}" };
  },
  log() {},
  async sleep() {},
  loading() {},
  update() {},
};
g[HOST_KEY] = mockHost;

const source = readFileSync(BOX_SOURCE_PATH, "utf8").replace(
  'import * as host from "flash:plugin/host@1.0.0";',
  `const host = (globalThis as Record<string, unknown>)[${JSON.stringify(HOST_KEY)}] as {
    call(reqId: string, method: string, params: string, body?: Uint8Array): Promise<{ result: string; body?: Uint8Array }>;
    log(level: number, message: string): void;
    sleep(reqId: string, ms: number): Promise<void>;
    loading(id: string): void;
    update(id: bigint, payload: string): void;
  };`,
);
writeFileSync(TEMP_BOX_PATH, source);
const boxModule = (await import(pathToFileURL(TEMP_BOX_PATH).href)) as BoxModule;

let unhandledCount = 0;
process.on("unhandledRejection", () => {
  unhandledCount += 1;
});

after(() => {
  for (const name of GLOBAL_NAMES) {
    g[name] = savedGlobals.get(name);
  }
  delete g[HOST_KEY];
  rmSync(TEMP_DIR, { recursive: true, force: true });
});

test("box dispatch/notify supports settingsChanged, input, submit, suggest, menuBar, menuAction, and preserves ctx.os", async () => {
  const seenOs: Array<unknown> = [];
  const seenSettings: Array<unknown> = [];
  let seenInput: unknown;

  const plugin = {
    start(_settings: unknown, ctx: { os?: unknown }) {
      seenOs.push(ctx.os);
    },
    settingsChanged(settings: unknown) {
      seenSettings.push(settings);
    },
    query(_text: string, ctx: { os?: unknown; input?: unknown }) {
      seenOs.push(ctx.os);
      seenInput = ctx.input;
      return [{ id: "r", title: String(ctx.os) }];
    },
    action(_row: { id: string }, _act: { id: string }, ctx: { os?: unknown }) {
      seenOs.push(ctx.os);
      return { then: { kind: "copyText", text: String(ctx.os) } };
    },
    submit(page: { id: string }, values: Record<string, unknown>) {
      return { message: `${page.id}:${String(values.title ?? "")}` };
    },
    suggest(page: { id: string }, field: { id: string }, text: string) {
      return [{ value: `${page.id}/${field.id}:${text}`, title: text }];
    },
    menuBar(ctx: { reason: string }) {
      return { title: `mb:${ctx.reason}`, items: [] };
    },
    menuAction(act: { id: string }, ctx: { reason: string }) {
      return { message: `ma:${act.id}:${ctx.reason}` };
    },
  };
  const adapter = boxModule.createBoxAdapter(plugin);

  const startRes = JSON.parse(
    await adapter.dispatch(
      "start",
      "start",
      JSON.stringify({ os: "windows", views: ["list"], actions: [], loadingMs: 50 }),
    ),
  ) as { handlesSettingsChanged?: boolean };
  assert.equal(startRes.handlesSettingsChanged, true);

  adapter.notify("settingsChanged", JSON.stringify({ settings: { apiKey: "abc" } }));
  assert.deepEqual(seenSettings, [{ apiKey: "abc" }]);

  adapter.notify("input", JSON.stringify({ source: "selection", text: "hello", editable: false }));
  const queryRes = JSON.parse(
    await adapter.dispatch("query", "1", JSON.stringify({ text: "hi" })),
  ) as { rows: Array<{ title: string }> };
  assert.equal(queryRes.rows[0]?.title, "windows");
  assert.deepEqual(seenInput, { source: "selection", text: "hello", editable: false });

  const actionRes = JSON.parse(
    await adapter.dispatch("action", "a1", JSON.stringify({ row: "r", action: "go" })),
  ) as { then?: { text?: string } };
  assert.equal(actionRes.then?.text, "windows");

  const menuActionRes = JSON.parse(
    await adapter.dispatch(
      "action",
      "ma1",
      JSON.stringify({ origin: "menu", action: "refresh" }),
    ),
  ) as { message?: string };
  assert.equal(menuActionRes.message, "ma:refresh:action");

  const submitRes = JSON.parse(
    await adapter.dispatch(
      "submit",
      "s1",
      JSON.stringify({ view: "compose", values: { title: "Hi" } }),
    ),
  ) as { message?: string };
  assert.equal(submitRes.message, "compose:Hi");

  const suggestRes = JSON.parse(
    await adapter.dispatch(
      "suggest",
      "sg1",
      JSON.stringify({ view: "compose", field: "to", text: "em" }),
    ),
  ) as { items: Array<{ value: string }> };
  assert.equal(suggestRes.items[0]?.value, "compose/to:em");

  const menuRes = JSON.parse(
    await adapter.dispatch("menuBar", "mb1", JSON.stringify({ reason: "interval" })),
  ) as { title?: string };
  assert.equal(menuRes.title, "mb:interval");

  assert.deepEqual(seenOs, ["windows", "windows", "windows"]);
});

test("box installBoxGlobals installs working DOMException", () => {
  g.DOMException = undefined;
  boxModule.installBoxGlobals();
  const err = new DOMException("Timed out", "TimeoutError");
  assert.ok(err instanceof Error);
  assert.equal(err.name, "TimeoutError");
  assert.equal(err.message, "Timed out");
});

test("box loading timer emits host.loading and update preserves layout", async () => {
  const loaded: string[] = [];
  const updates: Array<{ id: bigint; payload: string }> = [];
  let fireLoading: (() => void) | undefined;

  mockHost.sleep = (_reqId, _ms) =>
    new Promise<void>((resolve) => {
      fireLoading = resolve;
    });
  mockHost.loading = (id) => loaded.push(id);
  mockHost.update = (id, payload) => updates.push({ id, payload });

  const adapter = boxModule.createBoxAdapter({
    async query(_text: string, ctx: { update(rows: unknown[], layout?: unknown): void }) {
      fireLoading?.();
      await Promise.resolve();
      ctx.update([{ id: "r1", title: "Loading..." }], { kind: "grid", columns: 3 });
      return { rows: [{ id: "r2", title: "Done" }], layout: { kind: "grid", columns: 3 } };
    },
  });

  const res = JSON.parse(
    await adapter.dispatch("query", "42", JSON.stringify({ text: "slow" })),
  ) as { rows: Array<{ id: string }>; layout?: { kind: string; columns: number } };
  assert.deepEqual(loaded, ["42"]);
  assert.equal(updates.length, 1);
  assert.equal(updates[0]!.id, 42n);
  assert.deepEqual(JSON.parse(updates[0]!.payload).layout, { kind: "grid", columns: 3 });
  assert.deepEqual(res.layout, { kind: "grid", columns: 3 });
});

test("box files.read forwards offset/length and ctx.upload forwards bodyParts", async () => {
  const calls: Array<{ reqId: string; method: string; params: Record<string, unknown> }> = [];
  mockHost.sleep = () => new Promise<void>(() => {});
  mockHost.call = async (reqId, method, params) => {
    calls.push({ reqId, method, params: JSON.parse(params) as Record<string, unknown> });
    if (method === "files.read") {
      return { result: "{}", body: new Uint8Array([65, 66]) };
    }
    return {
      result: JSON.stringify({ status: 201, url: "https://api.example/up", headers: [] }),
      body: new Uint8Array([111, 107]),
    };
  };

  const adapter = boxModule.createBoxAdapter({
    async query(
      _text: string,
      ctx: {
        files: { read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array> };
        upload(url: string, init: { method?: string; parts: unknown[] }): Promise<{ status: number; text(): Promise<string> }>;
      },
    ) {
      const slice = await ctx.files.read("att:1", { offset: 10, length: 2 });
      const resp = await ctx.upload("https://api.example/up", {
        method: "POST",
        parts: [{ text: "hdr:" }, { file: "att:1", offset: 0, length: 2, encoding: "raw" }],
      });
      return [{ id: "ok", title: `${slice.length}:${resp.status}:${await resp.text()}` }];
    },
  });

  const res = JSON.parse(
    await adapter.dispatch("query", "11", JSON.stringify({ text: "" })),
  ) as { rows: Array<{ title: string }> };
  assert.equal(res.rows[0]?.title, "2:201:ok");
  assert.deepEqual(calls[0], {
    reqId: "11",
    method: "files.read",
    params: { path: "att:1", offset: 10, length: 2 },
  });
  assert.equal(calls[1]!.method, "net.fetch");
  assert.deepEqual(calls[1]!.params.bodyParts, [
    { text: "hdr:" },
    { file: "att:1", offset: 0, length: 2, encoding: "raw" },
  ]);
});

test("notify(cancel) aborts only the targeted request, leaving concurrent submit alive", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  let resolveSubmit: (() => void) | undefined;
  let queryAborted = false;
  let submitAborted = false;

  const adapter = boxModule.createBoxAdapter({
    query(_text: string, ctx: { signal: AbortSignal }) {
      return new Promise((_resolve, reject) => {
        ctx.signal.addEventListener("abort", () => {
          queryAborted = true;
          reject(ctx.signal.reason);
        });
      });
    },
    submit(_page: { id: string }, _values: Record<string, unknown>, ctx: { signal: AbortSignal }) {
      return new Promise((resolve) => {
        ctx.signal.addEventListener("abort", () => {
          submitAborted = true;
        });
        resolveSubmit = () => resolve({ message: "submitted" });
      });
    },
  });

  const qPromise = adapter.dispatch("query", "7", JSON.stringify({ text: "cancel" }));
  const sPromise = adapter.dispatch("submit", "s1", JSON.stringify({ view: "f", values: {} }));

  adapter.notify("cancel", JSON.stringify({ id: 7 }));
  await assert.rejects(qPromise, (err: unknown) => (err as { code?: unknown }).code === -32800);
  assert.equal(queryAborted, true);
  assert.equal(submitAborted, false);

  resolveSubmit?.();
  const sRes = JSON.parse(await sPromise) as { message?: string };
  assert.equal(sRes.message, "submitted");
});

test("boxFetch does not leak unhandledRejection when signal aborts before host.call rejects", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  let rejectCall: ((err: unknown) => void) | undefined;
  mockHost.call = () =>
    new Promise((_resolve, reject) => {
      rejectCall = reject;
    });

  const beforeUnhandled = unhandledCount;
  const adapter = boxModule.createBoxAdapter({
    async query() {
      const ac = new AbortController();
      const pending = fetch("https://example.invalid/slow", { signal: ac.signal });
      ac.abort(new DOMException("Timed out", "TimeoutError"));
      await assert.rejects(
        pending,
        (e: unknown) => e instanceof Error && e.name === "TimeoutError",
      );
      rejectCall?.({ code: -32800, message: "cancelled" });
      await new Promise((resolve) => nativeSetTimeout(resolve, 20));
      return [{ id: "ok", title: "done" }];
    },
  });

  const res = JSON.parse(
    await adapter.dispatch("query", "9", JSON.stringify({ text: "probe" })),
  ) as { rows: Array<{ id: string }> };
  assert.equal(res.rows[0]?.id, "ok");
  assert.equal(unhandledCount, beforeUnhandled);
});

test("ctx.transfer in box forwards net.transfer params, result, and cancellation", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  const calls: Array<{ reqId: string; method: string; params: string }> = [];
  mockHost.call = async (reqId, method, params) => {
    calls.push({ reqId, method, params });
    return {
      result: JSON.stringify({
        status: 200,
        bytes: 250_000,
        firstByteMs: 8.5,
        totalMs: 30.25,
        stoppedAtMaxMs: false,
        serverTiming: "cfRequestDuration;dur=2.1",
      }),
    };
  };

  const adapter = boxModule.createBoxAdapter({
    async query(
      _text: string,
      ctx: {
        transfer(
          url: string,
          init: { direction: "download" | "upload"; bytes: number; maxMs: number },
        ): Promise<unknown>;
      },
    ) {
      const out = await ctx.transfer("https://speed.example/__up", {
        direction: "upload",
        bytes: 250_000,
        maxMs: 2500,
      });
      return [{ id: "ok", title: JSON.stringify(out) }];
    },
  });

  const parsed = JSON.parse(
    await adapter.dispatch("query", "10", JSON.stringify({ text: "" })),
  ) as { rows: Array<{ title: string }> };
  assert.equal(calls.length, 1);
  assert.equal(calls[0]!.reqId, "10");
  assert.equal(calls[0]!.method, "net.transfer");
  assert.deepEqual(JSON.parse(calls[0]!.params), {
    url: "https://speed.example/__up",
    direction: "upload",
    bytes: 250_000,
    maxMs: 2500,
  });
  assert.deepEqual(JSON.parse(parsed.rows[0]!.title), {
    status: 200,
    bytes: 250_000,
    firstByteMs: 8.5,
    totalMs: 30.25,
    stoppedAtMaxMs: false,
    serverTiming: "cfRequestDuration;dur=2.1",
  });
});

test("box adapter exposes live ctx.env, envChanged, and system capabilities", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  const calls: Array<{ method: string; params: string }> = [];
  mockHost.call = async (_reqId, method, params) => {
    calls.push({ method, params });
    if (method === "apps.list") {
      return { result: JSON.stringify({ apps: [{ id: "app.one", name: "One", path: "/One.app" }] }) };
    }
    if (method === "files.search") {
      return { result: JSON.stringify({ files: [{ name: "a.txt", path: "/a.txt", kind: "file", sizeBytes: 4, modifiedMs: 1 }] }) };
    }
    return { result: "{}" };
  };

  const seenEnvs: unknown[] = [];
  const adapter = boxModule.createBoxAdapter({
    start(_settings: unknown, ctx: unknown) {
      seenEnvs.push((ctx as { env: unknown }).env);
    },
    envChanged(env: unknown) {
      seenEnvs.push(env);
    },
    async query(_text: string, ctx: unknown) {
      const c = ctx as {
        env: unknown;
        apps: { list(): Promise<unknown[]> };
        files: { search(q: string, opts?: { limit?: number }): Promise<unknown[]> };
      };
      const apps = await c.apps.list();
      const files = await c.files.search("a", { limit: 5 });
      return [{ id: "ok", title: JSON.stringify({ env: c.env, seen: seenEnvs, apps, files }) }];
    },
  });

  await adapter.dispatch(
    "start",
    "start",
    JSON.stringify({
      settings: {},
      env: { theme: "light", locale: "tr-TR", timezone: "Europe/Istanbul", hourCycle: "24h" },
    }),
  );
  adapter.notify(
    "envChanged",
    JSON.stringify({ theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" }),
  );
  const out = JSON.parse(
    await adapter.dispatch("query", "11", JSON.stringify({ text: "" })),
  ) as { rows: Array<{ title: string }> };
  assert.deepEqual(calls, [
    { method: "apps.list", params: "{}" },
    { method: "files.search", params: JSON.stringify({ query: "a", limit: 5 }) },
  ]);
  assert.deepEqual(JSON.parse(out.rows[0]!.title), {
    env: { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" },
    seen: [
      { theme: "light", locale: "tr-TR", timezone: "Europe/Istanbul", hourCycle: "24h" },
      { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "12h" },
    ],
    apps: [{ id: "app.one", name: "One", path: "/One.app" }],
    files: [{ name: "a.txt", path: "/a.txt", kind: "file", sizeBytes: 4, modifiedMs: 1 }],
  });
});

test("box adapter leaves apps.openWith out because Flash refuses it to box plugins", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  const adapter = boxModule.createBoxAdapter({
    query(_text: string, ctx: unknown) {
      const apps = (ctx as { apps: Record<string, unknown> }).apps;
      return [{ id: "ok", title: JSON.stringify(Object.keys(apps)) }];
    },
  });
  const out = JSON.parse(
    await adapter.dispatch("query", "12", JSON.stringify({ text: "" })),
  ) as { rows: Array<{ title: string }> };
  assert.deepEqual(JSON.parse(out.rows[0]!.title), ["list"]);
});

test("box adapter exposes M4 personal data and utility namespaces", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  const calls: Array<{ method: string; params: string }> = [];
  mockHost.call = async (_reqId, method, params) => {
    calls.push({ method, params });
    if (method === "quicklinks.list") {
      return { result: JSON.stringify({ quicklinks: [{ id: 1, name: "Docs", urlTemplate: "https://example.com" }] }) };
    }
    if (method === "timers.start") {
      return { result: JSON.stringify({ id: "42" }) };
    }
    if (method === "util.rates") {
      return { result: JSON.stringify({ from: "USD", to: "EUR", rate: 0.92, source: "ecb" }) };
    }
    return { result: "{}" };
  };

  const adapter = boxModule.createBoxAdapter({
    async query(_text: string, ctx: unknown) {
      const c = ctx as {
        quicklinks: { list(): Promise<unknown[]> };
        timers: { start(ms: number, label?: string): Promise<string> };
        util: { rates(from: string, to: string): Promise<unknown> };
      };
      const ql = await c.quicklinks.list();
      const tid = await c.timers.start(60_000, "Tea");
      const rate = await c.util.rates("USD", "EUR");
      return [{ id: "m4", title: JSON.stringify({ ql, tid, rate }) }];
    },
  });

  await adapter.dispatch("start", "start", JSON.stringify({ settings: {} }));
  const out = JSON.parse(
    await adapter.dispatch("query", "12", JSON.stringify({ text: "" })),
  ) as { rows: Array<{ title: string }> };
  assert.deepEqual(calls, [
    { method: "quicklinks.list", params: "{}" },
    { method: "timers.start", params: JSON.stringify({ durationMs: 60_000, label: "Tea" }) },
    { method: "util.rates", params: JSON.stringify({ from: "USD", to: "EUR" }) },
  ]);
  assert.deepEqual(JSON.parse(out.rows[0]!.title), {
    ql: [{ id: 1, name: "Docs", urlTemplate: "https://example.com" }],
    tid: "42",
    rate: { from: "USD", to: "EUR", rate: 0.92, source: "ecb" },
  });
});

test("box adapter supports M5 multi-command queries, command RPCs, updateCommandMetadata, and launchCommand", async () => {
  mockHost.sleep = () => new Promise<void>(() => {});
  const calls: Array<{ method: string; params: string }> = [];
  mockHost.call = async (_reqId, method, params) => {
    calls.push({ method, params });
    return { result: "{}" };
  };

  const adapter = boxModule.createBoxAdapter({
    async query(_text: string, ctx: unknown) {
      const c = ctx as {
        command?: string;
        arguments?: readonly string[];
        updateCommandMetadata(o: { subtitle: string }): Promise<void>;
        launchCommand(o: { command: string; args?: readonly string[] }): Promise<void>;
      };
      await c.updateCommandMetadata({ subtitle: "Live" });
      await c.launchCommand({ command: "refresh", args: ["fast"] });
      return [{ id: "m5", title: JSON.stringify({ command: c.command, args: c.arguments }) }];
    },
    commands: {
      async refresh(args: readonly string[], ctx: unknown) {
        const c = ctx as { command?: string; trigger?: string };
        return { message: `${c.command}:${c.trigger}:${args.join(",")}` };
      },
    },
  });

  await adapter.dispatch("start", "start", JSON.stringify({ settings: {} }));
  const qOut = JSON.parse(
    await adapter.dispatch("query", "13", JSON.stringify({ text: "", command: "search", args: ["a", "b"] })),
  ) as { rows: Array<{ title: string }> };
  assert.deepEqual(JSON.parse(qOut.rows[0]!.title), { command: "search", args: ["a", "b"] });
  assert.deepEqual(calls, [
    { method: "command.updateMetadata", params: JSON.stringify({ subtitle: "Live", command: "search" }) },
    { method: "command.launch", params: JSON.stringify({ command: "refresh", args: ["fast"] }) },
  ]);

  const cmdOut = JSON.parse(
    await adapter.dispatch("command", "a1", JSON.stringify({ command: "refresh", args: ["fast"], trigger: "launch" })),
  ) as { message?: string };
  assert.equal(cmdOut.message, "refresh:launch:fast");
});
