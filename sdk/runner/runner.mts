// The Flash plugin runner. Flash starts `node <this file> <absolute main>` and speaks protocol v1
// with it over stdio: one JSON object per line. Plain erasable TypeScript, so Node runs it as is.
import { Console } from "node:console";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

type Id = number | string;
type Json = unknown;

interface Handlers {
  start?(settings: Json, ctx: Context): unknown;
  query?(text: string, ctx: Context): unknown;
  action?(row: { id: string; view?: string }, act: { id: string; data?: Json }, ctx: Context): unknown;
  command?(id: string, args: readonly string[], ctx: Context): unknown;
  commands?: Record<string, (args: readonly string[], ctx: Context) => unknown>;
  submit?(page: { id: string }, values: { [key: string]: unknown }, ctx: Context): unknown;
  suggest?(page: { id: string }, field: { id: string }, text: string, ctx: Context): unknown;
  settingsChanged?(settings: Json): void;
  envChanged?(env: EnvSnapshot): void;
  menuBar?(ctx: MenuContext): unknown;
  menuAction?(act: { id: string; data?: Json }, ctx: MenuContext): unknown;
  shutdown?(): unknown;
}

interface EnvSnapshot {
  readonly theme: "dark" | "light";
  readonly locale: string;
  readonly timezone: string;
  readonly hourCycle: "12h" | "24h";
}

interface PluginInput {
  readonly source: "selection" | "clipboard";
  readonly text: string;
  readonly editable?: false;
}

interface MenuContext {
  readonly signal: AbortSignal;
  readonly dataDir: string;
  readonly reason: string;
  log(level: string, message: string): void;
  readonly storage: Context["storage"];
  readonly cache: Context["cache"];
  readonly files: Context["files"];
}

interface UploadPart {
  text?: string;
  file?: string;
  offset?: number;
  length?: number;
  encoding?: "raw" | "base64";
}

interface TransferInit {
  direction: "download" | "upload";
  bytes: number;
  maxMs: number;
}

interface TransferResult {
  status: number;
  bytes: number;
  firstByteMs: number;
  totalMs: number;
  stoppedAtMaxMs: boolean;
  serverTiming?: string;
}

interface Context {
  readonly signal: AbortSignal;
  readonly dataDir: string;
  readonly views: readonly string[];
  readonly actions: readonly string[];
  readonly os: "macos" | "windows";
  readonly env: EnvSnapshot;
  readonly input?: PluginInput;
  readonly command?: string;
  readonly arguments?: readonly string[];
  readonly trigger?: "user" | "interval" | "launch";
  readonly filter?: string;
  readonly cursor?: string;
  readonly view?: string;
  updateCommandMetadata(opts: { subtitle: string; command?: string }): Promise<void>;
  launchCommand(opts: { plugin?: string; command: string; args?: readonly string[]; text?: string }): Promise<void>;
  toast(opts: { id?: string; style?: string; title: string; message?: string; icon?: string }): void;
  hud(title: string, icon?: string): void;
  log(level: string, message: string): void;
  update(
    rows: unknown[],
    layout?: unknown,
    extras?: {
      filter?: unknown;
      emptyView?: unknown;
      pagination?: unknown;
      hero?: string;
      window?: unknown;
      filters?: unknown;
      backdrop?: unknown;
      progress?: unknown;
      multiline?: boolean;
    },
  ): void;
  readonly storage: {
    get(key: string): Promise<string | undefined>;
    set(key: string, value: string): Promise<void>;
    delete(key: string): Promise<void>;
    keys(): Promise<string[]>;
  };
  readonly cache: {
    get(key: string): Promise<string | undefined>;
    set(key: string, value: string): Promise<void>;
    delete(key: string): Promise<void>;
    clear(): Promise<void>;
  };
  readonly files: {
    read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array>;
    write(path: string, data: Uint8Array | string, opts?: { append?: boolean }): Promise<void>;
    delete(path: string): Promise<void>;
    list(dir?: string): Promise<unknown[]>;
    download(
      url: string,
      path: string,
      opts?: { method?: string; headers?: Record<string, string> },
    ): Promise<{ status: number; size: number }>;
    search(query?: string, opts?: { limit?: number }): Promise<unknown[]>;
    pick(opts?: {
      multiple?: boolean;
      directories?: boolean;
      extensions?: string[];
      prompt?: string;
    }): Promise<{ cancelled: boolean; files: unknown[] }>;
    trash(ref: string): Promise<void>;
  };
  readonly apps: { list(): Promise<unknown[]>; openWith(target: string, appId: string): Promise<void> };
  readonly clipboard: { history(query?: string, opts?: { limit?: number }): Promise<unknown[]> };
  readonly context: { frontApp(): Promise<unknown>; frontTab(): Promise<unknown>; fileSelection(): Promise<unknown[]>; clipboardImage(): Promise<unknown> };
  readonly browsers: { tabs(): Promise<unknown[]>; bookmarks(query?: string, opts?: { limit?: number }): Promise<unknown[]> };
  readonly windows: { list(): Promise<unknown[]>; place(id: string, placement: string): Promise<void>; focus(id: string): Promise<void> };
  readonly nowPlaying: { get(): Promise<unknown>; command(command: string): Promise<void> };
  readonly audio: { list(): Promise<unknown[]>; set(id: string, kind: "output" | "input"): Promise<void> };
  readonly notify: { send(title: string, body?: string): Promise<void> };
  readonly notes: { list(): Promise<unknown[]>; search(q?: string, o?: { limit?: number }): Promise<unknown[]>; save(p: Record<string, unknown>): Promise<unknown>; delete(id: string): Promise<void> };
  readonly tasks: { list(o?: { includeCompleted?: boolean }): Promise<unknown[]>; save(p: Record<string, unknown>): Promise<unknown>; toggle(id: string): Promise<boolean>; delete(id: string): Promise<void> };
  readonly quicklinks: { list(): Promise<unknown[]>; add(name: string, urlTemplate: string): Promise<number>; update(id: number, name: string, urlTemplate: string): Promise<void>; remove(id: number): Promise<void> };
  readonly snippets: { list(): Promise<unknown[]>; add(name: string, keyword: string, text: string): Promise<number> };
  readonly timers: { list(): Promise<unknown[]>; start(durationMs: number, label?: string): Promise<string>; edit(id: string, action: string): Promise<void> };
  readonly calendar: { list(): Promise<unknown[]>; events(o?: { fromMs?: number; toMs?: number }): Promise<unknown[]>; create(p: Record<string, unknown>): Promise<void> };
  readonly reminders: { list(o?: { includeCompleted?: boolean }): Promise<unknown[]>; create(p: Record<string, unknown>): Promise<string> };
  readonly contacts: { search(q?: string, o?: { limit?: number }): Promise<unknown[]> };
  readonly projects: { list(q?: string, o?: { limit?: number }): Promise<unknown[]> };
  readonly gitRepos: { list(q?: string, o?: { limit?: number }): Promise<unknown[]> };
  readonly util: { qr(text: string): Promise<unknown>; rates(from: string, to: string): Promise<unknown>; calc(expr: string): Promise<unknown>; translate(text: string, to: string, from?: string): Promise<unknown>; define(word: string): Promise<unknown> };
  readonly auth: {
    token(opts?: { refresh?: boolean }): Promise<{
      accessToken: string;
      expiresAt?: number;
      scopes: string[];
    }>;
  };
  upload(
    url: string,
    init: { method?: string; headers?: Record<string, string>; parts: UploadPart[] },
  ): Promise<Response>;
  transfer(url: string, init: TransferInit): Promise<TransferResult>;
}

