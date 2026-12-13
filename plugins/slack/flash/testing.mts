// Test harness client and unit test stubs for Flash plugins (`#flash/testing`).
// Drives `flash harness <folder>` over NDJSON stdin/stdout and provides `stubFetch` and
// `fakeContext` for network-free unit tests.

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

import type {
  HarnessErrorReply,
  HarnessHello,
  HarnessInputReply,
  HarnessLogReply,
  HarnessMenuReply,
  HarnessPluginState,
  HarnessQueryReply,
  HarnessRequest,
  HarnessRunReply,
  HarnessSettingsReply,
  HarnessStateReply,
} from "./harness.d.ts";
import type { PluginSettings } from "./env.js";
import { SignInRequiredError } from "./helpers.mts";
import type {
  Auth,
  AuthToken,
  EnvInfo,
  Files,
  FilesPickResult,
  PluginInput,
  QueryContext,
  TransferDirection,
  TransferInit,
  TransferResult,
  UploadInit,
} from "./index.d.ts";
import type {
  BackdropToken,
  BlockProgress,
  EmptyView,
  FollowUp,
  InputSource,
  Layout,
  ListFilter,
  LogLevel,
  MenuBarResult,
  MenuReason,
  Os,
  Pagination,
  Row,
  WindowPreset,
} from "./protocol.d.ts";

const HARNESS: HarnessHello["harness"] = 1;

export interface QueryReply {
  rows: Row[];
  ms: number;
  state: HarnessPluginState;
  failed?: boolean | string;
}

export interface RunReply {
  then?: FollowUp;
  refresh: boolean;
  rows?: Row[];
  failed?: boolean;
}

export interface PluginState {
  state: HarnessPluginState;
  running: boolean;
}

export interface SettingsReply {
  failed?: string;
}

export interface MenuReply {
  menu?: MenuBarResult;
  failed?: boolean;
}

export interface InputReply {
  failed?: string;
}

export interface RecordedNetRequest {
  method: string;
  urlWithoutQuery: string;
  headerNames: string[];
  bodyBytes: number;
  status?: number;
  denied: boolean;
}

export interface FlashSession {
  query(text: string): Promise<QueryReply>;
  run(row: Row, action: number): Promise<RunReply>;
  setSettings(values: Partial<PluginSettings>): Promise<SettingsReply>;
  menu(reason?: MenuReason): Promise<MenuReply>;
  input(text: string | null, source?: InputSource, editable?: boolean): Promise<InputReply>;
  log(): Promise<string[]>;
  state(): Promise<PluginState>;
  requests(): RecordedNetRequest[];
  close(): Promise<void>;
}

export interface StubFetchEntry {
  method: string;
  url: string;
  status: number;
  headers?: Record<string, string> | Array<[string, string]>;
  body?: string;
  bodyBase64?: string;
  delayMs?: number;
  responseUrl?: string;
}

export interface StubRecordedRequest {
  method: string;
  url: string;
  /** Lowercased header names as seen by Fetch `Headers`. */
  headers: Record<string, string>;
  body: string;
}

export interface StubFetchHandle {
  requests: StubRecordedRequest[];
  restore(): void;
}

function abortErrorFrom(reason: unknown): Error {
  if (reason instanceof Error && reason.name === "AbortError") {
    return reason;
  }
  return reason instanceof Error ? reason : new DOMException("Aborted", "AbortError");
}

function collectRequestHeaders(raw: RequestInit["headers"] | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  if (!raw) {
    return out;
  }
  const h = new Headers(raw as Record<string, string>);
  h.forEach((value, key) => {
    out[key.toLowerCase()] = value;
  });
  return out;
}

function bodyTextFromInit(body: RequestInit["body"] | undefined): string {
  if (typeof body === "string") {
    return body;
  }
  if (body instanceof Uint8Array) {
    return new TextDecoder().decode(body);
  }
  return "";
}

