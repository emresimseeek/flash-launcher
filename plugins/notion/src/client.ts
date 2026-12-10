// Notion REST client, bearer auth seam, parent page-ID parser, and error taxonomy mapping.

import type { QueryContext } from "#flash";
import {
  type CredentialKind,
  type Failure,
  failureOf,
  retryAfterMs,
  signedInFetch,
} from "#flash/helpers";

import { NOTION_API_BASE, NOTION_VERSION, READ_TIMEOUT_MS } from "./limits.ts";

export interface NotionRichText {
  readonly plain_text?: unknown;
  readonly text?: { readonly content?: unknown };
}

export interface NotionObject {
  readonly object: "page" | "data_source" | "database" | string;
  readonly id: string;
  readonly url?: string | null;
  readonly last_edited_time?: string | null;
  readonly created_time?: string | null;
  readonly parent?: { readonly type?: string; readonly page_id?: string; readonly database_id?: string; readonly workspace?: boolean } | null;
  readonly icon?: { readonly type?: unknown; readonly emoji?: unknown } | null;
  readonly properties?: Record<string, { readonly type?: unknown; readonly title?: unknown }>;
  readonly title?: unknown;
}

export interface NotionSearchResponse {
  readonly results?: NotionObject[];
}

export interface NotionMarkdownResponse {
  readonly id?: string;
  readonly markdown?: string;
  readonly truncated?: boolean;
}

export interface NotionSelfResponse {
  readonly bot?: {
    readonly owner?: {
      readonly type?: unknown;
    };
  };
}

export type NotionOutcome<T> =
  | { readonly ok: true; readonly data: T; readonly credential: "signIn" | "token" }
  | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind };

const UUID_RE = /^([0-9a-f]{8})-([0-9a-f]{4})-([0-9a-f]{4})-([0-9a-f]{4})-([0-9a-f]{12})$/i;
const HEX32_RE = /^([0-9a-f]{32})$/i;
const URL_RE = /^https?:\/\/[^/]+\/(.+)$/i;

function formatUuid(hex32: string): string {
  const lower = hex32.toLowerCase();
  return `${lower.slice(0, 8)}-${lower.slice(8, 12)}-${lower.slice(12, 16)}-${lower.slice(16, 20)}-${lower.slice(20)}`;
}

/** Formats the `Authorization` header for Notion tokens. */
export function authHeader(token: string): string {
  return `Bearer ${token}`;
}

/**
 * Extracts a canonical dashed UUID from a Notion 32-hex ID, dashed UUID, or Notion page URL.
 * Returns `undefined` for empty or unrecognized input.
 */