interface Incoming {
  id?: Id;
  method?: string;
  params?: { [key: string]: unknown };
  result?: unknown;
  error?: { code: number; message: string };
}

const CANCELLED = -32800;
const INTERNAL = -32603;
const METHOD_NOT_FOUND = -32601;
const MESSAGE_LIMIT = 1024;

// Only the runner may write protocol lines, so a plugin's output can never corrupt the stream:
// console and any direct stdout write go to stderr, which Flash reads as the plugin's log.
const stdout = process.stdout;
const protocolWrite = stdout.write.bind(stdout);
globalThis.console = new Console({ stdout: process.stderr, stderr: process.stderr }) as unknown as typeof globalThis.console;
(stdout as { write: typeof stdout.write }).write = process.stderr.write.bind(process.stderr);

process.on("uncaughtException", (error) => {
  console.error(error);
  process.exitCode = 1;
});
process.on("unhandledRejection", (error) => {
  console.error(error);
  process.exitCode = 1;
});

const main = process.argv[2];
let plugin: Handlers | undefined;
let dataDir = "";
let loadingMs = 50;
let advertisedViews: readonly string[] = [];
let advertisedActions: readonly string[] = [];
let currentOs: "macos" | "windows" = "macos";
let currentEnv: EnvSnapshot = { theme: "dark", locale: "en-US", timezone: "UTC", hourCycle: "24h" };
let currentInput: PluginInput | undefined;
let stopping = false;
const startAbort = new AbortController();
const controllers = new Map<Id, AbortController>();
let nextCapId = 1;
const pendingCaps = new Map<string, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();

const utf8Enc = new TextEncoder();
const utf8Dec = new TextDecoder();

function encodeBase64(bytes: Uint8Array): string {
  const table = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const a = bytes[i] ?? 0;
    const b = i + 1 < bytes.length ? (bytes[i + 1] ?? 0) : 0;
    const c = i + 2 < bytes.length ? (bytes[i + 2] ?? 0) : 0;
    const n = (a << 16) | (b << 8) | c;
    out += table[(n >> 18) & 63];
    out += table[(n >> 12) & 63];
    out += i + 1 < bytes.length ? table[(n >> 6) & 63] : "=";
    out += i + 2 < bytes.length ? table[n & 63] : "=";
  }
  return out;
}