function waitWithSignal(ms: number, signal?: AbortSignal | null): Promise<void> {
  if (signal?.aborted) {
    return Promise.reject(abortErrorFrom(signal.reason));
  }
  return new Promise<void>((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer);
      signal?.removeEventListener("abort", onAbort);
      reject(abortErrorFrom(signal?.reason));
    };
    const timer = setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    signal?.addEventListener("abort", onAbort);
  });
}

/**
 * Replaces `globalThis.fetch` for one unit test. Matches each request against the first unused
 * entry by HTTP method and exact URL, recording `{ method, url, headers, body }` and throwing on
 * any unmatched request.
 */
export function stubFetch(entries: readonly StubFetchEntry[]): StubFetchHandle {
  const originalFetch = globalThis.fetch;
  const requests: StubRecordedRequest[] = [];
  const used = new Set<number>();

  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit): Promise<Response> => {
    if (init?.signal?.aborted) {
      throw abortErrorFrom(init.signal.reason);
    }
    const url = typeof input === "string" ? input : input instanceof URL ? input.toString() : input.url;
    const method = (init?.method ?? "GET").toUpperCase();
    const headers = collectRequestHeaders(init?.headers);
    const body = bodyTextFromInit(init?.body);
    requests.push({ method, url, headers, body });

    let matchIndex = -1;
    for (let i = 0; i < entries.length; i += 1) {
      const candidate = entries[i]!;
      if (!used.has(i) && candidate.method.toUpperCase() === method && candidate.url === url) {
        matchIndex = i;
        break;
      }
    }
    if (matchIndex < 0) {
      throw new Error(`stubFetch: unexpected ${method} ${url}`);
    }
    used.add(matchIndex);
    const entry = entries[matchIndex]!;

    if (entry.delayMs !== undefined && entry.delayMs > 0) {
      await waitWithSignal(entry.delayMs, init?.signal);
    } else if (init?.signal?.aborted) {
      throw abortErrorFrom(init.signal.reason);
    }

    const isNullBody = entry.status === 204 || entry.status === 205 || entry.status === 304;
    const payload = isNullBody
      ? null
      : entry.bodyBase64 !== undefined
        ? Uint8Array.from(atob(entry.bodyBase64), (ch) => ch.charCodeAt(0))
        : (entry.body ?? "");
    const response = new Response(payload, {
      status: entry.status,
      headers: entry.headers as Record<string, string> | undefined,
    });
    const effectiveUrl = entry.responseUrl ?? url;
    Object.defineProperty(response, "url", { value: effectiveUrl });
    return response;
  }) as typeof fetch;

  return {
    requests,
    restore(): void {
      globalThis.fetch = originalFetch;
    },
  };
}

const DEFAULT_VIEWS: readonly string[] = ["list", "detail", "grid", "agenda", "dashboard", "reading", "form"];
const DEFAULT_ACTIONS: readonly string[] = [
  "openUrl",
  "openFile",
  "revealFile",
  "copyImage",
  "copyFile",
  "copyText",
  "pasteText",
  "setQuery",
  "run",
  "openSettings",
  "push",
  "saveFile",
];

/**
 * The host limits `fakeContext({ limits: true })` enforces. They copy the host's own constants,
 * and an SDK test compares them with the host source so they cannot drift apart unnoticed.
 */
export const HOST_LIMITS = Object.freeze({
  CAP_KEY_MAX_BYTES: 256,
  CAP_VALUE_MAX_BYTES: 512 * 1024,
  CAP_REQUEST_BODY_BYTES: 512 * 1024,
  STORAGE_BYTES: 1024 * 1024,
  STORAGE_MAX_KEYS: 1000,
  RUN_ID_BYTES: 128,
  RUN_DATA_BYTES: 4 * 1024,
  MAX_PATH_BYTES: 255,
  MAX_COMPONENTS: 8,
  MAX_COMPONENT_BYTES: 64,
  WINDOWS_RESERVED: Object.freeze([
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
  ] as const),
});

