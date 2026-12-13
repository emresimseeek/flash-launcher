// Runtime-neutral plugin helpers (Web APIs only; no node: imports).
// Vendored into each plugin's flash/ folder and imported as `#flash/helpers`.

import type { Action, AuthToken, Cache, QueryContext, Row } from "./index.d.ts";

/** Pause after typing stops before firing remote search/translation inside the 1 s soft cap. */
export const TYPING_PAUSE_MS = 350;
/** Shorter pause for live autocomplete suggestions so completions arrive between keystrokes. */
export const SUGGEST_PAUSE_MS = 150;
/** Minimum trimmed characters before sending a remote search to protect per-minute quotas. */
export const SEARCH_MIN_CHARS = 2;
/** One-minute RAM memo lifetime for typed search replies, matching plugin idle stop lifetime. */
export const SEARCH_MEMO_MS = 60_000;
/** One-minute RAM memo lifetime for empty-query list replies. */
export const LIST_MEMO_MS = 60_000;
/** Timeout for write/mutation actions matching the sandbox HTTP total cap. */
export const WRITE_TIMEOUT_MS = 15_000;

const DEFAULT_TIMEOUT_MS = 8000;
const ERROR_TITLE_MAX_CHARS = 200;
const MEMO_ENTRIES = 256;
const RETRY_ACTION_ID = "retry";
const SUGGESTIONS_MAX = 10;
const ASCII_PUNCTUATION_RE = /[!"#$%&'()*+,\-./:;<=>?@[\\\]^_`{|}~]/g;

export class HttpError extends Error {
  readonly status: number;

  constructor(status: number, message?: string) {
    super(message ?? `HTTP ${status}`);
    this.name = "HttpError";
    this.status = status;
  }
}

export class SignInRequiredError extends Error {
  readonly code = -32007;

  constructor(message = "Sign-in required") {
    super(message);
    this.name = "SignInRequiredError";
  }
}

export class SuggestionShapeError extends Error {
  constructor(message = "Unexpected OpenSearch suggestions response") {
    super(message);
    this.name = "SuggestionShapeError";
  }
}

export interface PastedCredential {
  readonly token: string | undefined;
  header(token: string): string;
}

export interface SignedInFetchOptions {
  timeoutMs?: number;
  isAuthFailure?: (response: Response, bodyText: string) => boolean;
  retryOnAuthFailure?: boolean;
}

export interface SignedInFetchPastedOptions extends SignedInFetchOptions {
  pasted: PastedCredential;
}

export interface SignedInFetchResult {
  response: Response;
  credential: "signIn" | "token";
}

export interface CredentialInfo {
  readonly kind: CredentialKind;
  readonly scopes?: string[];
  readonly epoch: number;
}

const NONE_CREDENTIAL_MARKER = "n:";
let credentialEpoch = 0;
let lastCredentialMarker: string | undefined;

function nonEmptyToken(token: string | undefined): string | undefined {
  return typeof token === "string" && token.trim().length > 0 ? token : undefined;
}

function signInMarker(token: AuthToken): string {
  const scopes = Array.isArray(token.scopes) ? token.scopes.join("\0") : "";
  return `s:${scopes}\0${token.accessToken}`;
}

function pastedMarker(token: string): string {
  return `t:${token}`;
}

/** Returns the current monotonic in-RAM credential epoch tracked by `credentialKind` and `signedInFetch`. */
export function currentCredentialEpoch(): number {
  return credentialEpoch;
}

function noteCredentialMarker(marker: string): number {
  if (lastCredentialMarker === undefined) {
    lastCredentialMarker = marker;
    if (credentialEpoch === 0) {
      credentialEpoch = 1;
    }
  } else if (lastCredentialMarker !== marker) {
    lastCredentialMarker = marker;
    credentialEpoch += 1;
  }
  return credentialEpoch;
}

function isSignInRequiredError(error: unknown): boolean {
  if (error instanceof SignInRequiredError) {
    return true;
  }
  if (typeof error === "object" && error !== null) {
    const tagged = error as { name?: unknown; code?: unknown; numericCode?: unknown };
    return (
      tagged.name === "SignInRequiredError" ||
      tagged.code === -32007 ||
      tagged.code === "SIGN_IN_REQUIRED" ||
      tagged.numericCode === -32007
    );
  }
  return false;
}

function toSignInRequiredError(error: unknown): SignInRequiredError {
  return error instanceof SignInRequiredError
    ? error
    : new SignInRequiredError(error instanceof Error ? error.message : undefined);
}

function mergeAuthorizationHeader(
  headers: RequestInit["headers"],
  authorizationValue: string,
): Array<[string, string]> {
  const pairs: Array<[string, string]> = [];
  const push = (key: string, value: string): void => {
    if (key.toLowerCase() !== "authorization") {
      pairs.push([key, value]);
    }
  };
  if (headers) {
    if (Array.isArray(headers)) {
      for (const [key, value] of headers) {
        push(key, value);
      }
    } else if (
      typeof headers === "object" &&
      "toPairs" in headers &&
      typeof headers.toPairs === "function"
    ) {
      // BoxHeaders lacks Headers.forEach/entries in QuickJS.
      for (const [key, value] of (headers.toPairs as () => Array<[string, string]>)()) {
        push(key, value);
      }
    } else if (typeof (headers as { forEach?: unknown }).forEach === "function") {
      (headers as Headers).forEach((value, key) => {
        push(key, value);
      });
    } else {
      for (const [key, value] of Object.entries(headers as Record<string, string>)) {
        push(key, value);
      }
    }
  }
  pairs.push(["Authorization", authorizationValue]);
  return pairs;
}

async function readResponseTextForAuthCheck(response: Response): Promise<string> {
  if (response.status === 204 || response.status === 205 || response.status === 304) {
    return "";
  }
  const target =
    typeof (response as { clone?: unknown }).clone === "function" ? response.clone() : response;
  return typeof target.text === "function" ? await target.text() : "";
}

async function fetchAuthToken(ctx: Pick<QueryContext, "auth">, refresh: boolean): Promise<AuthToken> {
  try {
    return refresh ? await ctx.auth.token({ refresh: true }) : await ctx.auth.token();
  } catch (error) {
    if (isSignInRequiredError(error)) {
      throw toSignInRequiredError(error);
    }
    throw error;
  }
}

async function checkAuthFailure(
  response: Response,
  isAuthFailure: ((response: Response, bodyText: string) => boolean) | undefined,
): Promise<boolean> {
  if (!isAuthFailure) {
    return response.status === 401;
  }
  const bodyText = await readResponseTextForAuthCheck(response);
  return isAuthFailure(response, bodyText);
}

/**
 * Inspects the active credential (`"signIn"`, `"token"`, or `"none"`) without returning secrets
 * and advances an in-RAM monotonic `epoch` whenever the active credential changes.
 */
export async function credentialKind(
  ctx: Pick<QueryContext, "auth">,
  pastedToken?: string,
): Promise<CredentialInfo> {
  try {
    const token = await fetchAuthToken(ctx, false);
    const epoch = noteCredentialMarker(signInMarker(token));
    return {
      kind: "signIn",
      scopes: Array.isArray(token.scopes) ? [...token.scopes] : [],
      epoch,
    };
  } catch (error) {
    if (!isSignInRequiredError(error)) {
      throw error;
    }
    const token = nonEmptyToken(pastedToken);
    if (token !== undefined) {
      const epoch = noteCredentialMarker(pastedMarker(token));
      return { kind: "token", epoch };
    }
    const epoch = noteCredentialMarker(NONE_CREDENTIAL_MARKER);
    return { kind: "none", epoch };
  }
}

/**
 * Fetches an authenticated endpoint with `Authorization: Bearer <accessToken>`, retrying once
 * with `ctx.auth.token({ refresh: true })` when `isAuthFailure` (default HTTP 401) triggers and
 * `retryOnAuthFailure !== false`. When `pasted` is supplied, falls back to `pasted.header(token)`
 * on `SignInRequiredError` (initial or after a failed refresh when `retryOnAuthFailure !== false`)
 * and resolves with `{ response, credential }`. Throws `SignInRequiredError` when no credential
 * succeeds; never hides `NETWORK`, `BUSY`, or `AbortError`.
 */
export function signedInFetch(
  ctx: Pick<QueryContext, "signal" | "auth">,
  url: string | URL,
  init: RequestInit | undefined,
  options: SignedInFetchPastedOptions,
): Promise<SignedInFetchResult>;
export function signedInFetch(
  ctx: Pick<QueryContext, "signal" | "auth">,
  url: string | URL,
  init?: RequestInit,
  options?: SignedInFetchOptions & { pasted?: undefined },
): Promise<Response>;
export async function signedInFetch(
  ctx: Pick<QueryContext, "signal" | "auth">,
  url: string | URL,
  init: RequestInit = {},
  options?: SignedInFetchOptions & { pasted?: PastedCredential },
): Promise<Response | SignedInFetchResult> {
  const pasted = options?.pasted;
  const pastedToken = nonEmptyToken(pasted?.token);
  const wrap = (response: Response, credential: "signIn" | "token"): Response | SignedInFetchResult =>
    pasted !== undefined ? { response, credential } : response;

  const sendWithAuthHeader = (headerValue: string): Promise<Response> =>
    fetchWithTimeout(
      url,
      { ...init, headers: mergeAuthorizationHeader(init.headers, headerValue) },
      ctx,
      options?.timeoutMs,
    );

  const sendWithPasted = async (token: string): Promise<SignedInFetchResult> => {
    noteCredentialMarker(pastedMarker(token));
    const response = await sendWithAuthHeader(pasted!.header(token));
    return { response, credential: "token" };
  };

  const handleSignInRequired = async (error: unknown): Promise<SignedInFetchResult> => {
    if (isSignInRequiredError(error)) {
      if (pasted !== undefined && pastedToken !== undefined) {
        return sendWithPasted(pastedToken);
      }
      noteCredentialMarker(NONE_CREDENTIAL_MARKER);
    }
    throw error;
  };

  let initialToken: AuthToken;
  try {
    initialToken = await fetchAuthToken(ctx, false);
  } catch (error) {
    return await handleSignInRequired(error);
  }

  noteCredentialMarker(signInMarker(initialToken));
  const first = await sendWithAuthHeader(`Bearer ${initialToken.accessToken}`);
  if (!(await checkAuthFailure(first, options?.isAuthFailure))) {
    return wrap(first, "signIn");
  }
  if (options?.retryOnAuthFailure === false) {
    throw new SignInRequiredError();
  }

  let refreshedToken: AuthToken;
  try {
    refreshedToken = await fetchAuthToken(ctx, true);
  } catch (error) {
    return await handleSignInRequired(error);
  }

  noteCredentialMarker(signInMarker(refreshedToken));
  const retried = await sendWithAuthHeader(`Bearer ${refreshedToken.accessToken}`);
  if (await checkAuthFailure(retried, options?.isAuthFailure)) {
    throw new SignInRequiredError();
  }
  return wrap(retried, "signIn");
}

export interface FetchJsonOptions {
  timeoutMs?: number;
  headers?: Record<string, string>;
}

function makeDomError(message: string, name: string): Error {
  return typeof DOMException === "function"
    ? new DOMException(message, name)
    : Object.assign(new Error(message), { name });
}

/**
 * Performs `fetch` with `ctx.signal` cancellation, any caller `init.signal`, and a clearable
 * `timeoutMs` timer (`TimeoutError`). Returns the raw `Response` regardless of HTTP status.
 */
export async function fetchWithTimeout(
  url: string | URL,
  init: RequestInit,
  ctx: Pick<QueryContext, "signal">,
  timeoutMs = DEFAULT_TIMEOUT_MS,
): Promise<Response> {
  const timerController = new AbortController();
  // Use AbortController + setTimeout so mock timers can advance it and clearTimeout releases it.
  const timer = setTimeout(() => {
    timerController.abort(makeDomError(`Request timed out after ${timeoutMs} ms`, "TimeoutError"));
  }, timeoutMs);

  const signals = init.signal
    ? [ctx.signal, init.signal, timerController.signal]
    : [ctx.signal, timerController.signal];
  const signal = AbortSignal.any(signals);
  try {
    return await fetch(url, { ...init, signal });
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Fetches JSON with `ctx.signal` cancellation and a clearable timeout (`TimeoutError`).
 * Throws `HttpError` on any non-2xx HTTP status.
 */
export async function fetchJson<T>(
  url: string | URL,
  ctx: Pick<QueryContext, "signal">,
  options: FetchJsonOptions = {},
): Promise<T> {
  const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
  const response = await fetchWithTimeout(
    url,
    options.headers !== undefined ? { headers: options.headers } : {},
    ctx,
    timeoutMs,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  return (await response.json()) as T;
}

function toAbortError(reason: unknown): Error {
  if (reason instanceof Error && reason.name === "AbortError") {
    return reason;
  }
  return makeDomError("Aborted", "AbortError");
}

/**
 * Waits `ms` milliseconds unless `ctx.signal` aborts first, clearing the timer and rejecting
 * immediately with `AbortError` when cancelled.
 */
export function waitForTypingPause(
  ctx: Pick<QueryContext, "signal">,
  ms = TYPING_PAUSE_MS,
): Promise<void> {
  if (ctx.signal.aborted) {
    return Promise.reject(toAbortError(ctx.signal.reason));
  }
  return new Promise<void>((resolve, reject) => {
    const onAbort = () => {
      clearTimeout(timer);
      ctx.signal.removeEventListener("abort", onAbort);
      reject(toAbortError(ctx.signal.reason));
    };
    const timer = setTimeout(() => {
      ctx.signal.removeEventListener("abort", onAbort);
      resolve();
    }, ms);
    ctx.signal.addEventListener("abort", onAbort);
  });
}

function escapeMarkdownLine(line: string): string {
  const escaped = line.replace(ASCII_PUNCTUATION_RE, "\\$&");
  // Convert leading spaces/tabs on non-blank lines to NBSP so 4+ spaces or tabs keep indentation
  // without triggering CommonMark indented code blocks.
  return escaped.replace(/^[ \t]+/, (indent) => indent.replace(/[ \t]/g, "\u00A0"));
}

/**
 * Converts arbitrary plain text into CommonMark that renders the exact literal text:
 * escapes every ASCII punctuation character, turns intra-paragraph newlines into backslash hard
 * breaks, preserves leading indentation safely, and keeps blank/whitespace lines as paragraph breaks.
 */
export function markdownFromPlainText(text: string): string {
  const normalized = text.replace(/\r\n?/g, "\n");
  const lines = normalized.split("\n");
  const out: string[] = [];
  for (let i = 0; i < lines.length; i += 1) {
    const raw = lines[i]!;
    if (raw.trim().length === 0) {
      out.push("");
      continue;
    }
    const escaped = escapeMarkdownLine(raw);
    const next = i + 1 < lines.length ? lines[i + 1] : undefined;
    if (next !== undefined && next.trim().length > 0) {
      out.push(`${escaped}\\`);
    } else {
      out.push(escaped);
    }
  }
  return out.join("\n");
}

/**
 * Parses `Retry-After` (delta-seconds or RFC 9110 HTTP-date) relative to `nowMs`.
 * Returns `undefined` when absent or unparseable.
 */
export function retryAfterMs(
  response: { headers: { get(name: string): string | null } },
  nowMs = Date.now(),
): number | undefined {
  const raw = response.headers.get("retry-after")?.trim();
  if (!raw) {
    return undefined;
  }
  if (/^\d+$/.test(raw)) {
    const seconds = Number(raw);
    const ms = seconds * 1000;
    return Number.isFinite(ms) ? ms : undefined;
  }
  if (/^[+-]?\d+(?:\.\d+)?$/.test(raw)) {
    return undefined;
  }
  const timestamp = Date.parse(raw);
  if (Number.isNaN(timestamp)) {
    return undefined;
  }
  return Math.max(0, timestamp - nowMs);
}

export type BudgetCheckResult = { ok: true } | { ok: false; readyAtMs: number };

export interface RequestBudgetHandle {
  take(nowMs?: number): BudgetCheckResult;
}

export interface RequestBudgetConstructor {
  new (count: number, windowMs: number): RequestBudgetHandle;
  (count: number, windowMs: number): RequestBudgetHandle;
}

function createRequestBudget(count: number, windowMs: number): RequestBudgetHandle {
  const limit = Math.max(0, Math.trunc(count));
  const stamps: number[] = [];
  return {
    take(nowMs = Date.now()): BudgetCheckResult {
      const cutoff = nowMs - windowMs;
      while (stamps.length > 0 && stamps[0]! <= cutoff) {
        stamps.shift();
      }
      if (limit <= 0) {
        return { ok: false, readyAtMs: nowMs + Math.max(0, windowMs) };
      }
      if (stamps.length >= limit) {
        return { ok: false, readyAtMs: stamps[0]! + windowMs };
      }
      stamps.push(nowMs);
      return { ok: true };
    },
  };
}

/**
 * Rolling in-memory request budget keeping at most `count` timestamps over `windowMs`.
 * Callable with or without `new`.
 */
export const RequestBudget: RequestBudgetConstructor =
  createRequestBudget as RequestBudgetConstructor;

export type QueryParamScalar = string | number | boolean;
export type QueryParamValue = QueryParamScalar | readonly QueryParamScalar[] | undefined;

/**
 * Encodes a deterministic `?k=v&...` query string using `encodeURIComponent`, keeping the given
 * key order, repeating keys for array values, and skipping `undefined`.
 */
export function queryString(params: Record<string, QueryParamValue>): string {
  const parts: string[] = [];
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined) {
      continue;
    }
    const encodedKey = encodeURIComponent(key);
    if (Array.isArray(value)) {
      for (const item of value) {
        if (item !== undefined) {
          parts.push(`${encodedKey}=${encodeURIComponent(String(item))}`);
        }
      }
    } else {
      parts.push(`${encodedKey}=${encodeURIComponent(String(value))}`);
    }
  }
  return parts.length === 0 ? "" : `?${parts.join("&")}`;
}

export type CredentialKind = "signIn" | "token" | "none";

export type Failure =
  | { kind: "signInRequired"; detail?: string }
  | { kind: "tokenRefused" }
  | { kind: "noAccess"; detail?: string }
  | { kind: "rateLimited"; readyAtMs?: number }
  | { kind: "unavailable" }
  | { kind: "offline" }
  | { kind: "notFound" }
  | { kind: "refused" };

interface StatusWithOptionalHeaders {
  status: number;
  headers?: { get(name: string): string | null };
}

function isStatusCarrier(value: unknown): value is StatusWithOptionalHeaders {
  return (
    typeof value === "object" &&
    value !== null &&
    "status" in value &&
    typeof (value as { status?: unknown }).status === "number"
  );
}

function failureFromStatus(
  status: number,
  headers: { get(name: string): string | null } | undefined,
  nowMs: number,
): Failure {
  if (status === 401) {
    return { kind: "tokenRefused" };
  }
  if (status === 403) {
    return { kind: "noAccess" };
  }
  if (status === 404) {
    return { kind: "notFound" };
  }
  if (status === 429) {
    const waitMs = headers ? retryAfterMs({ headers }, nowMs) : undefined;
    return waitMs !== undefined
      ? { kind: "rateLimited", readyAtMs: nowMs + waitMs }
      : { kind: "rateLimited" };
  }
  if (status >= 500 && status <= 599) {
    return { kind: "unavailable" };
  }
  return { kind: "refused" };
}

/**
 * Maps an HTTP response or thrown error onto the shared failure taxonomy relative to `nowMs`.
 */
export function failureOf(errorOrResponse: unknown, nowMs = Date.now()): Failure {
  if (isSignInRequiredError(errorOrResponse)) {
    return { kind: "signInRequired" };
  }
  if (isStatusCarrier(errorOrResponse)) {
    return failureFromStatus(errorOrResponse.status, errorOrResponse.headers, nowMs);
  }
  if (errorOrResponse instanceof Error) {
    if (errorOrResponse.name === "TimeoutError") {
      return { kind: "unavailable" };
    }
    const maybeCode = (errorOrResponse as { code?: unknown }).code;
    if (maybeCode === "DENIED") {
      return { kind: "refused" };
    }
    if (maybeCode === "QUOTA") {
      return { kind: "rateLimited" };
    }
    if (maybeCode === "NETWORK" || errorOrResponse instanceof TypeError) {
      return { kind: "offline" };
    }
    if (errorOrResponse.name === "Error" || errorOrResponse.name === "NetworkError") {
      return { kind: "offline" };
    }
  }
  return { kind: "offline" };
}

/**
 * Formats a `Failure` into a standard display row for the named `service`.
 */
export function failureRow(
  service: string,
  failure: Failure,
  nowMs = Date.now(),
  credential: CredentialKind = "token",
): Row {
  const retryAction: Action = { kind: "run", id: RETRY_ACTION_ID, title: "Retry" };
  switch (failure.kind) {
    case "signInRequired":
      if (credential === "none") {
        return {
          id: "error",
          title: `Sign in to ${service}`,
          subtitle: failure.detail ?? "Open settings to sign in",
          actions: [{ kind: "openSettings", title: "Open Settings" }],
        };
      }
      return {
        id: "error",
        title: `Sign in to ${service} again`,
        subtitle: failure.detail ?? "Your sign-in ended or was revoked",
        actions: [{ kind: "openSettings", title: "Open Settings" }, retryAction],
      };
    case "tokenRefused":
      if (credential === "none") {
        return {
          id: "error",
          title: `Sign in to ${service}`,
          subtitle: "Open settings to sign in",
          actions: [{ kind: "openSettings", title: "Open Settings" }],
        };
      }
      if (credential === "signIn") {
        return {
          id: "error",
          title: `Sign in to ${service} again`,
          subtitle: "Your sign-in ended or was revoked",
          actions: [{ kind: "openSettings", title: "Open Settings" }, retryAction],
        };
      }
      return {
        id: "error",
        title: `${service} refused the token`,
        subtitle: "Paste a new token in settings",
        actions: [{ kind: "openSettings", title: "Open Settings" }, retryAction],
      };
    case "noAccess":
      return {
        id: "error",
        title: `No access in ${service}`,
        subtitle:
          failure.detail ??
          (credential === "signIn"
            ? "Check what your sign-in can access"
            : credential === "none"
              ? "Open settings to sign in"
              : "Check what this token can access"),
        actions: [{ kind: "openSettings", title: "Open Settings" }, retryAction],
      };
    case "rateLimited": {
      const subtitle =
        failure.readyAtMs !== undefined
          ? `Ready in ${Math.max(1, Math.ceil((failure.readyAtMs - nowMs) / 1000))} s`
          : "Try again in a moment";
      return {
        id: "error",
        title: `${service} asks to wait`,
        subtitle,
        actions: [retryAction],
      };
    }
    case "unavailable":
      return {
        id: "error",
        title: `${service} is not answering`,
        subtitle: "Try again in a moment",
        actions: [retryAction],
      };
    case "offline":
      return {
        id: "error",
        title: `Can't reach ${service}`,
        subtitle: "Check your connection",
        actions: [retryAction],
      };
    case "notFound":
      return {
        id: "error",
        title: `Not found in ${service}`,
        subtitle: "It may have been deleted or moved",
        actions: [retryAction],
      };
    case "refused":
      return {
        id: "error",
        title: `${service} did not accept this`,
        subtitle: `Open it in ${service} to see why`,
        actions: [retryAction],
      };
  }
}

/**
 * Parses an OpenSearch Suggestions 1.1 tuple `[query, completions, ...]`, trimming entries,
 * dropping empty strings, and capping at 10 results. Throws `SuggestionShapeError` on bad shape.
 */
export function readSuggestions(body: unknown): string[] {
  if (!Array.isArray(body) || body.length < 2 || typeof body[0] !== "string") {
    throw new SuggestionShapeError();
  }
  const completions = body[1];
  if (!Array.isArray(completions) || !completions.every((entry) => typeof entry === "string")) {
    throw new SuggestionShapeError();
  }
  const out: string[] = [];
  for (const item of completions) {
    const trimmed = item.trim();
    if (trimmed.length === 0) {
      continue;
    }
    out.push(trimmed);
    if (out.length >= SUGGESTIONS_MAX) {
      break;
    }
  }
  return out;
}

export type OpensIn = "Flash" | "Browser" | "panel" | "browser";

/**
 * Builds the three standard URL actions: primary open target, alternate open target, and Copy URL.
 */
export function linkActions(url: string, title?: string, opensIn: OpensIn = "Browser"): Action[] {
  const preferPanel = opensIn === "Flash" || opensIn === "panel";
  const primaryTarget = preferPanel ? "panel" : "browser";
  const altTarget = preferPanel ? "browser" : "panel";
  const defaultPrimary = preferPanel ? "Open in Flash" : "Open in Browser";
  const altTitle = preferPanel ? "Open in Browser" : "Open in Flash";
  return [
    {
      kind: "openUrl",
      title: title && title.length > 0 ? title : defaultPrimary,
      url,
      target: primaryTarget,
    },
    {
      kind: "openUrl",
      title: altTitle,
      url,
      target: altTarget,
    },
    {
      kind: "copyText",
      title: "Copy URL",
      text: url,
    },
  ];
}

function cutChars(text: string, maxChars: number): string {
  const chars = Array.from(text);
  if (chars.length <= maxChars) {
    return text;
  }
  return chars.slice(0, maxChars).join("");
}

/**
 * Builds a single error row with Retry (`run` id `"retry"`) and Copy Error (`copyText`) actions.
 */
export function errorRow(error: unknown, id = "error"): Row {
  const raw = error instanceof Error ? error.message : String(error);
  const message = cutChars(raw || "Unknown error", ERROR_TITLE_MAX_CHARS);
  return {
    id,
    title: message,
    actions: [
      { kind: "run", id: RETRY_ACTION_ID, title: "Retry" },
      { kind: "copyText", title: "Copy Error", text: message },
    ],
  };
}

/**
 * Returns true when an action invocation is the Retry action created by `errorRow`.
 */
export function isRetry(action: Pick<Extract<Action, { kind: "run" }>, "id"> | { id: string }): boolean {
  return action.id === RETRY_ACTION_ID;
}

export interface MemoHandle<T> {
  (key: string): Promise<T>;
  clear(): void;
}

/**
 * In-memory TTL cache keyed by string, bounded to 256 entries (FIFO eviction), optionally backed by
 * `ctx.cache` for persistence across process restarts. Rejections are never cached.
 */
export function memo<T>(
  ttlMs: number,
  load: (key: string) => Promise<T>,
  persisted?: Pick<Cache, "get" | "set">,
): MemoHandle<T> {
  const cache = new Map<string, { value: T; expiresAt: number }>();
  const lookup = async (key: string): Promise<T> => {
    const now = Date.now();
    const hit = cache.get(key);
    if (hit !== undefined && now < hit.expiresAt) {
      return hit.value;
    }
    if (hit !== undefined) {
      cache.delete(key);
    }
    if (persisted !== undefined) {
      const raw = await persisted.get(key);
      if (raw !== undefined) {
        try {
          const entry = JSON.parse(raw) as { value: T; expiresAt: number };
          if (Date.now() < entry.expiresAt) {
            cache.set(key, entry);
            return entry.value;
          }
        } catch {
          // Ignore malformed persisted entry and reload.
        }
      }
    }
    const value = await load(key);
    const expiresAt = Date.now() + ttlMs;
    if (cache.size >= MEMO_ENTRIES) {
      const oldest = cache.keys().next().value;
      if (oldest !== undefined) {
        cache.delete(oldest);
      }
    }
    cache.set(key, { value, expiresAt });
    if (persisted !== undefined) {
      await persisted.set(key, JSON.stringify({ value, expiresAt }));
    }
    return value;
  };
  return Object.assign(lookup, {
    clear(): void {
      cache.clear();
    },
  });
}

const FOLD_SPECIAL_CHARS: Record<string, string> = {
  "\u0131": "i",
  "\u0130": "i",
  "\u00df": "ss",
  "\u1e9e": "ss",
  "\u00f8": "o",
  "\u00d8": "o",
  "\u0142": "l",
  "\u0141": "l",
  "\u0111": "d",
  "\u0110": "d",
  "\u00e6": "ae",
  "\u00c6": "ae",
  "\u0153": "oe",
  "\u0152": "oe",
};

const FOLD_LATIN_FALLBACK: Record<string, string> = {
  ...FOLD_SPECIAL_CHARS,
  "\u00e0": "a", "\u00e1": "a", "\u00e2": "a", "\u00e3": "a", "\u00e4": "a", "\u00e5": "a",
  "\u00c0": "a", "\u00c1": "a", "\u00c2": "a", "\u00c3": "a", "\u00c4": "a", "\u00c5": "a",
  "\u00e7": "c", "\u00c7": "c",
  "\u00e8": "e", "\u00e9": "e", "\u00ea": "e", "\u00eb": "e",
  "\u00c8": "e", "\u00c9": "e", "\u00ca": "e", "\u00cb": "e",
  "\u011f": "g", "\u011e": "g",
  "\u00ec": "i", "\u00ed": "i", "\u00ee": "i", "\u00ef": "i",
  "\u00cc": "i", "\u00cd": "i", "\u00ce": "i", "\u00cf": "i",
  "\u00f1": "n", "\u00d1": "n",
  "\u00f2": "o", "\u00f3": "o", "\u00f4": "o", "\u00f5": "o", "\u00f6": "o",
  "\u00d2": "o", "\u00d3": "o", "\u00d4": "o", "\u00d5": "o", "\u00d6": "o",
  "\u015f": "s", "\u015e": "s",
  "\u00f9": "u", "\u00fa": "u", "\u00fb": "u", "\u00fc": "u",
  "\u00d9": "u", "\u00da": "u", "\u00db": "u", "\u00dc": "u",
  "\u00fd": "y", "\u00ff": "y", "\u00dd": "y",
};

const COMBINING_MARKS_RE = /[\u0300-\u036f\u1ab0-\u1aff\u1dc0-\u1dff\u20d0-\u20ff\ufe20-\ufe2f]/g;
const SPECIAL_FOLD_RE = /[\u0131\u0130\u00df\u1e9e\u00f8\u00d8\u0142\u0141\u0111\u0110\u00e6\u00c6\u0153\u0152]/g;
const LATIN_FALLBACK_RE = /[^\x00-\x7f]/g;

/**
 * Folds case, combining marks, and Turkish/European special letters (`ı`, `İ`, `ğ`, `ş`, `ç`,
 * `ö`, `ü`, `ß`) for accent- and case-insensitive substring matching without `Intl`.
 */
export function foldForMatch(text: string): string {
  const preFolded = text.replace(SPECIAL_FOLD_RE, (ch) => FOLD_SPECIAL_CHARS[ch] ?? ch);
  if (typeof (preFolded as { normalize?: unknown }).normalize === "function") {
    return preFolded.normalize("NFKD").replace(COMBINING_MARKS_RE, "").toLowerCase();
  }
  return preFolded
    .replace(LATIN_FALLBACK_RE, (ch) => FOLD_LATIN_FALLBACK[ch] ?? ch)
    .replace(COMBINING_MARKS_RE, "")
    .toLowerCase();
}