function decodeBase64(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

const ERROR_NAMES: { [code: number]: string } = {
  [-32800]: "CANCELLED",
  [-32603]: "INTERNAL",
  [-32602]: "INVALID_PARAMS",
  [-32601]: "METHOD_NOT_FOUND",
  [-32001]: "DENIED",
  [-32002]: "QUOTA",
  [-32003]: "NETWORK",
  [-32004]: "BUSY",
  [-32005]: "STALE_CODE",
  [-32006]: "NOT_FOUND",
  [-32007]: "SIGN_IN_REQUIRED",
};

class CapabilityError extends Error {
  readonly code: string;
  readonly numericCode: number;

  constructor(numericCode: number, message: string) {
    super(message);
    this.name =
      numericCode === CANCELLED
        ? "AbortError"
        : numericCode === -32007
          ? "SignInRequiredError"
          : "CapabilityError";
    this.numericCode = numericCode;
    this.code = ERROR_NAMES[numericCode] ?? "INTERNAL";
  }
}

const DOWNLOAD_CHUNK_BYTES = 256 * 1024;
const DOWNLOAD_MAX_BYTES = 16 * 1024 * 1024;

function capCall(method: string, params: object, signal: AbortSignal): Promise<unknown> {
  if (signal.aborted) {
    return Promise.reject(new CapabilityError(CANCELLED, "aborted"));
  }
  const id = `c${nextCapId++}`;
  return new Promise((resolve, reject) => {
    const onAbort = (): void => {
      pendingCaps.delete(id);
      send({ jsonrpc: "2.0", method: "cancel", params: { id } });
      reject(new CapabilityError(CANCELLED, "aborted"));
    };
    signal.addEventListener("abort", onAbort, { once: true });
    pendingCaps.set(id, {
      resolve: (v) => {
        signal.removeEventListener("abort", onAbort);
        resolve(v);
      },
      reject: (e) => {
        signal.removeEventListener("abort", onAbort);
        reject(e);
      },
    });
    send({ jsonrpc: "2.0", id, method, params });
  });
}

function send(message: object): void {
  let line: string | undefined;
  try {
    line = JSON.stringify(message);
  } catch (error) {
    const id = (message as { id?: Id }).id;
    if (id === undefined) {
      console.error("a notification could not be written", error);
      return;
    }
    line = JSON.stringify(errorOf(id, INTERNAL, `the reply cannot be written as JSON: ${messageOf(error)}`));
  }
  if (line !== undefined) {
    protocolWrite(line.toWellFormed() + "\n");
  }
}

function errorOf(id: Id, code: number, message: string): object {
  return { jsonrpc: "2.0", id, error: { code, message: cutUtf8(message.toWellFormed(), MESSAGE_LIMIT) } };
}

// At most `max` UTF-8 bytes, cut between code points: a lone surrogate would make Flash refuse the
// whole line.
function cutUtf8(text: string, max: number): string {
  let bytes = 0;
  let end = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0) ?? 0;
    const size = code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
    if (bytes + size > max) {
      break;
    }
    bytes += size;
    end += ch.length;
  }
  return text.slice(0, end);
}

function parseEnv(raw: unknown): EnvSnapshot {
  const o = raw !== null && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  return {
    theme: o.theme === "light" ? "light" : "dark",
    locale: typeof o.locale === "string" && o.locale.length > 0 ? o.locale : "en-US",
    timezone: typeof o.timezone === "string" && o.timezone.length > 0 ? o.timezone : "UTC",
    hourCycle: o.hourCycle === "12h" ? "12h" : "24h",
  };
}

interface CmdMeta {
  command?: string;
  args?: readonly string[];
  trigger?: "user" | "interval" | "launch";
  filter?: string;
  cursor?: string;
  view?: string;
}