const CAP_ERROR_CODES = { DENIED: -32001, QUOTA: -32002, INVALID_PARAMS: -32602 } as const;
const utf8 = new TextEncoder();

const byteLength = (text: string): number => utf8.encode(text).byteLength;

// Same name, code and message as the runner's error for a refused host call, so plugin code that
// branches on `err.code` sees what it would see in Flash.
function capError(code: keyof typeof CAP_ERROR_CODES, message: string): Error {
  return Object.assign(new Error(message), {
    name: "CapabilityError",
    code,
    numericCode: CAP_ERROR_CODES[code],
  });
}

function checkKey(key: string): void {
  const bytes = byteLength(key);
  if (bytes === 0 || bytes > HOST_LIMITS.CAP_KEY_MAX_BYTES) {
    throw capError("INVALID_PARAMS", "invalid key length");
  }
}

function checkValue(value: string): void {
  if (byteLength(value) > HOST_LIMITS.CAP_VALUE_MAX_BYTES) {
    throw capError("QUOTA", "value exceeds 512 KiB limit");
  }
}

function checkRelPath(path: string): void {
  if (
    path === "" ||
    !/^[\x01-\x7f]*$/.test(path) ||
    path.length > HOST_LIMITS.MAX_PATH_BYTES ||
    path.startsWith("/") ||
    path.endsWith("/") ||
    /[\\:]/.test(path)
  ) {
    throw capError("DENIED", "invalid file path");
  }
  const parts = path.split("/");
  if (parts.length > HOST_LIMITS.MAX_COMPONENTS) {
    throw capError("DENIED", "path depth exceeds limit");
  }
  for (const part of parts) {
    if (part === "" || part.length > HOST_LIMITS.MAX_COMPONENT_BYTES) {
      throw capError("DENIED", "invalid path component length");
    }
    if (part.startsWith(".")) {
      throw capError("DENIED", "hidden or dot path component not allowed");
    }
    if (!/^[A-Za-z0-9._-]+$/.test(part)) {
      throw capError("DENIED", "invalid character in path component");
    }
    const stem = (part.split(".")[0] ?? part).toUpperCase();
    if ((HOST_LIMITS.WINDOWS_RESERVED as readonly string[]).includes(stem)) {
      throw capError("DENIED", "reserved file name not allowed");
    }
  }
}

// The host drops a run action whose id or serialized data is too long and keeps the rest of the
// row, which a test would never notice; throwing names the action instead.
function checkRunActions(rows: readonly Row[]): void {
  for (const row of rows) {
    for (const action of row.actions ?? []) {
      if (action.kind !== "run") {
        continue;
      }
      const where = `fakeContext: row ${JSON.stringify(row.id)} action ${JSON.stringify(action.id)}`;
      const idBytes = byteLength(action.id ?? "");
      if (idBytes === 0 || idBytes > HOST_LIMITS.RUN_ID_BYTES) {
        throw new Error(
          `${where}: the run id must be 1-${HOST_LIMITS.RUN_ID_BYTES} bytes (the host drops this action)`,
        );
      }
      const json = action.data == null ? undefined : JSON.stringify(action.data);
      const dataBytes = json === undefined ? 0 : byteLength(json);
      if (dataBytes > HOST_LIMITS.RUN_DATA_BYTES) {
        throw new Error(
          `${where}: the run data is ${dataBytes} bytes serialized, over the host's ${HOST_LIMITS.RUN_DATA_BYTES}-byte limit (the host drops this action)`,
        );
      }
    }
  }
}

export type FakeAuthAnswer =
  | { accessToken: string; expiresAt?: number; scopes?: string[] }
  | "signInRequired";

export interface FakeAuthCall {
  readonly refresh: boolean;
}

export interface FakeTransferCall {
  readonly url: string;
  readonly direction: TransferDirection;
  readonly bytes: number;
  readonly maxMs: number;
}

export type FakeTransferHandler = (
  url: string,
  init: TransferInit,
) => TransferResult | Promise<TransferResult>;

