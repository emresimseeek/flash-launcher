// Box adapter and Web API shims for WebAssembly plugins running inside `flash-box`.
//
// Translates the WIT `flash:plugin/host@1.0.0` imports into the same `QueryContext`, `ActionContext`,
// `MenuContext`, handlers (`start`, `query`, `action`, `submit`, `suggest`, `menuBar`, `menuAction`,
// `settingsChanged`, `shutdown`), and Web globals (`fetch`, `Headers`, `Response`, `AbortController`,
// `setTimeout`, `console`, `crypto`) that local plugins receive under Node.

import * as host from "flash:plugin/host@1.0.0";

const ERROR_NAMES: Record<number, string> = {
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

const LOG_LEVELS: Record<string, number> = {
    debug: 0,
    info: 1,
    warn: 2,
    error: 3,
};

export class CapabilityError extends Error {
    readonly code: string;
    readonly numericCode: number;

    constructor(numericCode: number, message: string) {
        super(message);
        this.name =
            numericCode === -32800
                ? "AbortError"
                : numericCode === -32007
                  ? "SignInRequiredError"
                  : "CapabilityError";
        this.numericCode = numericCode;
        this.code = ERROR_NAMES[numericCode] ?? "INTERNAL";
    }
}

function toCapError(err: unknown): CapabilityError {
    if (err instanceof CapabilityError) {
        return err;
    }
    if (err && typeof err === "object" && "code" in err && "message" in err) {
        const e = err as { code: number; message: string };
        return new CapabilityError(Number(e.code), String(e.message));
    }
    return new CapabilityError(-32603, err instanceof Error ? err.message : String(err));
}

async function hostCall(
    reqId: string,
    method: string,
    params: Record<string, unknown>,
    body?: Uint8Array,
    abortController?: BoxAbortController,
): Promise<{ result: Record<string, unknown>; body?: Uint8Array }> {
    try {
        const res = await host.call(reqId, method, JSON.stringify(params), body);
        const parsed = res.result ? (JSON.parse(res.result) as Record<string, unknown>) : {};
        return { result: parsed, body: res.body };
    } catch (err) {
        const capErr = toCapError(err);
        if (capErr.numericCode === -32800 && abortController) {
            abortController.abort(capErr);
        }
        throw capErr;
    }
}

class BoxDOMException extends Error {
    constructor(message = "", name = "Error") {
        super(message);
        this.name = name;
    }
}

class BoxAbortSignal {
    aborted = false;
    reason: unknown = undefined;
    _reqId = "";
    private listeners: Array<() => void> = [];

    addEventListener(type: string, fn: () => void): void {
        if (type === "abort") {
            if (this.aborted) {
                fn();
            } else {
                this.listeners.push(fn);
            }
        }
    }

    removeEventListener(type: string, fn: () => void): void {
        if (type === "abort") {
            this.listeners = this.listeners.filter((l) => l !== fn);
        }
    }

    _fire(reason?: unknown): void {
        if (this.aborted) return;
        this.aborted = true;
        this.reason = reason ?? new CapabilityError(-32800, "cancelled");
        const cbs = this.listeners.splice(0);
        for (const cb of cbs) {
            try {
                cb();
            } catch {
                // Ignore listener errors during abort.
            }
        }
    }

    static any(signals: Iterable<BoxAbortSignal>): BoxAbortSignal {
        const combined = new BoxAbortSignal();
        const list = Array.from(signals);
        for (const sig of list) {
            if (!combined._reqId && sig._reqId) {
                combined._reqId = sig._reqId;
            }
            if (sig.aborted) {
                combined._fire(sig.reason);
                return combined;
            }
        }
        const cleanups: Array<() => void> = [];
        const cleanupAll = () => {
            while (cleanups.length > 0) {
                cleanups.pop()?.();
            }
        };
        for (const sig of list) {
            const onAbort = () => {
                cleanupAll();
                combined._fire(sig.reason);
            };
            sig.addEventListener("abort", onAbort);
            cleanups.push(() => sig.removeEventListener("abort", onAbort));
        }
        return combined;
    }
}

class BoxAbortController {
    readonly signal = new BoxAbortSignal();
    readonly reqId: string;

    constructor(reqId = "") {
        this.reqId = reqId;
        this.signal._reqId = reqId;
    }

    abort(reason?: unknown): void {
        this.signal._fire(reason);
    }
}

class BoxHeaders {
    private map = new Map<string, string>();

    constructor(init?: Record<string, string> | Array<[string, string]> | BoxHeaders) {
        if (!init) return;
        if (init instanceof BoxHeaders) {
            for (const [k, v] of init.map.entries()) {
                this.map.set(k, v);
            }
        } else if (Array.isArray(init)) {
            for (const [k, v] of init) {
                this.set(k, v);
            }
        } else {
            for (const [k, v] of Object.entries(init)) {
                this.set(k, v);
            }
        }
    }

    get(name: string): string | null {
        return this.map.get(name.toLowerCase()) ?? null;
    }

    has(name: string): boolean {
        return this.map.has(name.toLowerCase());
    }

    set(name: string, value: string): void {
        this.map.set(name.toLowerCase(), String(value));
    }

    toPairs(): Array<[string, string]> {
        return Array.from(this.map.entries());
    }
}

class BoxResponse {
    readonly status: number;
    readonly ok: boolean;
    readonly url: string;
    readonly headers: BoxHeaders;
    private readonly raw: Uint8Array;

    constructor(status: number, url: string, headers: Array<[string, string]>, body: Uint8Array) {
        this.status = status;
        this.ok = status >= 200 && status < 300;
        this.url = url;
        this.headers = new BoxHeaders(headers);
        this.raw = body;
    }

    async arrayBuffer(): Promise<ArrayBuffer> {
        return this.raw.slice().buffer;
    }

    async text(): Promise<string> {
        return decodeUtf8(this.raw);
    }

    async json(): Promise<unknown> {
        return JSON.parse(decodeUtf8(this.raw));
    }
}

function encodeUtf8(text: string): Uint8Array {
    if (typeof TextEncoder !== "undefined") {
        return new TextEncoder().encode(text);
    }
    const out: number[] = [];
    for (let i = 0; i < text.length; i++) {
        const cp = text.charCodeAt(i);
        if (cp < 0x80) {
            out.push(cp);
        } else if (cp < 0x800) {
            out.push(0xc0 | (cp >> 6), 0x80 | (cp & 0x3f));
        } else {
            out.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
        }
    }
    return new Uint8Array(out);
}

function decodeUtf8(bytes: Uint8Array): string {
    if (typeof TextDecoder !== "undefined") {
        return new TextDecoder().decode(bytes);
    }
    let out = "";
    for (let i = 0; i < bytes.length; i++) {
        out += String.fromCharCode(bytes[i]);
    }
    return out;
}

interface BoxPluginInput {
    readonly source: "selection" | "clipboard";
    readonly text: string;
    readonly editable?: false;
}

interface BoxUploadPart {
    readonly text?: string;
    readonly file?: string;
    readonly offset?: number;
    readonly length?: number;
    readonly encoding?: "raw" | "base64";
}

const controllers = new Map<string, BoxAbortController>();
let lastActiveController: BoxAbortController | undefined;
let nextTimerId = 1;
const cancelledTimers = new Set<number>();

let advertisedViews: string[] = [];
let advertisedActions: string[] = [];
let currentOs: "macos" | "windows" = "macos";
let currentEnv = { theme: "dark" as "dark" | "light", locale: "en-US", timezone: "UTC", hourCycle: "24h" as "12h" | "24h" };
let loadingMs = 50;
let currentInput: BoxPluginInput | undefined;

function parseEnv(raw: unknown) {
    const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
    return {
        theme: (o.theme === "light" ? "light" : "dark") as "dark" | "light",
        locale: typeof o.locale === "string" && o.locale ? o.locale : "en-US",
        timezone: typeof o.timezone === "string" && o.timezone ? o.timezone : "UTC",
        hourCycle: (o.hourCycle === "12h" ? "12h" : "24h") as "12h" | "24h",
    };
}

function resolveCallContext(
    signal?: { _reqId?: string },
): { reqId: string; controller?: BoxAbortController } {
    if (signal && typeof signal._reqId === "string" && signal._reqId.length > 0) {
        return {
            reqId: signal._reqId,
            controller: controllers.get(signal._reqId),
        };
    }
    return {
        reqId: lastActiveController?.reqId ?? "",
        controller: lastActiveController,
    };
}

async function boxFetch(
    input: string,
    init?: {
        method?: string;
        headers?: Record<string, string> | Array<[string, string]> | BoxHeaders;
        body?: string | Uint8Array;
        signal?: {
            aborted?: boolean;
            reason?: unknown;
            _reqId?: string;
            addEventListener?(type: string, fn: () => void): void;
            removeEventListener?(type: string, fn: () => void): void;
        };
    },
): Promise<BoxResponse> {
    if (init?.signal?.aborted) {
        throw init.signal.reason instanceof Error
            ? init.signal.reason
            : new CapabilityError(-32800, "cancelled");
    }
    const method = (init?.method ?? "GET").toUpperCase();
    const hdrs = new BoxHeaders(init?.headers).toPairs();
    let bodyBytes: Uint8Array | undefined;
    if (typeof init?.body === "string") {
        bodyBytes = encodeUtf8(init.body);
    } else if (init?.body instanceof Uint8Array) {
        bodyBytes = init.body;
    }
    const { reqId, controller } = resolveCallContext(init?.signal);
    const call = hostCall(
        reqId,
        "net.fetch",
        { method, url: String(input), headers: hdrs },
        bodyBytes,
        controller,
    );
    const sig = init?.signal;
    if (!sig?.addEventListener) {
        const { result, body } = await call;
        return new BoxResponse(
            Number(result.status ?? 0),
            String(result.url ?? input),
            (result.headers as Array<[string, string]>) ?? [],
            body ?? new Uint8Array(0),
        );
    }
    let onAbort: (() => void) | undefined;
    try {
        const racePromise = Promise.race([
            call,
            new Promise<never>((_resolve, reject) => {
                onAbort = () => {
                    reject(
                        sig.reason instanceof Error
                            ? sig.reason
                            : new CapabilityError(-32800, "cancelled"),
                    );
                };
                sig.addEventListener?.("abort", onAbort);
            }),
        ]);
        // Avoid unhandled rejection if the host call rejects after the abort branch wins the race.
        call.catch(() => {});
        const { result, body } = await racePromise;
        return new BoxResponse(
            Number(result.status ?? 0),
            String(result.url ?? input),
            (result.headers as Array<[string, string]>) ?? [],
            body ?? new Uint8Array(0),
        );
    } finally {
        if (onAbort) {
            sig.removeEventListener?.("abort", onAbort);
        }
    }
}

function scheduleSleepFor(
    reqId: string,
    controller: BoxAbortController | undefined,
    fn: () => void,
    ms = 0,
): number {
    const id = nextTimerId++;
    const clamped = Math.max(0, Math.min(30_000, Math.trunc(Number(ms) || 0)));
    void host.sleep(reqId, clamped).then(
        () => {
            if (!cancelledTimers.delete(id)) {
                fn();
            }
        },
        (err: unknown) => {
            cancelledTimers.delete(id);
            const capErr = toCapError(err);
            if (capErr.numericCode === -32800) {
                controller?.abort(capErr);
            }
        },
    );
    return id;
}

function boxSetTimeout(fn: () => void, ms = 0): number {
    const controller = lastActiveController;
    return scheduleSleepFor(controller?.reqId ?? "", controller, fn, ms);
}

function boxClearTimeout(id: number): void {
    cancelledTimers.add(id);
}

export function installBoxGlobals(): void {
    const g = globalThis as Record<string, unknown>;
    g.AbortController = BoxAbortController;
    g.AbortSignal = BoxAbortSignal;
    g.DOMException = BoxDOMException;
    g.Headers = BoxHeaders;
    g.Response = BoxResponse;
    g.fetch = boxFetch;
    g.setTimeout = boxSetTimeout;
    g.clearTimeout = boxClearTimeout;
    g.console = {
        debug: (...args: unknown[]) => host.log(0, args.map(String).join(" ")),
        log: (...args: unknown[]) => host.log(1, args.map(String).join(" ")),
        info: (...args: unknown[]) => host.log(1, args.map(String).join(" ")),
        warn: (...args: unknown[]) => host.log(2, args.map(String).join(" ")),
        error: (...args: unknown[]) => host.log(3, args.map(String).join(" ")),
    };
}

function makeBoxFiles(reqId: string, controller: BoxAbortController) {
    return {
        async read(
            path: string,
            options?: { offset?: number; length?: number },
        ): Promise<Uint8Array> {
            const params: Record<string, unknown> = { path };
            if (options?.offset !== undefined) {
                params.offset = options.offset;
            }
            if (options?.length !== undefined) {
                params.length = options.length;
            }
            const { body } = await hostCall(reqId, "files.read", params, undefined, controller);
            return body ?? new Uint8Array(0);
        },
        async write(
            path: string,
            data: Uint8Array | string,
            options?: { append?: boolean },
        ): Promise<void> {
            const bytes = typeof data === "string" ? encodeUtf8(data) : data;
            await hostCall(
                reqId,
                "files.write",
                { path, append: Boolean(options?.append) },
                bytes,
                controller,
            );
        },
        async delete(path: string): Promise<void> {
            await hostCall(reqId, "files.delete", { path }, undefined, controller);
        },
        async list(
            dir?: string,
        ): Promise<Array<{ name: string; kind: "file" | "dir"; size: number }>> {
            const params: Record<string, unknown> = dir ? { dir } : {};
            const { result } = await hostCall(reqId, "files.list", params, undefined, controller);
            return Array.isArray(result.entries)
                ? (result.entries as Array<{ name: string; kind: "file" | "dir"; size: number }>)
                : [];
        },
        async download(
            url: string,
            path: string,
            init?: { method?: string; headers?: Record<string, string> | Array<[string, string]> },
        ): Promise<{ status: number; size: number }> {
            const method = (init?.method ?? "GET").toUpperCase();
            const hdrs = new BoxHeaders(init?.headers).toPairs();
            const { result } = await hostCall(
                reqId,
                "net.fetch",
                { method, url, headers: hdrs, saveTo: path },
                undefined,
                controller,
            );
            return { status: Number(result.status ?? 0), size: Number(result.size ?? 0) };
        },
        search: (q = "", opts?: { limit?: number }) =>
            hostCall(reqId, "files.search", { query: q, ...(opts?.limit !== undefined ? { limit: opts.limit } : {}) }, undefined, controller).then(({ result }) => (Array.isArray(result.files) ? result.files : [])),
        pick: (opts?: { multiple?: boolean; directories?: boolean; extensions?: string[]; prompt?: string }) =>
            hostCall(reqId, "files.pick", opts ?? {}, undefined, controller).then(({ result }) => ({ cancelled: Boolean(result.cancelled), files: Array.isArray(result.files) ? result.files : [] })),
        trash: (ref: string) => hostCall(reqId, "files.trash", { ref }, undefined, controller).then(() => undefined),
    };
}

async function boxUpload(
    reqId: string,
    controller: BoxAbortController,
    url: string,
    init: {
        method?: string;
        headers?: Record<string, string> | Array<[string, string]> | BoxHeaders;
        parts: BoxUploadPart[];
    },
): Promise<BoxResponse> {
    if (controller.signal.aborted) {
        throw controller.signal.reason instanceof Error
            ? controller.signal.reason
            : new CapabilityError(-32800, "cancelled");
    }
    const method = (init.method ?? "POST").toUpperCase();
    const hdrs = new BoxHeaders(init.headers).toPairs();
    const call = hostCall(
        reqId,
        "net.fetch",
        { method, url: String(url), headers: hdrs, bodyParts: init.parts },
        undefined,
        controller,
    );
    let onAbort: (() => void) | undefined;
    try {
        const racePromise = Promise.race([
            call,
            new Promise<never>((_resolve, reject) => {
                onAbort = () => {
                    reject(
                        controller.signal.reason instanceof Error
                            ? controller.signal.reason
                            : new CapabilityError(-32800, "cancelled"),
                    );
                };
                controller.signal.addEventListener("abort", onAbort);
            }),
        ]);
        call.catch(() => {});
        const { result, body } = await racePromise;
        return new BoxResponse(
            Number(result.status ?? 0),
            String(result.url ?? url),
            (result.headers as Array<[string, string]>) ?? [],
            body ?? new Uint8Array(0),
        );
    } finally {
        if (onAbort) {
            controller.signal.removeEventListener("abort", onAbort);
        }
    }
}

async function boxTransfer(
    reqId: string,
    controller: BoxAbortController,
    url: string,
    init: { direction: "download" | "upload"; bytes: number; maxMs: number },
): Promise<{
    status: number;
    bytes: number;
    firstByteMs: number;
    totalMs: number;
    stoppedAtMaxMs: boolean;
    serverTiming?: string;
}> {
    if (controller.signal.aborted) {
        throw controller.signal.reason instanceof Error
            ? controller.signal.reason
            : new CapabilityError(-32800, "cancelled");
    }
    const call = hostCall(
        reqId,
        "net.transfer",
        {
            url: String(url),
            direction: init.direction,
            bytes: init.bytes,
            maxMs: init.maxMs,
        },
        undefined,
        controller,
    );
    let onAbort: (() => void) | undefined;
    try {
        const racePromise = Promise.race([
            call,
            new Promise<never>((_resolve, reject) => {
                onAbort = () => {
                    reject(
                        controller.signal.reason instanceof Error
                            ? controller.signal.reason
                            : new CapabilityError(-32800, "cancelled"),
                    );
                };
                controller.signal.addEventListener("abort", onAbort);
            }),
        ]);
        call.catch(() => {});
        const { result } = await racePromise;
        return {
            status: Number(result.status ?? 0),
            bytes: Number(result.bytes ?? 0),
            firstByteMs: Number(result.firstByteMs ?? 0),
            totalMs: Number(result.totalMs ?? 0),
            stoppedAtMaxMs: Boolean(result.stoppedAtMaxMs),
            ...(typeof result.serverTiming === "string"
                ? { serverTiming: result.serverTiming }
                : {}),
        };
    } finally {
        if (onAbort) {
            controller.signal.removeEventListener("abort", onAbort);
        }
    }
}

function makeContext(
    reqId: string,
    queryId: number | undefined,
    controller: BoxAbortController,
    cmdMeta?: {
        command?: string;
        args?: readonly string[];
        trigger?: "user" | "interval" | "launch";
        filter?: string;
        cursor?: string;
        view?: string;
    },
) {
    const storage = {
        async get(key: string): Promise<string | undefined> {
            const { result } = await hostCall(reqId, "storage.get", { key }, undefined, controller);
            return typeof result.value === "string" ? result.value : undefined;
        },
        async set(key: string, value: string): Promise<void> {
            await hostCall(reqId, "storage.set", { key, value }, undefined, controller);
        },
        async delete(key: string): Promise<void> {
            await hostCall(reqId, "storage.delete", { key }, undefined, controller);
        },
        async keys(): Promise<string[]> {
            const { result } = await hostCall(reqId, "storage.keys", {}, undefined, controller);
            return Array.isArray(result.keys) ? (result.keys as string[]) : [];
        },
    };
    const cache = {
        async get(key: string): Promise<string | undefined> {
            const { result } = await hostCall(reqId, "cache.get", { key }, undefined, controller);
            return typeof result.value === "string" ? result.value : undefined;
        },
        async set(key: string, value: string): Promise<void> {
            await hostCall(reqId, "cache.set", { key, value }, undefined, controller);
        },
        async delete(key: string): Promise<void> {
            await hostCall(reqId, "cache.delete", { key }, undefined, controller);
        },
        async clear(): Promise<void> {
            await hostCall(reqId, "cache.clear", {}, undefined, controller);
        },
    };
    const auth = {
        async token(
            options?: { refresh?: boolean },
        ): Promise<{ accessToken: string; expiresAt?: number; scopes: string[] }> {
            const params: Record<string, unknown> = {};
            if (options?.refresh !== undefined) {
                params.refresh = Boolean(options.refresh);
            }
            const { result } = await hostCall(reqId, "auth.token", params, undefined, controller);
            return {
                accessToken: String(result.accessToken ?? ""),
                ...(result.expiresAt !== undefined ? { expiresAt: Number(result.expiresAt) } : {}),
                scopes: Array.isArray(result.scopes) ? result.scopes.map(String) : [],
            };
        },
    };
    const callObj = (m: string, p: Record<string, unknown>) =>
        hostCall(reqId, m, p, undefined, controller).then(({ result }) => result);
    const arr = (m: string, p: Record<string, unknown>, k: string) =>
        callObj(m, p).then((r) => (Array.isArray(r[k]) ? r[k] : []));
    const ok = (m: string, p: Record<string, unknown>) => callObj(m, p).then(() => undefined);
    return {
        signal: controller.signal,
        dataDir: "",
        views: advertisedViews,
        actions: advertisedActions,
        os: currentOs,
        get env() { return { ...currentEnv }; },
        ...(currentInput !== undefined ? { input: currentInput } : {}),
        ...(cmdMeta?.command !== undefined ? { command: cmdMeta.command } : {}),
        ...(cmdMeta?.args !== undefined ? { arguments: cmdMeta.args } : {}),
        ...(cmdMeta?.trigger !== undefined ? { trigger: cmdMeta.trigger } : {}),
        ...(cmdMeta?.filter !== undefined ? { filter: cmdMeta.filter } : {}),
        ...(cmdMeta?.cursor !== undefined ? { cursor: cmdMeta.cursor } : {}),
        ...(cmdMeta?.view !== undefined ? { view: cmdMeta.view } : {}),
        updateCommandMetadata: (o: { subtitle: string; command?: string }) =>
            ok("command.updateMetadata", { subtitle: String(o.subtitle ?? ""), ...((o.command ?? cmdMeta?.command) !== undefined ? { command: o.command ?? cmdMeta?.command } : {}) }),
        launchCommand: (o: { plugin?: string; command: string; args?: readonly string[]; text?: string }) =>
            ok("command.launch", { ...(o.plugin !== undefined ? { plugin: o.plugin } : {}), command: o.command, ...(o.args !== undefined ? { args: [...o.args] } : {}), ...(o.text !== undefined ? { text: o.text } : {}) }),
        toast: (o: { id?: string; style?: string; title: string; message?: string; icon?: string }) => {
            if (controller.signal.aborted) return;
            void hostCall(reqId, "toast", { title: String(o.title ?? ""), ...(o.id !== undefined ? { id: String(o.id) } : {}), ...(o.style !== undefined ? { style: String(o.style) } : {}), ...(o.message !== undefined ? { message: String(o.message) } : {}), ...(o.icon !== undefined ? { icon: String(o.icon) } : {}) }, undefined, controller).catch(() => undefined);
        },
        hud: (title: string, icon?: string) => {
            if (controller.signal.aborted) return;
            void hostCall(reqId, "hud", { title: String(title ?? ""), ...(icon !== undefined ? { icon: String(icon) } : {}) }, undefined, controller).catch(() => undefined);
        },
        auth,
        apps: { list: () => arr("apps.list", {}, "apps") },
        clipboard: { history: (q = "", o?: { limit?: number }) => arr("clipboard.history", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "items") },
        context: { frontApp: () => callObj("context.frontApp", {}).then((r) => r.app ?? null), frontTab: () => callObj("context.frontTab", {}).then((r) => r.tab ?? null), fileSelection: () => arr("context.fileSelection", {}, "files"), clipboardImage: () => callObj("context.clipboardImage", {}).then((r) => r.image ?? null) },
        browsers: { tabs: () => arr("browsers.tabs", {}, "tabs"), bookmarks: (q = "", o?: { limit?: number }) => arr("browsers.bookmarks", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "bookmarks") },
        windows: { list: () => arr("windows.list", {}, "windows"), place: (id: string, placement: string) => ok("windows.place", { id, placement }), focus: (id: string) => ok("windows.focus", { id }) },
        nowPlaying: { get: () => callObj("nowPlaying.get", {}).then((r) => r.playing ?? null), command: (command: string) => ok("nowPlaying.command", { command }) },
        audio: { list: () => arr("audio.list", {}, "devices"), set: (id: string, kind: "output" | "input") => ok("audio.set", { id, kind }) },
        notify: { send: (title: string, body = "") => ok("notify.send", { title, body }) },
        notes: { list: () => arr("notes.list", {}, "notes"), search: (q = "", o?: { limit?: number }) => arr("notes.search", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "notes"), save: (p: Record<string, unknown>) => callObj("notes.save", p).then((r) => r.note), delete: (id: string) => ok("notes.delete", { id }) },
        tasks: { list: (o?: { includeCompleted?: boolean }) => arr("tasks.list", { includeCompleted: Boolean(o?.includeCompleted) }, "tasks"), save: (p: Record<string, unknown>) => callObj("tasks.save", p).then((r) => r.task), toggle: (id: string) => callObj("tasks.toggle", { id }).then((r) => Boolean(r.completed)), delete: (id: string) => ok("tasks.delete", { id }) },
        quicklinks: { list: () => arr("quicklinks.list", {}, "quicklinks"), add: (name: string, urlTemplate: string) => callObj("quicklinks.add", { name, urlTemplate }).then((r) => Number(r.id ?? 0)), update: (id: number, name: string, urlTemplate: string) => ok("quicklinks.update", { id, name, urlTemplate }), remove: (id: number) => ok("quicklinks.remove", { id }) },
        snippets: { list: () => arr("snippets.list", {}, "snippets"), add: (name: string, keyword: string, text: string) => callObj("snippets.add", { name, keyword, text }).then((r) => Number(r.id ?? 0)) },
        timers: { list: () => arr("timers.list", {}, "timers"), start: (durationMs: number, label = "") => callObj("timers.start", { durationMs, label }).then((r) => String(r.id ?? "")), edit: (id: string, action: string) => ok("timers.edit", { id, action }) },
        calendar: { list: () => arr("calendar.list", {}, "calendars"), events: (o?: { fromMs?: number; toMs?: number }) => arr("calendar.events", o ?? {}, "events"), create: (p: Record<string, unknown>) => ok("calendar.create", p) },
        reminders: { list: (o?: { includeCompleted?: boolean }) => arr("reminders.list", { includeCompleted: Boolean(o?.includeCompleted) }, "reminders"), create: (p: Record<string, unknown>) => callObj("reminders.create", p).then((r) => String(r.id ?? "")) },
        contacts: { search: (q = "", o?: { limit?: number }) => arr("contacts.search", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "contacts") },
        projects: { list: (q = "", o?: { limit?: number }) => arr("projects.list", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "projects") },
        gitRepos: { list: (q = "", o?: { limit?: number }) => arr("gitRepos.list", { query: q, ...(o?.limit !== undefined ? { limit: o.limit } : {}) }, "repos") },
        util: { qr: (text: string) => callObj("util.qr", { text }), rates: (from: string, to: string) => callObj("util.rates", { from, to }), calc: (expr: string) => callObj("util.calc", { expr }), translate: (text: string, to: string, from?: string) => callObj("util.translate", { text, to, ...(from !== undefined ? { from } : {}) }), define: (word: string) => callObj("util.define", { word }) },
        log(level: string, message: string): void {
            host.log(LOG_LEVELS[level] ?? 1, String(message));
        },
        update(
            rows: unknown[],
            layout?: unknown,
            extras?: {
                filter?: unknown;
                emptyView?: unknown;
                pagination?: unknown;
                hero?: unknown;
                window?: unknown;
                filters?: unknown;
                backdrop?: unknown;
                progress?: unknown;
                multiline?: unknown;
            },
        ): void {
            if (queryId !== undefined && !controller.signal.aborted) {
                const payload: Record<string, unknown> = { id: queryId, rows };
                if (layout !== undefined) payload.layout = layout;
                if (extras?.filter !== undefined) payload.filter = extras.filter;
                if (extras?.emptyView !== undefined) payload.emptyView = extras.emptyView;
                if (extras?.pagination !== undefined) payload.pagination = extras.pagination;
                if (extras?.hero !== undefined) payload.hero = extras.hero;
                if (extras?.window !== undefined) payload.window = extras.window;
                if (extras?.filters !== undefined) payload.filters = extras.filters;
                if (extras?.backdrop !== undefined) payload.backdrop = extras.backdrop;
                if (extras?.progress !== undefined) payload.progress = extras.progress;
                if (extras?.multiline !== undefined) payload.multiline = extras.multiline;
                host.update(BigInt(queryId), JSON.stringify(payload));
            }
        },
        storage,
        cache,
        files: makeBoxFiles(reqId, controller),
        upload(
            url: string,
            init: {
                method?: string;
                headers?: Record<string, string> | Array<[string, string]> | BoxHeaders;
                parts: BoxUploadPart[];
            },
        ) {
            return boxUpload(reqId, controller, url, init);
        },
        transfer(
            url: string,
            init: { direction: "download" | "upload"; bytes: number; maxMs: number },
        ) {
            return boxTransfer(reqId, controller, url, init);
        },
    };
}

function makeMenuContext(reqId: string, controller: BoxAbortController, reason: string) {
    const base = makeContext(reqId, undefined, controller);
    return {
        signal: base.signal,
        dataDir: base.dataDir,
        reason,
        log: base.log,
        storage: base.storage,
        cache: base.cache,
        files: base.files,
        auth: base.auth,
    };
}

export interface BoxPluginModule {
    start?(settings: unknown, ctx: unknown): Promise<void> | void;
    query?(text: string, ctx: unknown): Promise<unknown> | unknown;
    action?(
        row: { id: string; view?: string },
        act: { id: string; data?: unknown },
        ctx: unknown,
    ): Promise<unknown> | unknown;
    command?(id: string, args: readonly string[], ctx: unknown): Promise<unknown> | unknown;
    commands?: Record<string, (args: readonly string[], ctx: unknown) => Promise<unknown> | unknown>;
    submit?(
        page: { id: string },
        values: Record<string, unknown>,
        ctx: unknown,
    ): Promise<unknown> | unknown;
    suggest?(
        page: { id: string },
        field: { id: string },
        text: string,
        ctx: unknown,
    ): Promise<unknown> | unknown;
    settingsChanged?(settings: unknown): void;
    envChanged?(env: { theme: "dark" | "light"; locale: string; timezone: string; hourCycle: "12h" | "24h" }): void;
    menuBar?(ctx: unknown): Promise<unknown> | unknown;
    menuAction?(act: { id: string; data?: unknown }, ctx: unknown): Promise<unknown> | unknown;
    shutdown?(): Promise<void> | void;
}

export function createBoxAdapter(plugin: BoxPluginModule) {
    installBoxGlobals();
    return {
        async dispatch(method: string, id: string, paramsJson: string): Promise<string> {
            const params = paramsJson
                ? (JSON.parse(paramsJson) as Record<string, unknown>)
                : {};
            if (method === "shutdown") {
                for (const ctrl of controllers.values()) {
                    ctrl.abort(new CapabilityError(-32800, "cancelled"));
                }
                controllers.clear();
                try {
                    await plugin.shutdown?.();
                } catch (err) {
                    host.log(3, err instanceof Error ? err.message : String(err));
                }
                return "{}";
            }

            const controller = new BoxAbortController(id);
            controllers.set(id, controller);
            const prevActive = lastActiveController;
            lastActiveController = controller;
            let loadingTimer: number | undefined;
            if (method === "query" || method === "menuBar") {
                loadingTimer = scheduleSleepFor(
                    id,
                    controller,
                    () => {
                        if (!controller.signal.aborted) {
                            host.loading(id);
                        }
                    },
                    loadingMs,
                );
            }
            try {
                return await runMethod(plugin, method, id, params, controller);
            } catch (err) {
                const e = controller.signal.aborted
                    ? new CapabilityError(-32800, "cancelled")
                    : toCapError(err);
                throw { code: e.numericCode, message: e.message };
            } finally {
                if (loadingTimer !== undefined) {
                    boxClearTimeout(loadingTimer);
                }
                controllers.delete(id);
                if (lastActiveController === controller) {
                    lastActiveController = prevActive;
                }
            }
        },

        notify(method: string, paramsJson: string): void {
            const params = paramsJson
                ? (JSON.parse(paramsJson) as Record<string, unknown>)
                : {};
            if (method === "cancel") {
                const targetId = params.id !== undefined ? String(params.id) : "";
                controllers.get(targetId)?.abort(new CapabilityError(-32800, "cancelled"));
                return;
            }
            if (method === "settingsChanged") {
                try { plugin.settingsChanged?.(params.settings); } catch (err) { host.log(3, err instanceof Error ? err.message : String(err)); }
                return;
            }
            if (method === "envChanged") {
                currentEnv = parseEnv(params);
                try { plugin.envChanged?.({ ...currentEnv }); } catch (err) { host.log(3, err instanceof Error ? err.message : String(err)); }
                return;
            }
            if (method === "input") {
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
            }
        },
    };
}

async function runMethod(
    plugin: BoxPluginModule,
    method: string,
    id: string,
    params: Record<string, unknown>,
    controller: BoxAbortController,
): Promise<string> {
    switch (method) {
        case "start": {
            const ms = Number(params.loadingMs);
            loadingMs = Number.isFinite(ms) && ms >= 1 ? ms : 50;
            advertisedViews = Array.isArray(params.views) ? params.views.map(String) : [];
            advertisedActions = Array.isArray(params.actions) ? params.actions.map(String) : [];
            currentOs = params.os === "windows" ? "windows" : "macos";
            if (params.env !== undefined) { currentEnv = parseEnv(params.env); }
            const settings = params.settings ?? {};
            const ctx = {
                ...makeContext(id, undefined, controller),
                settings,
                flash: params.flash ?? "",
            };
            if (typeof plugin.start === "function") {
                await plugin.start(settings, ctx);
            }
            return JSON.stringify(
                typeof plugin.settingsChanged === "function"
                    ? { handlesSettingsChanged: true }
                    : {},
            );
        }
        case "query": {
            if (typeof plugin.query !== "function") {
                throw new CapabilityError(-32601, "the plugin has no query handler");
            }
            const qid = Number(id);
            const cmdMeta = {
                ...(typeof params.command === "string" && params.command.length > 0 ? { command: params.command } : {}),
                ...(Array.isArray(params.args) ? { args: params.args.map(String) } : {}),
                ...(typeof params.filter === "string" && params.filter.length > 0 ? { filter: params.filter } : {}),
                ...(typeof params.cursor === "string" && params.cursor.length > 0 ? { cursor: params.cursor } : {}),
                ...(typeof params.view === "string" && params.view.length > 0 ? { view: params.view } : {}),
            };
            const ctx = makeContext(id, Number.isFinite(qid) ? qid : undefined, controller, cmdMeta);
            const answer = await plugin.query(String(params.text ?? ""), ctx);
            if (Array.isArray(answer)) {
                return JSON.stringify({ rows: answer });
            }
            const obj = answer as
                | {
                      rows?: unknown[];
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
                  }
                | undefined;
            const rows = Array.isArray(obj?.rows) ? obj.rows : [];
            const out: Record<string, unknown> = { rows };
            if (obj?.layout !== undefined) out.layout = obj.layout;
            if (obj?.filter !== undefined) out.filter = obj.filter;
            if (obj?.emptyView !== undefined) out.emptyView = obj.emptyView;
            if (obj?.pagination !== undefined) out.pagination = obj.pagination;
            if (obj?.hero !== undefined) out.hero = obj.hero;
            if (obj?.window !== undefined) out.window = obj.window;
            if (obj?.filters !== undefined) out.filters = obj.filters;
            if (obj?.backdrop !== undefined) out.backdrop = obj.backdrop;
            if (obj?.progress !== undefined) out.progress = obj.progress;
            if (obj?.multiline !== undefined) out.multiline = obj.multiline;
            return JSON.stringify(out);
        }
        case "action": {
            const isMenu = params.origin === "menu";
            const act: { id: string; data?: unknown } = {
                id: String(params.action ?? ""),
                ...(params.data !== undefined ? { data: params.data } : {}),
            };
            if (isMenu) {
                if (typeof plugin.menuAction !== "function") {
                    throw new CapabilityError(-32601, "the plugin has no menuAction handler");
                }
                const outcome = await plugin.menuAction(
                    act,
                    makeMenuContext(id, controller, "action"),
                );
                return JSON.stringify(outcome ?? {});
            }
            if (typeof plugin.action !== "function") {
                throw new CapabilityError(-32601, "the plugin has no action handler");
            }
            const rowArg: { id: string; view?: string } = { id: String(params.row ?? "") };
            if (typeof params.view === "string" && params.view.length > 0) {
                rowArg.view = params.view;
            }
            const cmdMeta =
                typeof params.command === "string" && params.command.length > 0 ? { command: params.command } : undefined;
            const outcome = await plugin.action(rowArg, act, makeContext(id, undefined, controller, cmdMeta));
            return JSON.stringify(outcome ?? {});
        }
        case "command": {
            const cmdId = String(params.command ?? "");
            const named = plugin.commands?.[cmdId];
            const fallback = plugin.command;
            if (typeof named !== "function" && typeof fallback !== "function") {
                throw new CapabilityError(-32601, "the plugin has no command handler");
            }
            const args = Array.isArray(params.args) ? params.args.map(String) : [];
            const trigger = params.trigger === "interval" || params.trigger === "launch" ? params.trigger : "user";
            const ctx = makeContext(id, undefined, controller, { command: cmdId, args, trigger });
            const outcome = await (typeof named === "function" ? named(args, ctx) : fallback!(cmdId, args, ctx));
            return JSON.stringify(outcome ?? {});
        }
        case "submit": {
            if (typeof plugin.submit !== "function") {
                throw new CapabilityError(-32601, "the plugin has no submit handler");
            }
            const values =
                params.values !== null && typeof params.values === "object"
                    ? (params.values as Record<string, unknown>)
                    : {};
            const outcome = await plugin.submit(
                { id: String(params.view ?? "") },
                values,
                makeContext(id, undefined, controller),
            );
            return JSON.stringify(outcome ?? {});
        }
        case "suggest": {
            if (typeof plugin.suggest !== "function") {
                throw new CapabilityError(-32601, "the plugin has no suggest handler");
            }
            const items =
                (await plugin.suggest(
                    { id: String(params.view ?? "") },
                    { id: String(params.field ?? "") },
                    String(params.text ?? ""),
                    makeContext(id, undefined, controller),
                )) ?? [];
            return JSON.stringify({ items: Array.isArray(items) ? items : [] });
        }
        case "menuBar": {
            if (typeof plugin.menuBar !== "function") {
                throw new CapabilityError(-32601, "the plugin has no menuBar handler");
            }
            const reason = typeof params.reason === "string" ? params.reason : "open";
            const outcome = await plugin.menuBar(makeMenuContext(id, controller, reason));
            return JSON.stringify(outcome !== null && typeof outcome === "object" ? outcome : {});
        }
        default:
            throw new CapabilityError(-32601, `method not found: ${method}`);
    }
}