function context(signal: AbortSignal, queryId?: Id, cmdMeta?: CmdMeta): Context {
  const callObj = (m: string, p: Record<string, unknown>) =>
    capCall(m, p, signal) as Promise<Record<string, unknown>>;
  const ctx: Context = {
    signal,
    dataDir,
    views: advertisedViews,
    actions: advertisedActions,
    os: currentOs,
    get env(): EnvSnapshot {
      return { ...currentEnv };
    },
    ...(currentInput !== undefined ? { input: currentInput } : {}),
    ...(cmdMeta?.command !== undefined ? { command: cmdMeta.command } : {}),
    ...(cmdMeta?.args !== undefined ? { arguments: cmdMeta.args } : {}),
    ...(cmdMeta?.trigger !== undefined ? { trigger: cmdMeta.trigger } : {}),
    ...(cmdMeta?.filter !== undefined ? { filter: cmdMeta.filter } : {}),
    ...(cmdMeta?.cursor !== undefined ? { cursor: cmdMeta.cursor } : {}),
    ...(cmdMeta?.view !== undefined ? { view: cmdMeta.view } : {}),
    updateCommandMetadata: (opts) =>
      callObj("command.updateMetadata", {
        subtitle: String(opts.subtitle ?? ""),
        ...((opts.command ?? cmdMeta?.command) !== undefined ? { command: opts.command ?? cmdMeta?.command } : {}),
      }).then(() => undefined),
    launchCommand: (opts) =>
      callObj("command.launch", {
        ...(opts.plugin !== undefined ? { plugin: opts.plugin } : {}),
        command: opts.command,
        ...(opts.args !== undefined ? { args: [...opts.args] } : {}),
        ...(opts.text !== undefined ? { text: opts.text } : {}),
      }).then(() => undefined),
    toast(opts): void {
      if (signal.aborted) return;
      const params: Record<string, unknown> = { title: textOf(opts.title) };
      if (opts.id !== undefined) params.id = textOf(opts.id);
      if (opts.style !== undefined) params.style = textOf(opts.style);
      if (opts.message !== undefined) params.message = textOf(opts.message);
      if (opts.icon !== undefined) params.icon = textOf(opts.icon);
      send({ jsonrpc: "2.0", method: "toast", params });
    },
    hud(title: string, icon?: string): void {
      if (signal.aborted) return;
      const params: Record<string, unknown> = { title: textOf(title) };
      if (icon !== undefined) params.icon = textOf(icon);
      send({ jsonrpc: "2.0", method: "hud", params });
    },
    log(level: string, message: string): void {
      send({ jsonrpc: "2.0", method: "log", params: { level, message: textOf(message) } });
    },
    update(
      rows: unknown[],
      layout?: unknown,
      extras?: {
        filter?: unknown;
        emptyView?: unknown;
        pagination?: unknown;
        hero?: string;
        window?: unknown;
        filters?: unknown;
        backdrop?: unknown;
        progress?: unknown;
        multiline?: boolean;
      },
    ): void {
      if (queryId !== undefined && !signal.aborted) {
        const params: Record<string, unknown> = { id: queryId, rows };
        if (layout !== undefined) params.layout = layout;
        if (extras?.filter !== undefined) params.filter = extras.filter;
        if (extras?.emptyView !== undefined) params.emptyView = extras.emptyView;
        if (extras?.pagination !== undefined) params.pagination = extras.pagination;
        if (extras?.hero !== undefined) params.hero = extras.hero;
        if (extras?.window !== undefined) params.window = extras.window;
        if (extras?.filters !== undefined) params.filters = extras.filters;
        if (extras?.backdrop !== undefined) params.backdrop = extras.backdrop;
        if (extras?.progress !== undefined) params.progress = extras.progress;
        if (extras?.multiline !== undefined) params.multiline = extras.multiline;
        send({ jsonrpc: "2.0", method: "update", params });
      }
    },
    storage: {
      async get(key: string): Promise<string | undefined> {
        const res = (await capCall("storage.get", { key }, signal)) as { value?: unknown };
        return typeof res.value === "string" ? res.value : undefined;
      },
      async set(key: string, value: string): Promise<void> {
        await capCall("storage.set", { key, value }, signal);
      },
      async delete(key: string): Promise<void> {
        await capCall("storage.delete", { key }, signal);
      },
      async keys(): Promise<string[]> {
        const res = (await capCall("storage.keys", {}, signal)) as { keys?: string[] };
        return res.keys ?? [];
      },
    },
    cache: {
      async get(key: string): Promise<string | undefined> {
        const res = (await capCall("cache.get", { key }, signal)) as { value?: unknown };
        return typeof res.value === "string" ? res.value : undefined;
      },
      async set(key: string, value: string): Promise<void> {
        await capCall("cache.set", { key, value }, signal);
      },
      async delete(key: string): Promise<void> {
        await capCall("cache.delete", { key }, signal);
      },
      async clear(): Promise<void> {
        await capCall("cache.clear", {}, signal);
      },
    },
    files: {
      async read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array> {
        const params: Record<string, unknown> = { path };
        if (opts?.offset !== undefined) {
          params.offset = opts.offset;
        }
        if (opts?.length !== undefined) {
          params.length = opts.length;
        }
        const res = (await capCall("files.read", params, signal)) as { body?: string };
        return res.body ? decodeBase64(res.body) : new Uint8Array(0);
      },
      async write(
        path: string,
        data: Uint8Array | string,
        opts?: { append?: boolean },
      ): Promise<void> {
        const bytes = typeof data === "string" ? utf8Enc.encode(data) : data;
        const body = encodeBase64(bytes);
        await capCall("files.write", { path, body, append: Boolean(opts?.append) }, signal);
      },
      async delete(path: string): Promise<void> {
        await capCall("files.delete", { path }, signal);
      },
      async list(dir?: string): Promise<unknown[]> {
        const params: Record<string, unknown> = {};
        if (dir !== undefined) {
          params.dir = dir;
        }
        const res = (await capCall("files.list", params, signal)) as { entries?: unknown[] };
        return res.entries ?? [];
      },
      async download(
        url: string,
        path: string,
        opts?: { method?: string; headers?: Record<string, string> },
      ): Promise<{ status: number; size: number }> {
        const resp = await fetch(url, {
          method: (opts?.method ?? "GET").toUpperCase(),
          headers: opts?.headers,
          signal,
        });
        const buf = new Uint8Array(await resp.arrayBuffer());
        if (buf.byteLength > DOWNLOAD_MAX_BYTES) {
          throw new CapabilityError(-32002, "download exceeds 16 MiB limit");
        }
        if (buf.byteLength === 0) {
          await capCall("files.write", { path, body: "", append: false }, signal);
        } else {
          for (let off = 0; off < buf.byteLength; off += DOWNLOAD_CHUNK_BYTES) {
            const chunk = buf.subarray(off, Math.min(off + DOWNLOAD_CHUNK_BYTES, buf.byteLength));
            await capCall(
              "files.write",
              { path, body: encodeBase64(chunk), append: off > 0 },
              signal,
            );
          }
        }
        return { status: resp.status, size: buf.byteLength };
      },
      search: (q = "", opts) =>
        callObj("files.search", { query: q, ...(opts?.limit !== undefined ? { limit: opts.limit } : {}) }).then(
          (r) => (Array.isArray(r.files) ? r.files : []),
        ),
      pick: (opts) =>
        callObj("files.pick", opts ?? {}).then((r) => ({
          cancelled: Boolean(r.cancelled),
          files: Array.isArray(r.files) ? r.files : [],
        })),
      trash: (ref) => callObj("files.trash", { ref }).then(() => undefined),
    },
    apps: { list: () => callObj("apps.list", {}).then((r) => (Array.isArray(r.apps) ? r.apps : [])), openWith: (target, appId) => callObj("apps.openWith", { target, appId }).then(() => undefined) },
    clipboard: { history: (q = "", o) => callObj("clipboard.history", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.items) ? r.items : [])) },
    context: { frontApp: () => callObj("context.frontApp", {}).then((r) => r.app ?? null), frontTab: () => callObj("context.frontTab", {}).then((r) => r.tab ?? null), fileSelection: () => callObj("context.fileSelection", {}).then((r) => (Array.isArray(r.files) ? r.files : [])), clipboardImage: () => callObj("context.clipboardImage", {}).then((r) => r.image ?? null) },
    browsers: { tabs: () => callObj("browsers.tabs", {}).then((r) => (Array.isArray(r.tabs) ? r.tabs : [])), bookmarks: (q = "", o) => callObj("browsers.bookmarks", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.bookmarks) ? r.bookmarks : [])) },
    windows: { list: () => callObj("windows.list", {}).then((r) => (Array.isArray(r.windows) ? r.windows : [])), place: (id, placement) => callObj("windows.place", { id, placement }).then(() => undefined), focus: (id) => callObj("windows.focus", { id }).then(() => undefined) },
    nowPlaying: { get: () => callObj("nowPlaying.get", {}).then((r) => r.playing ?? null), command: (command) => callObj("nowPlaying.command", { command }).then(() => undefined) },
    audio: { list: () => callObj("audio.list", {}).then((r) => (Array.isArray(r.devices) ? r.devices : [])), set: (id, kind) => callObj("audio.set", { id, kind }).then(() => undefined) },
    notify: { send: (title, body = "") => callObj("notify.send", { title, body }).then(() => undefined) },
    notes: { list: () => callObj("notes.list", {}).then((r) => (Array.isArray(r.notes) ? r.notes : [])), search: (q = "", o) => callObj("notes.search", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.notes) ? r.notes : [])), save: (p) => callObj("notes.save", p).then((r) => r.note), delete: (id) => callObj("notes.delete", { id }).then(() => undefined) },
    tasks: { list: (o) => callObj("tasks.list", { includeCompleted: Boolean(o?.includeCompleted) }).then((r) => (Array.isArray(r.tasks) ? r.tasks : [])), save: (p) => callObj("tasks.save", p).then((r) => r.task), toggle: (id) => callObj("tasks.toggle", { id }).then((r) => Boolean(r.completed)), delete: (id) => callObj("tasks.delete", { id }).then(() => undefined) },
    quicklinks: { list: () => callObj("quicklinks.list", {}).then((r) => (Array.isArray(r.quicklinks) ? r.quicklinks : [])), add: (name, urlTemplate) => callObj("quicklinks.add", { name, urlTemplate }).then((r) => Number(r.id ?? 0)), update: (id, name, urlTemplate) => callObj("quicklinks.update", { id, name, urlTemplate }).then(() => undefined), remove: (id) => callObj("quicklinks.remove", { id }).then(() => undefined) },
    snippets: { list: () => callObj("snippets.list", {}).then((r) => (Array.isArray(r.snippets) ? r.snippets : [])), add: (name, keyword, text) => callObj("snippets.add", { name, keyword, text }).then((r) => Number(r.id ?? 0)) },
    timers: { list: () => callObj("timers.list", {}).then((r) => (Array.isArray(r.timers) ? r.timers : [])), start: (durationMs, label = "") => callObj("timers.start", { durationMs, label }).then((r) => String(r.id ?? "")), edit: (id, action) => callObj("timers.edit", { id, action }).then(() => undefined) },
    calendar: { list: () => callObj("calendar.list", {}).then((r) => (Array.isArray(r.calendars) ? r.calendars : [])), events: (o) => callObj("calendar.events", o ?? {}).then((r) => (Array.isArray(r.events) ? r.events : [])), create: (p) => callObj("calendar.create", p).then(() => undefined) },
    reminders: { list: (o) => callObj("reminders.list", { includeCompleted: Boolean(o?.includeCompleted) }).then((r) => (Array.isArray(r.reminders) ? r.reminders : [])), create: (p) => callObj("reminders.create", p).then((r) => String(r.id ?? "")) },
    contacts: { search: (q = "", o) => callObj("contacts.search", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.contacts) ? r.contacts : [])) },
    projects: { list: (q = "", o) => callObj("projects.list", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.projects) ? r.projects : [])) },
    gitRepos: { list: (q = "", o) => callObj("gitRepos.list", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }).then((r) => (Array.isArray(r.repos) ? r.repos : [])) },
    util: { qr: (text) => callObj("util.qr", { text }), rates: (from, to) => callObj("util.rates", { from, to }), calc: (expr) => callObj("util.calc", { expr }), translate: (text, to, from) => callObj("util.translate", { text, to, ...(from !== undefined ? { from } : {}) }), define: (word) => callObj("util.define", { word }) },
    auth: {
      async token(
        opts?: { refresh?: boolean },
      ): Promise<{ accessToken: string; expiresAt?: number; scopes: string[] }> {
        const params: Record<string, unknown> = {};
        if (opts?.refresh !== undefined) {
          params.refresh = Boolean(opts.refresh);
        }
        const res = (await capCall("auth.token", params, signal)) as {
          accessToken?: string;
          expiresAt?: number;
          scopes?: string[];
        };
        return {
          accessToken: String(res.accessToken ?? ""),
          ...(res.expiresAt !== undefined ? { expiresAt: Number(res.expiresAt) } : {}),
          scopes: Array.isArray(res.scopes) ? res.scopes.map(String) : [],
        };
      },
    },
    async upload(
      url: string,
      init: { method?: string; headers?: Record<string, string>; parts: UploadPart[] },
    ): Promise<Response> {
      const readChunk = async (
        path: string,
        offset: number,
        length: number,
      ): Promise<Uint8Array> => {
        const res = (await capCall("files.read", { path, offset, length }, signal)) as {
          body?: string;
        };
        return res.body ? decodeBase64(res.body) : new Uint8Array(0);
      };
      const stream = new ReadableStream<Uint8Array>({
        async start(ctrl) {
          try {
            // Multiple of 3 bytes so base64 chunks never produce mid-stream `=` padding.
            const CHUNK = 3 * 1024 * 1024;
            for (const part of init.parts) {
              if (part.text !== undefined) {
                ctrl.enqueue(utf8Enc.encode(part.text));
              } else if (part.file !== undefined) {
                const startOff = part.offset ?? 0;
                const encodeB64 = part.encoding === "base64";
                if (part.length !== undefined) {
                  let remaining = part.length;
                  let cur = startOff;
                  while (remaining > 0) {
                    const take = Math.min(remaining, CHUNK);
                    const chunk = await readChunk(part.file, cur, take);
                    ctrl.enqueue(encodeB64 ? utf8Enc.encode(encodeBase64(chunk)) : chunk);
                    cur += chunk.byteLength;
                    remaining -= chunk.byteLength;
                    if (chunk.byteLength === 0) break;
                  }
                } else {
                  let cur = startOff;
                  while (true) {
                    const chunk = await readChunk(part.file, cur, CHUNK);
                    if (chunk.byteLength > 0) {
                      ctrl.enqueue(encodeB64 ? utf8Enc.encode(encodeBase64(chunk)) : chunk);
                      cur += chunk.byteLength;
                    }
                    if (chunk.byteLength < CHUNK) break;
                  }
                }
              }
            }
            ctrl.close();
          } catch (err) {
            ctrl.error(err);
          }
        },
      });
      return fetch(url, {
        method: (init.method ?? "POST").toUpperCase(),
        headers: init.headers,
        body: stream,
        duplex: "half",
        signal,
      } as RequestInit);
    },
    async transfer(url: string, init: TransferInit): Promise<TransferResult> {
      const res = (await capCall(
        "net.transfer",
        {
          url: String(url),
          direction: init.direction,
          bytes: init.bytes,
          maxMs: init.maxMs,
        },
        signal,
      )) as {
        status?: number;
        bytes?: number;
        firstByteMs?: number;
        totalMs?: number;
        stoppedAtMaxMs?: boolean;
        serverTiming?: string;
      };
      return {
        status: Number(res.status ?? 0),
        bytes: Number(res.bytes ?? 0),
        firstByteMs: Number(res.firstByteMs ?? 0),
        totalMs: Number(res.totalMs ?? 0),
        stoppedAtMaxMs: Boolean(res.stoppedAtMaxMs),
        ...(typeof res.serverTiming === "string" ? { serverTiming: res.serverTiming } : {}),
      };
    },
  };
  return ctx;
}