export interface FakeContextOptions {
  views?: readonly string[];
  actions?: readonly string[];
  settings?: Partial<PluginSettings>;
  input?: PluginInput;
  os?: Os;
  env?: Partial<EnvInfo>;
  dataDir?: string;
  auth?: FakeAuthAnswer | readonly FakeAuthAnswer[];
  transfer?: FakeTransferHandler;
  /**
   * Refuse what the host would refuse: storage and cache key and value sizes, the storage key
   * count and file size, `files.*` paths and write sizes, and `ctx.update` run actions whose id
   * or data is too long. Off by default; `startPlugin` is the full-parity path.
   */
  limits?: boolean;
}

export interface FakeContext extends QueryContext {
  abort(reason?: unknown): void;
  readonly logs: Array<{ level: LogLevel; message: string }>;
  readonly updates: Array<{
    rows: Row[];
    layout?: Layout;
    hero?: string;
    backdrop?: BackdropToken;
    progress?: BlockProgress;
  }>;
  readonly settings: Partial<PluginSettings>;
  readonly storageMap: Map<string, string>;
  readonly cacheMap: Map<string, string>;
  readonly authCalls: FakeAuthCall[];
  readonly transfers: FakeTransferCall[];
}

/**
 * In-memory `QueryContext` / `ActionContext` for calling plugin handlers directly in unit tests.
 */
