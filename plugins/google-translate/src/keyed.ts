// Keyed Google Cloud Translation v2 (Basic NMT) route using header-only authentication.

import type { QueryContext } from "#flash";
import { fetchWithTimeout } from "#flash/helpers";

import type { KeyRefusalReason, RouteOutcome, TranslateRoute } from "./route.ts";

const KEYED_ENDPOINT = "https://translation.googleapis.com/language/translate/v2";

interface RawGoogleError {
  status?: unknown;
  message?: unknown;
  details?: unknown;
  errors?: unknown;
}

function mapReasonString(reason: string): KeyRefusalReason | "rateLimited" | undefined {
  switch (reason) {
    case "API_KEY_INVALID":
      return "invalid";
    case "SERVICE_DISABLED":
      return "apiDisabled";
    case "BILLING_DISABLED":
      return "billingDisabled";
    case "RATE_LIMIT_EXCEEDED":
      return "rateLimited";
    default:
      return undefined;
  }
}

function classifyErrorPayload(status: number, body: unknown): RouteOutcome {
  const errObj =
    typeof body === "object" && body !== null && "error" in body
      ? ((body as { error?: unknown }).error as RawGoogleError | undefined)
      : undefined;

  if (errObj && Array.isArray(errObj.details)) {
    for (const detail of errObj.details) {
      if (typeof detail !== "object" || detail === null) {
        continue;
      }
      const d = detail as Record<string, unknown>;
      const typeUrl = typeof d["@type"] === "string" ? d["@type"] : "";
      const domain = typeof d["domain"] === "string" ? d["domain"] : "";
      const reason = typeof d["reason"] === "string" ? d["reason"] : "";
      if (typeUrl.endsWith("google.rpc.ErrorInfo") && domain === "googleapis.com") {
        const mapped = mapReasonString(reason);
        if (mapped === "rateLimited") {
          return { kind: "keyLimited" };
        }
        if (mapped !== undefined) {
          return { kind: "keyRefused", why: mapped };
        }
      }
    }
  }

  if (errObj && errObj.status === "RESOURCE_EXHAUSTED") {
    return { kind: "keyLimited" };
  }

  if (errObj && Array.isArray(errObj.errors)) {
    for (const item of errObj.errors) {
      if (typeof item !== "object" || item === null) {
        continue;
      }
      const reason = String((item as { reason?: unknown }).reason ?? "").toLowerCase();
      if (
        reason.includes("dailylimitexceeded") ||
        reason.includes("userratelimitexceeded") ||
        reason.includes("ratelimitexceeded")
      ) {
        return { kind: "keyLimited" };
      }
      if (reason.includes("accessnotconfigured")) {
        return { kind: "keyRefused", why: "apiDisabled" };
      }
    }
  }

  if (status === 403 && errObj && typeof errObj.message === "string") {
    const lower = errObj.message.toLowerCase();
    if (lower.includes("has not been used") || lower.includes("is disabled")) {
      return { kind: "keyRefused", why: "apiDisabled" };
    }
  }

  if (status === 429) {
    return { kind: "keyLimited" };
  }
  if (status >= 500 && status <= 599) {
    return { kind: "unavailable" };
  }
  if (status === 401 || status === 403) {
    return { kind: "keyRefused", why: "forbidden" };
  }
  return { kind: "keyRefused", why: "forbidden" };
}

export function createKeyedRoute(apiKey: string): TranslateRoute {
  return {
    routeKind: "keyed",
    async translate(
      chunk: string,
      from: string | "auto",
      to: string,
      ctx: Pick<QueryContext, "signal" | "log">,
      deadlineMs: number,
    ): Promise<RouteOutcome> {
      const payload: Record<string, string> = {
        q: chunk,
        target: to,
        format: "text",
      };
      if (from !== "auto") {
        payload["source"] = from;
      }

      let response: Response;
      try {
        response = await fetchWithTimeout(
          KEYED_ENDPOINT,
          {
            method: "POST",
            headers: {
              "X-goog-api-key": apiKey,
              "Content-Type": "application/json; charset=utf-8",
            },
            body: JSON.stringify(payload),
          },
          ctx,
          Math.max(1, deadlineMs),
        );
      } catch (err) {
        if (ctx.signal.aborted) {
          throw err;
        }
        if (err instanceof Error && err.name === "TimeoutError") {
          ctx.log("warn", "translate keyed outcome=timeout");
          return { kind: "timeout" };
        }
        const code = err instanceof Error ? (err as { code?: unknown }).code : undefined;
        if (code === "CANCELLED") {
          throw err;
        }
        ctx.log("warn", "translate keyed outcome=unreachable");
        return { kind: "unreachable" };
      }

      const rawText = await response.text();
      let json: unknown;
      try {
        json = JSON.parse(rawText);
      } catch {
        ctx.log("warn", `translate keyed outcome=unavailable status=${response.status}`);
        return response.status >= 500 || response.ok
          ? { kind: "unavailable" }
          : classifyErrorPayload(response.status, undefined);
      }

      if (!response.ok) {
        const outcome = classifyErrorPayload(response.status, json);
        ctx.log("warn", `translate keyed outcome=${outcome.kind} status=${response.status}`);
        return outcome;
      }

      const first = (json as { data?: { translations?: unknown[] } } | undefined)?.data
        ?.translations?.[0] as { translatedText?: unknown; detectedSourceLanguage?: unknown } | undefined;
      if (!first || typeof first.translatedText !== "string") {
        ctx.log("warn", "translate keyed outcome=unavailable reason=bad_shape");
        return { kind: "unavailable" };
      }
      const detected =
        typeof first.detectedSourceLanguage === "string" && first.detectedSourceLanguage.length > 0
          ? first.detectedSourceLanguage
          : from;
      ctx.log("info", `translate keyed outcome=ok status=${response.status}`);
      return {
        kind: "ok",
        translation: {
          text: first.translatedText,
          detected,
        },
      };
    },
  };
}