function menuContext(signal: AbortSignal, reason: string): MenuContext {
  const base = context(signal);
  return {
    signal: base.signal,
    dataDir: base.dataDir,
    reason,
    log: base.log,
    storage: base.storage,
    cache: base.cache,
    files: base.files,
  };
}

async function start(id: Id, params: { [key: string]: unknown }): Promise<void> {
  dataDir = String(params.dataDir ?? "");
  const ms = Number(params.loadingMs);
  loadingMs = Number.isFinite(ms) && ms >= 1 ? ms : 50;
  advertisedViews = Array.isArray(params.views) ? params.views.map(String) : [];
  advertisedActions = Array.isArray(params.actions) ? params.actions.map(String) : [];
  currentOs = params.os === "windows" ? "windows" : "macos";
  if (params.env !== undefined) {
    currentEnv = parseEnv(params.env);
  }
  try {
    if (main === undefined) {
      throw new Error("the runner was started without a main file");
    }
    const module = (await import(pathToFileURL(main).href)) as { default?: Partial<Handlers> };
    const handlers = module.default;
    if (
      handlers === undefined ||
      (typeof handlers.query !== "function" &&
        typeof handlers.command !== "function" &&
        handlers.commands === undefined)
    ) {
      throw new Error("the main file's default export has no query or command handler");
    }
    plugin = handlers as Handlers;
    await plugin.start?.(params.settings ?? {}, context(startAbort.signal));
    const result =
      typeof plugin.settingsChanged === "function" ? { handlesSettingsChanged: true } : {};
    send({ jsonrpc: "2.0", id, result });
  } catch (error) {
    send(errorOf(id, INTERNAL, messageOf(error)));
  }
}