export function fakeContext(options: FakeContextOptions = {}): FakeContext {
  const controller = new AbortController();
  const logs: Array<{ level: LogLevel; message: string }> = [];
  const updates: Array<{
    rows: Row[];
    layout?: Layout;
    hero?: string;
    backdrop?: BackdropToken;
    progress?: BlockProgress;
  }> = [];
  const storageMap = new Map<string, string>();
  const cacheMap = new Map<string, string>();
  const authCalls: FakeAuthCall[] = [];
  const transfers: FakeTransferCall[] = [];
  const authEntries =
    options?.auth === undefined
      ? undefined
      : Array.isArray(options.auth)
        ? [...options.auth]
        : [options.auth];
  let authCursor = 0;
  const limits = options.limits === true;
  const skip = (): void => {};
  const checkPath: (path: string) => void = limits ? checkRelPath : skip;
  const checkKeyIfLimited: (key: string) => void = limits ? checkKey : skip;
  const files: Files = {
    async read(path: string): Promise<Uint8Array> {
      checkPath(path);
      return new Uint8Array(0);
    },
    async write(path: string, data: Uint8Array | string): Promise<void> {
      const bytes = typeof data === "string" ? byteLength(data) : data.byteLength;
      if (limits && bytes > HOST_LIMITS.CAP_REQUEST_BODY_BYTES) {
        throw capError("QUOTA", "write body exceeds request cap");
      }
      checkPath(path);
    },
    async delete(path: string): Promise<void> {
      checkPath(path);
    },
    async list(dir?: string): Promise<[]> {
      if (dir !== undefined && dir !== "") {
        checkPath(dir);
      }
      return [];
    },
    async download(_url: string, path: string): Promise<{ status: number; size: number }> {
      checkPath(path);
      throw new Error("fakeContext.files.download is not implemented");
    },
    async search(): Promise<[]> {
      return [];
    },
    async pick(): Promise<FilesPickResult> {
      return { cancelled: true, files: [] };
    },
    async trash(): Promise<void> {},
  };

  const ctx: FakeContext = {
    signal: controller.signal,
    dataDir: options.dataDir ?? "",
    views: options.views ?? DEFAULT_VIEWS,
    actions: options.actions ?? DEFAULT_ACTIONS,
    os: options.os ?? "macos",
    env: {
      theme: options.env?.theme ?? "dark",
      locale: options.env?.locale ?? "en-US",
      timezone: options.env?.timezone ?? "UTC",
      hourCycle: options.env?.hourCycle ?? "24h",
    },
    ...(options.input !== undefined ? { input: options.input } : {}),
    settings: { ...(options.settings ?? {}) },
    logs,
    updates,
    storageMap,
    cacheMap,
    authCalls,
    transfers,
    abort(reason?: unknown): void {
      controller.abort(reason ?? new DOMException("Aborted", "AbortError"));
    },
    log(level: LogLevel, message: string): void {
      logs.push({ level, message });
    },
    update(
      rows: Row[],
      layout?: Layout,
      extras?: {
        filter?: ListFilter;
        emptyView?: EmptyView;
        pagination?: Pagination;
        hero?: string;
        window?: WindowPreset;
        filters?: ListFilter[];
        backdrop?: BackdropToken;
        progress?: BlockProgress;
        multiline?: boolean;
      },
    ): void {
      if (limits) {
        checkRunActions(rows);
      }
      const entry: {
        rows: Row[];
        layout?: Layout;
        hero?: string;
        backdrop?: BackdropToken;
        progress?: BlockProgress;
      } = { rows };
      if (layout !== undefined) entry.layout = layout;
      if (extras?.hero !== undefined) entry.hero = extras.hero;
      if (extras?.backdrop !== undefined) entry.backdrop = extras.backdrop;
      if (extras?.progress !== undefined) entry.progress = extras.progress;
      updates.push(entry);
    },
    storage: {
      async get(key: string): Promise<string | undefined> {
        checkKeyIfLimited(key);
        return storageMap.get(key);
      },
      async set(key: string, value: string): Promise<void> {
        if (limits) {
          checkKey(key);
          checkValue(value);
          if (storageMap.get(key) === value) {
            return;
          }
          if (!storageMap.has(key) && storageMap.size >= HOST_LIMITS.STORAGE_MAX_KEYS) {
            throw capError("QUOTA", "storage key limit exceeded");
          }
          // The host caps the whole storage file, so the escapes JSON adds count too.
          const file = JSON.stringify(Object.fromEntries(new Map(storageMap).set(key, value)));
          if (byteLength(file) > HOST_LIMITS.STORAGE_BYTES) {
            throw capError("QUOTA", "storage byte limit exceeded");
          }
        }
        storageMap.set(key, value);
      },
      async delete(key: string): Promise<void> {
        checkKeyIfLimited(key);
        storageMap.delete(key);
      },
      async keys(): Promise<string[]> {
        return Array.from(storageMap.keys());
      },
    },
    cache: {
      async get(key: string): Promise<string | undefined> {
        checkKeyIfLimited(key);
        return cacheMap.get(key);
      },
      async set(key: string, value: string): Promise<void> {
        checkKeyIfLimited(key);
        if (limits) {
          checkValue(value);
        }
        cacheMap.set(key, value);
      },
      async delete(key: string): Promise<void> {
        checkKeyIfLimited(key);
        cacheMap.delete(key);
      },
      async clear(): Promise<void> {
        cacheMap.clear();
      },
    },
    files,
    auth: {
      async token(tokenOptions?: { refresh?: boolean }): Promise<AuthToken> {
        authCalls.push({ refresh: Boolean(tokenOptions?.refresh) });
        if (authEntries === undefined) {
          throw new Error("fakeContext.auth.token is not implemented");
        }
        if (authEntries.length === 0) {
          throw new SignInRequiredError();
        }
        const entry = authEntries[Math.min(authCursor++, authEntries.length - 1)]!;
        if (entry === "signInRequired") {
          throw new SignInRequiredError();
        }
        return {
          accessToken: entry.accessToken,
          ...(entry.expiresAt !== undefined ? { expiresAt: entry.expiresAt } : {}),
          scopes: entry.scopes ? [...entry.scopes] : [],
        };
      },
    },
    async upload(_url: string, _init: UploadInit): Promise<Response> {
      throw new Error("fakeContext.upload is not implemented");
    },
    async transfer(url: string, init: TransferInit): Promise<TransferResult> {
      if (controller.signal.aborted) {
        throw controller.signal.reason instanceof Error
          ? controller.signal.reason
          : new DOMException("Aborted", "AbortError");
      }
      transfers.push({
        url,
        direction: init.direction,
        bytes: init.bytes,
        maxMs: init.maxMs,
      });
      if (!options.transfer) {
        throw new Error("fakeContext.transfer is not implemented");
      }
      return await options.transfer(url, init);
    },
  };

  return ctx;
}