export function pageIdFrom(raw: string): string | undefined {
  const trimmed = raw.trim();
  if (trimmed.length === 0) {
    return undefined;
  }
  const uuidMatch = UUID_RE.exec(trimmed);
  if (uuidMatch) {
    return trimmed.toLowerCase();
  }
  if (HEX32_RE.test(trimmed)) {
    return formatUuid(trimmed);
  }
  const urlMatch = URL_RE.exec(trimmed);
  if (!urlMatch) {
    return undefined;
  }
  const pathOnly = urlMatch[1]!.split("#")[0]!.split("?")[0]!;
  const segments = pathOnly.split("/").filter((seg) => seg.length > 0);
  const last = segments.length > 0 ? segments[segments.length - 1]! : "";
  const segUuid = /(?:^|-)([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/i.exec(
    last,
  );
  if (segUuid) {
    return segUuid[1]!.toLowerCase();
  }
  const segHex = /(?:^|-)([0-9a-f]{32})$/i.exec(last);
  if (segHex) {
    return formatUuid(segHex[1]!);
  }
  return undefined;
}

export function isAbortError(err: unknown, signal: AbortSignal): boolean {
  if (signal.aborted) {
    return true;
  }
  return (
    err instanceof Error &&
    (err.name === "AbortError" || (err as { code?: unknown }).code === "CANCELLED")
  );
}

function isNotionAuthFailure(response: Response, bodyText: string): boolean {
  if (response.status === 401) {
    return true;
  }
  if (!bodyText) {
    return false;
  }
  try {
    const parsed = JSON.parse(bodyText) as { code?: unknown };
    return parsed.code === "unauthorized";
  } catch {
    return false;
  }
}

interface NotionErrorBody {
  readonly code?: unknown;
  readonly additional_data?: {
    readonly rate_limit_reason?: unknown;
    readonly retry_after?: unknown;
  };
}

function defaultNoAccessDetail(credential: "signIn" | "token", previewNoAccess: boolean): string {
  if (previewNoAccess) {
    return credential === "signIn"
      ? "Flash can't read this page's content"
      : "The token can't read this page's content";
  }
  return credential === "signIn"
    ? "Check which pages are shared with Flash"
    : "Check which pages are shared with this token";
}

function classifyNotionError(
  response: { status: number; headers: { get(name: string): string | null } },
  body: NotionErrorBody | undefined,
  nowMs: number,
  credential: "signIn" | "token",
  previewNoAccess: boolean,
): Failure {
  const code = typeof body?.code === "string" ? body.code : "";
  const reason =
    typeof body?.additional_data?.rate_limit_reason === "string"
      ? body.additional_data.rate_limit_reason
      : "";

  if (code === "public_api_request_blocked" || reason === "public_api_request_blocked") {
    return { kind: "noAccess", detail: "Retrying won't help" };
  }
  if (code === "unauthorized" || response.status === 401) {
    return { kind: "tokenRefused" };
  }
  if (code === "restricted_resource" || response.status === 403) {
    return { kind: "noAccess", detail: defaultNoAccessDetail(credential, previewNoAccess) };
  }
  if (response.status === 529) {
    return { kind: "unavailable" };
  }
  if (response.status === 429 || code === "rate_limited") {
    const headerWait = retryAfterMs(response, nowMs);
    const bodyWaitSecs =
      typeof body?.additional_data?.retry_after === "number" &&
      Number.isFinite(body.additional_data.retry_after)
        ? Math.max(0, body.additional_data.retry_after * 1000)
        : undefined;
    const waitMs = headerWait ?? bodyWaitSecs;
    return waitMs !== undefined
      ? { kind: "rateLimited", readyAtMs: nowMs + waitMs }
      : { kind: "rateLimited" };
  }
  if (code === "object_not_found" || response.status === 404) {
    return { kind: "notFound" };
  }
  return failureOf(response, nowMs);
}

export interface NotionRequestOptions {
  readonly pastedToken: string;
  readonly fallbackCredential?: CredentialKind;
  readonly body?: unknown;
  readonly timeoutMs?: number;
  readonly previewNoAccess?: boolean;
  readonly retryOnAuthFailure?: boolean;
}

export async function notionRequest<T>(
  operation: string,
  method: "GET" | "POST",
  pathAndQuery: string,
  ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  options: NotionRequestOptions,
): Promise<NotionOutcome<T>> {
  const headers: Record<string, string> = {
    "Notion-Version": NOTION_VERSION,
  };
  let serializedBody: string | undefined;
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
    serializedBody = JSON.stringify(options.body);
  }

  let response: Response;
  let credential: "signIn" | "token";
  try {
    const res = await signedInFetch(
      ctx,
      `${NOTION_API_BASE}${pathAndQuery}`,
      {
        method,
        headers,
        ...(serializedBody !== undefined ? { body: serializedBody } : {}),
      },
      {
        timeoutMs: options.timeoutMs ?? READ_TIMEOUT_MS,
        isAuthFailure: isNotionAuthFailure,
        retryOnAuthFailure: options.retryOnAuthFailure,
        pasted: { token: options.pastedToken, header: authHeader },
      },
    );
    response = res.response;
    credential = res.credential;
  } catch (err) {
    if (isAbortError(err, ctx.signal)) {
      throw err;
    }
    const failure = failureOf(err, Date.now());
    const failCredential: CredentialKind =
      failure.kind === "signInRequired"
        ? options.fallbackCredential === "none"
          ? "none"
          : "signIn"
        : (options.fallbackCredential ?? "signIn");
    ctx.log("warn", `notion op=${operation} outcome=${failure.kind}`);
    return { ok: false, failure, credential: failCredential };
  }

  let parsed: unknown;
  try {
    const raw = await response.text();
    if (raw.length > 0) {
      parsed = JSON.parse(raw);
    }
  } catch {
    const failure = response.ok ? ({ kind: "unavailable" } as const) : failureOf(response, Date.now());
    ctx.log("warn", `notion op=${operation} outcome=${failure.kind} status=${response.status}`);
    return { ok: false, failure, credential };
  }

  if (!response.ok) {
    const errBody =
      typeof parsed === "object" && parsed !== null ? (parsed as NotionErrorBody) : undefined;
    const failure = classifyNotionError(
      response,
      errBody,
      Date.now(),
      credential,
      Boolean(options.previewNoAccess),
    );
    ctx.log("warn", `notion op=${operation} outcome=${failure.kind} status=${response.status}`);
    return { ok: false, failure, credential };
  }

  ctx.log("info", `notion op=${operation} outcome=ok status=${response.status}`);
  return { ok: true, data: parsed as T, credential };
}