// Total: a thrown value whose own conversion throws still yields text, so the request still gets
// its one response.
function messageOf(error: unknown): string {
  try {
    return textOf(error instanceof Error ? error.message : error);
  } catch {
    return "the handler threw a value that cannot be shown";
  }
}

function textOf(value: unknown): string {
  return String(value).toWellFormed();
}

async function query(id: Id, params: { [key: string]: unknown }): Promise<void> {
  const controller = new AbortController();
  controllers.set(id, controller);
  // A handler stuck in a CPU loop blocks this timer too, so only a live plugin earns the longer cap.
  const loading = setTimeout(() => {
    send({ jsonrpc: "2.0", method: "loading", params: { id } });
  }, loadingMs);
  try {
    if (plugin?.query === undefined) {
      throw new Error("query before start");
    }
    const cmdMeta: CmdMeta = {
      ...(typeof params.command === "string" && params.command.length > 0 ? { command: params.command } : {}),
      ...(Array.isArray(params.args) ? { args: params.args.map(String) } : {}),
      ...(typeof params.filter === "string" && params.filter.length > 0 ? { filter: params.filter } : {}),
      ...(typeof params.cursor === "string" && params.cursor.length > 0 ? { cursor: params.cursor } : {}),
      ...(typeof params.view === "string" && params.view.length > 0 ? { view: params.view } : {}),
    };
    const answer = await plugin.query(String(params.text ?? ""), context(controller.signal, id, cmdMeta));
    if (Array.isArray(answer)) {
      send({ jsonrpc: "2.0", id, result: { rows: answer } });
    } else if (
      answer !== null &&
      typeof answer === "object" &&
      Array.isArray((answer as { rows?: unknown }).rows)
    ) {
      const obj = answer as {
        rows: unknown[];
        layout?: unknown;
        filter?: unknown;
        emptyView?: unknown;
        pagination?: unknown;
        hero?: unknown;
        window?: unknown;
        filters?: unknown;
        backdrop?: unknown;
        progress?: unknown;
        multiline?: unknown;
      };
      const result: Record<string, unknown> = { rows: obj.rows };
      if (obj.layout !== undefined) result.layout = obj.layout;
      if (obj.filter !== undefined) result.filter = obj.filter;
      if (obj.emptyView !== undefined) result.emptyView = obj.emptyView;
      if (obj.pagination !== undefined) result.pagination = obj.pagination;
      if (obj.hero !== undefined) result.hero = obj.hero;
      if (obj.window !== undefined) result.window = obj.window;
      if (obj.filters !== undefined) result.filters = obj.filters;
      if (obj.backdrop !== undefined) result.backdrop = obj.backdrop;
      if (obj.progress !== undefined) result.progress = obj.progress;
      if (obj.multiline !== undefined) result.multiline = obj.multiline;
      send({ jsonrpc: "2.0", id, result });
    } else if (answer === undefined || answer === null) {
      send({ jsonrpc: "2.0", id, result: { rows: [] } });
    } else {
      throw new Error("query returned neither an array nor { rows }");
    }
  } catch (error) {
    send(
      controller.signal.aborted
        ? errorOf(id, CANCELLED, "cancelled")
        : errorOf(id, INTERNAL, messageOf(error)),
    );
  } finally {
    clearTimeout(loading);
    controllers.delete(id);
  }
}