// The harness creates the record on the first network attempt and rewrites it in place on each
// later one, so a missing file means none yet and a read can land on a half-written file.
function readRequestRecord(file: string): RecordedNetRequest[] {
  for (let attempt = 1; ; attempt += 1) {
    let raw: string;
    try {
      raw = readFileSync(file, "utf8");
    } catch (err) {
      if ((err as { code?: unknown }).code === "ENOENT") {
        return [];
      }
      throw new Error(`session.requests(): cannot read the request record ${file}`, { cause: err });
    }
    let parsed: unknown;
    try {
      parsed = JSON.parse(raw);
    } catch (err) {
      if (attempt < 3) {
        Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 25);
        continue;
      }
      throw new Error(`session.requests(): the request record ${file} is not JSON`, { cause: err });
    }
    if (!Array.isArray(parsed)) {
      throw new Error(`session.requests(): the request record ${file} is not a list`);
    }
    return parsed as RecordedNetRequest[];
  }
}

function resolveFolder(folder: string | URL): string {
  if (folder instanceof URL) {
    return fileURLToPath(folder);
  }
  return folder;
}

export interface StartPluginOptions {
  /**
   * Run the plugin inside the WebAssembly sandbox (`flash harness --box`).
   * Defaults to `process.env["FLASH_TEST_BOX"] === "1"` when omitted; pass `false` to opt out.
   */
  box?: boolean;
  /** Initial settings values applied before the first query. */
  settings?: Partial<PluginSettings>;
  /**
   * Initial access token passed via `--token <text>`. `flash harness` reads it only from its
   * command line, where other local processes can see it: use a made-up token, never a real one.
   */
  token?: string;
  /** Access token returned on `ctx.auth.token({ refresh: true })` via `--token-on-refresh <text>`. */
  tokenOnRefresh?: string;
  /** JSON network fixture file passed via `--net-fixture <file>`. */
  netFixture?: string | URL;
  /** Target OS passed via `--os macos|windows` to judge manifest `platforms`. */
  os?: Os;
  /**
   * Milliseconds to wait for the handshake and for each reply (default 120000, `0` waits
   * forever). A reply that misses it stops the harness and fails every later call.
   */
  timeoutMs?: number;
}

// Above the longest wait the host itself allows a harness reply: a box compile of up to 60 s
// before the first query, or a 30 s action followed by its refresh query.
const DEFAULT_REPLY_TIMEOUT_MS = 120_000;

/**
 * Builds the `flash harness` CLI arguments used by `startPlugin`.
 * Uses `--box` when `options.box === true`, or when `options.box === undefined` and
 * `env["FLASH_TEST_BOX"] === "1"`. Passing `options.box === false` always selects Node mode.
 */
export function harnessArgs(
  folder: string | URL,
  options?: StartPluginOptions,
  env: Readonly<Record<string, string | undefined>> = process.env,
): string[] {
  const args = ["harness"];
  const useBox = options?.box ?? env["FLASH_TEST_BOX"] === "1";
  if (useBox) {
    args.push("--box");
  }
  if (options?.token !== undefined) {
    args.push("--token", options.token);
  }
  if (options?.tokenOnRefresh !== undefined) {
    args.push("--token-on-refresh", options.tokenOnRefresh);
  }
  if (options?.netFixture !== undefined) {
    args.push("--net-fixture", resolveFolder(options.netFixture));
  }
  if (options?.os !== undefined) {
    args.push("--os", options.os);
  }
  args.push(resolveFolder(folder));
  return args;
}