async function action(id: Id, params: { [key: string]: unknown }): Promise<void> {
  const isMenu = params.origin === "menu";
  const currentPlugin = plugin;
  if (
    currentPlugin === undefined ||
    (isMenu ? currentPlugin.menuAction === undefined : currentPlugin.action === undefined)
  ) {
    send(
      errorOf(
        id,
        METHOD_NOT_FOUND,
        isMenu ? "the plugin has no menuAction handler" : "the plugin has no action handler",
      ),
    );
    return;
  }
  const controller = new AbortController();
  controllers.set(id, controller);
  try {
    const act: { id: string; data?: Json } = { id: String(params.action ?? "") };
    if (params.data !== undefined) {
      act.data = params.data;
    }
    let answer: { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown } | undefined;
    if (isMenu) {
      answer = (await currentPlugin.menuAction!(act, menuContext(controller.signal, "action"))) as
        | { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown }
        | undefined;
    } else {
      const rowArg: { id: string; view?: string } = { id: String(params.row ?? "") };
      if (typeof params.view === "string" && params.view.length > 0) {
        rowArg.view = params.view;
      }
      const cmdMeta: CmdMeta =
        typeof params.command === "string" && params.command.length > 0 ? { command: params.command } : {};
      answer = (await currentPlugin.action!(rowArg, act, context(controller.signal, undefined, cmdMeta))) as
        | { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown }
        | undefined;
    }
    const result: { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown } = {};
    if (answer?.then !== undefined) {
      result.then = answer.then;
    }
    if (answer?.refresh !== undefined) {
      result.refresh = answer.refresh;
    }
    if (typeof answer?.message === "string" && answer.message.length > 0) {
      result.message = answer.message;
    }
    if (typeof answer?.hud === "string" && answer.hud.length > 0) {
      result.hud = answer.hud;
    }
    send({ jsonrpc: "2.0", id, result });
  } catch (error) {
    send(
      controller.signal.aborted
        ? errorOf(id, CANCELLED, "cancelled")
        : errorOf(id, INTERNAL, messageOf(error)),
    );
  } finally {
    controllers.delete(id);
  }
}

async function runCommand(id: Id, params: { [key: string]: unknown }): Promise<void> {
  const cmdId = String(params.command ?? "");
  const named = plugin?.commands?.[cmdId];
  const fallback = plugin?.command;
  if (typeof named !== "function" && typeof fallback !== "function") {
    send(errorOf(id, METHOD_NOT_FOUND, "the plugin has no command handler"));
    return;
  }
  const controller = new AbortController();
  controllers.set(id, controller);
  try {
    const args = Array.isArray(params.args) ? params.args.map(String) : [];
    const trigger =
      params.trigger === "interval" || params.trigger === "launch" ? params.trigger : "user";
    const ctx = context(controller.signal, undefined, { command: cmdId, args, trigger });
    const answer = (await (typeof named === "function" ? named(args, ctx) : fallback!(cmdId, args, ctx))) as
      | { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown }
      | undefined;
    const result: { then?: unknown; refresh?: unknown; message?: unknown; hud?: unknown } = {};
    if (answer?.then !== undefined) result.then = answer.then;
    if (answer?.refresh !== undefined) result.refresh = answer.refresh;
    if (typeof answer?.message === "string" && answer.message.length > 0) result.message = answer.message;
    if (typeof answer?.hud === "string" && answer.hud.length > 0) result.hud = answer.hud;
    send({ jsonrpc: "2.0", id, result });
  } catch (error) {
    send(controller.signal.aborted ? errorOf(id, CANCELLED, "cancelled") : errorOf(id, INTERNAL, messageOf(error)));
  } finally {
    controllers.delete(id);
  }
}

async function menuBar(id: Id, params: { [key: string]: unknown }): Promise<void> {
  if (plugin?.menuBar === undefined) {
    send(errorOf(id, METHOD_NOT_FOUND, "the plugin has no menuBar handler"));
    return;
  }
  const controller = new AbortController();
  controllers.set(id, controller);
  const loading = setTimeout(() => {
    send({ jsonrpc: "2.0", method: "loading", params: { id } });
  }, loadingMs);
  try {
    const reason = typeof params.reason === "string" ? params.reason : "open";
    const answer = await plugin.menuBar(menuContext(controller.signal, reason));
    const result =
      answer !== null && typeof answer === "object" ? answer : {};
    send({ jsonrpc: "2.0", id, result });
  } catch (error) {
    send(
      controller.signal.aborted
        ? errorOf(id, CANCELLED, "cancelled")
        : errorOf(id, INTERNAL, messageOf(error)),
    );
  } finally {
    clearTimeout(loading);
    controllers.delete(id);
  }
}