export async function startPlugin(
  folder: string | URL,
  options?: StartPluginOptions,
): Promise<FlashSession> {
  const cli = process.env["FLASH_CLI"] || "flash";
  const args = harnessArgs(folder, options);
  const timeoutMs = options?.timeoutMs ?? DEFAULT_REPLY_TIMEOUT_MS;
  // setTimeout fires at once for a delay that does not fit in 32 bits.
  if (!(timeoutMs >= 0 && timeoutMs <= 2 ** 31 - 1)) {
    throw new TypeError(`startPlugin: timeoutMs must be 0 to ${2 ** 31 - 1} ms, not ${timeoutMs}`);
  }

  let recordDir: string | undefined;
  let recordFile: string | undefined;
  if (options?.netFixture !== undefined) {
    recordDir = mkdtempSync(join(tmpdir(), "flash-harness-net-"));
    recordFile = join(recordDir, "requests.json");
  }

  const child = spawn(cli, args, {
    stdio: ["pipe", "pipe", "pipe"],
    env: recordFile !== undefined ? { ...process.env, FLASH_HARNESS_NET_RECORD: recordFile } : process.env,
  });

  const rl = createInterface({ input: child.stdout, crlfDelay: Infinity });
  const pendingLines: string[] = [];
  const waiters: Array<{ resolve: (line: string) => void; reject: (err: Error) => void }> = [];
  let closed = false;
  let closeError: Error | undefined;
  let stderrTail = "";

  child.stderr.setEncoding("utf8");
  child.stderr.on("data", (chunk: Uint8Array) => {
    stderrTail = (stderrTail + String(chunk)).slice(-2048);
  });

  const failAll = (err: Error) => {
    closed = true;
    closeError = err;
    while (waiters.length > 0) {
      const w = waiters.shift();
      w?.reject(err);
    }
  };

  rl.on("line", (line: string) => {
    const waiter = waiters.shift();
    if (waiter) {
      waiter.resolve(line);
    } else {
      pendingLines.push(line);
    }
  });

  child.on("error", (err: Error) => {
    failAll(new Error(`failed to start ${cli}: ${err.message}`));
  });

  const exitPromise = new Promise<void>((resolve) => {
    child.on("close", (code: number | null) => {
      if (!closed) {
        const detail = stderrTail.trim() ? `: ${stderrTail.trim()}` : "";
        failAll(new Error(`flash harness exited (code ${code ?? "null"})${detail}`));
      }
      resolve();
    });
  });

  // A late reply would be read as the answer to the next request, so a missed deadline ends the
  // session instead of failing only the one call.
  const nextLine = (what: string): Promise<string> => {
    const line = pendingLines.shift();
    if (line !== undefined) {
      return Promise.resolve(line);
    }
    if (closed) {
      return Promise.reject(closeError ?? new Error("flash harness closed"));
    }
    return new Promise<string>((resolve, reject) => {
      const timer =
        timeoutMs > 0
          ? setTimeout(() => {
              failAll(new Error(`flash harness did not answer ${what} within ${timeoutMs} ms`));
              child.kill();
            }, timeoutMs)
          : undefined;
      waiters.push({
        resolve: (value) => {
          clearTimeout(timer);
          resolve(value);
        },
        reject: (err) => {
          clearTimeout(timer);
          reject(err);
        },
      });
    });
  };

  let helloRaw: string;
  try {
    helloRaw = await nextLine("the handshake");
  } catch (err) {
    if (recordDir !== undefined) {
      rmSync(recordDir, { recursive: true, force: true });
    }
    throw err;
  }

  let hello: { harness?: unknown; flash?: unknown };
  try {
    hello = JSON.parse(helloRaw) as { harness?: unknown; flash?: unknown };
  } catch {
    child.kill();
    if (recordDir !== undefined) {
      rmSync(recordDir, { recursive: true, force: true });
    }
    throw new Error(`invalid harness handshake: ${helloRaw}`);
  }
  if (hello.harness !== HARNESS) {
    child.kill();
    if (recordDir !== undefined) {
      rmSync(recordDir, { recursive: true, force: true });
    }
    throw new Error("this plugin's flash/ copy and the installed Flash differ: run flash sdk");
  }

  let seq = 0;
  let queue: Promise<void> = Promise.resolve();

  function send<T>(req: HarnessRequest): Promise<T> {
    const run = async (): Promise<T> => {
      if (closed) {
        throw closeError ?? new Error("flash harness closed");
      }
      child.stdin.write(JSON.stringify(req) + "\n");
      const raw = await nextLine(req.op);
      const parsed = JSON.parse(raw) as T & Partial<HarnessErrorReply>;
      if (typeof parsed.error === "string") {
        throw new Error(parsed.error);
      }
      return parsed;
    };
    const result = queue.then(run, run);
    queue = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }

  const session: FlashSession = {
    async query(text: string): Promise<QueryReply> {
      const reply = await send<HarnessQueryReply>({ op: "query", n: ++seq, text });
      const out: QueryReply = { rows: reply.rows, ms: reply.ms, state: reply.state };
      if (reply.failed != null) {
        out.failed = reply.failed;
      }
      return out;
    },
    async run(row: Row, action: number): Promise<RunReply> {
      const reply = await send<HarnessRunReply>({ op: "run", n: ++seq, row: row.id, action });
      const out: RunReply = { refresh: reply.refresh };
      if (reply.then != null) {
        out.then = reply.then;
      }
      if (reply.rows != null) {
        out.rows = reply.rows;
      }
      if (reply.failed != null) {
        out.failed = reply.failed;
      }
      return out;
    },
    async setSettings(values: Partial<PluginSettings>): Promise<SettingsReply> {
      const reply = await send<HarnessSettingsReply>({
        op: "settings",
        n: ++seq,
        values: values as Record<string, unknown>,
      });
      const out: SettingsReply = {};
      if (reply.failed != null) {
        out.failed = reply.failed;
      }
      return out;
    },
    async menu(reason: MenuReason = "open"): Promise<MenuReply> {
      const reply = await send<HarnessMenuReply>({ op: "menu", n: ++seq, reason });
      const out: MenuReply = {};
      if (reply.menu != null) {
        out.menu = reply.menu;
      }
      if (reply.failed != null) {
        out.failed = reply.failed;
      }
      return out;
    },
    async input(
      text: string | null,
      source: InputSource = "selection",
      editable?: boolean,
    ): Promise<InputReply> {
      const req: HarnessRequest =
        text === null
          ? { op: "input", n: ++seq }
          : editable === false
            ? { op: "input", n: ++seq, source, text, editable: false }
            : { op: "input", n: ++seq, source, text };
      const reply = await send<HarnessInputReply>(req);
      const out: InputReply = {};
      if (reply.failed != null) {
        out.failed = reply.failed;
      }
      return out;
    },
    async log(): Promise<string[]> {
      const reply = await send<HarnessLogReply>({ op: "log", n: ++seq });
      return reply.lines;
    },
    async state(): Promise<PluginState> {
      const reply = await send<HarnessStateReply>({ op: "state", n: ++seq });
      return { state: reply.state, running: reply.running };
    },
    requests(): RecordedNetRequest[] {
      if (recordFile === undefined) {
        throw new Error("session.requests() records only when startPlugin was given netFixture");
      }
      return readRequestRecord(recordFile);
    },
    async close(): Promise<void> {
      closed = true;
      child.stdin.end();
      rl.close();
      await exitPromise;
      if (recordDir !== undefined) {
        rmSync(recordDir, { recursive: true, force: true });
      }
    },
  };

  if (options?.settings !== undefined) {
    const res = await session.setSettings(options.settings);
    if (res.failed !== undefined) {
      await session.close();
      throw new Error(`invalid initial settings: ${res.failed}`);
    }
  }

  return session;
}