async function submit(id: Id, params: { [key: string]: unknown }): Promise<void> {
  if (plugin?.submit === undefined) {
    send(errorOf(id, METHOD_NOT_FOUND, "the plugin has no submit handler"));
    return;
  }
  const controller = new AbortController();
  controllers.set(id, controller);
  try {
    const values =
      params.values !== null && typeof params.values === "object"
        ? (params.values as { [key: string]: unknown })
        : {};
    const answer = (await plugin.submit(
      { id: String(params.view ?? "") },
      values,
      context(controller.signal),
    )) as { then?: unknown; message?: unknown; errors?: unknown; hud?: unknown } | undefined;
    const result: { then?: unknown; message?: unknown; errors?: unknown; hud?: unknown } = {};
    if (answer?.then !== undefined) {
      result.then = answer.then;
    }
    if (typeof answer?.message === "string" && answer.message.length > 0) {
      result.message = answer.message;
    }
    if (typeof answer?.hud === "string" && answer.hud.length > 0) {
      result.hud = answer.hud;
    }
    if (answer?.errors !== undefined) {
      result.errors = answer.errors;
    }
    send({ jsonrpc: "2.0", id, result });
  } catch (error) {
    send(
      controller.signal.aborted
        ? errorOf(id, CANCELLED, "cancelled")
        : errorOf(id, INTERNAL, messageOf(error)),
    );
  } finally {
    controllers.delete(id);
  }
}

async function suggest(id: Id, params: { [key: string]: unknown }): Promise<void> {
  if (plugin?.suggest === undefined) {
    send(errorOf(id, METHOD_NOT_FOUND, "the plugin has no suggest handler"));
    return;
  }
  const controller = new AbortController();
  controllers.set(id, controller);
  try {
    const items =
      (await plugin.suggest(
        { id: String(params.view ?? "") },
        { id: String(params.field ?? "") },
        String(params.text ?? ""),
        context(controller.signal),
      )) ?? [];
    send({ jsonrpc: "2.0", id, result: { items: Array.isArray(items) ? items : [] } });
  } catch (error) {
    send(
      controller.signal.aborted
        ? errorOf(id, CANCELLED, "cancelled")
        : errorOf(id, INTERNAL, messageOf(error)),
    );
  } finally {
    controllers.delete(id);
  }
}

// After shutdown nothing is left to send, and an open handle in the plugin (a timer, a socket)
// would otherwise keep the process alive until Flash's kill, so every stop would wait out the grace.
async function stop(lines: { close(): void }): Promise<void> {
  if (stopping) {
    return;
  }
  stopping = true;
  startAbort.abort();
  for (const controller of controllers.values()) {
    controller.abort();
  }
  try {
    await plugin?.shutdown?.();
  } catch (error) {
    console.error(error);
  }
  lines.close();
  // Pipe writes are asynchronous on POSIX; the empty write's callback runs once every earlier
  // protocol line has been handed to the pipe.
  protocolWrite("", () => process.exit(0));
}

const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });

lines.on("line", (line) => {
  if (line.trim() === "") {
    return;
  }
  let message: Incoming;
  try {
    message = JSON.parse(line) as Incoming;
  } catch {
    console.error("the runner got a line that is not JSON");
    return;
  }
  if (message.method === undefined && typeof message.id === "string") {
    const pending = pendingCaps.get(message.id);
    if (pending !== undefined) {
      pendingCaps.delete(message.id);
      if (message.error !== undefined) {
        pending.reject(new CapabilityError(message.error.code, message.error.message));
      } else {
        pending.resolve(message.result);
      }
    }
    return;
  }
  const params = message.params ?? {};
  switch (message.method) {
    case "start":
      void start(message.id ?? "start", params);
      break;
    case "query":
      if (message.id !== undefined) {
        void query(message.id, params);
      }
      break;
    case "action":
      if (message.id !== undefined) {
        void action(message.id, params);
      }
      break;
    case "command":
      if (message.id !== undefined) {
        void runCommand(message.id, params);
      }
      break;
    case "submit":
      if (message.id !== undefined) {
        void submit(message.id, params);
      }
      break;
    case "suggest":
      if (message.id !== undefined) {
        void suggest(message.id, params);
      }
      break;
    case "menuBar":
      if (message.id !== undefined) {
        void menuBar(message.id, params);
      }
      break;
    case "input":
      if (
        (params.source === "selection" || params.source === "clipboard") &&
        typeof params.text === "string"
      ) {
        currentInput =
          params.editable === false
            ? { source: params.source, text: params.text, editable: false }
            : { source: params.source, text: params.text };
      } else {
        currentInput = undefined;
      }
      break;
    case "cancel":
      controllers.get(params.id as Id)?.abort();
      break;
    case "settingsChanged":
      try {
        plugin?.settingsChanged?.(params.settings);
      } catch (error) {
        console.error(error);
      }
      break;
    case "envChanged":
      currentEnv = parseEnv(params);
      try {
        plugin?.envChanged?.({ ...currentEnv });
      } catch (error) {
        console.error(error);
      }
      break;
    case "shutdown":
      void stop(lines);
      break;
    default:
      if (message.id !== undefined) {
        send(errorOf(message.id, METHOD_NOT_FOUND, `unknown method ${String(message.method)}`));
      }
  }
});

lines.on("close", () => {
  void stop(lines);
});
