// Keyless Google Translate route (GET up to 2048 URL bytes, POST form body above).

import type { QueryContext } from "#flash";
import { fetchWithTimeout, queryString } from "#flash/helpers";

import { utf8ByteLength } from "./chunks.ts";
import type { RouteOutcome, TranslateRoute, Translation } from "./route.ts";

const KEYLESS_HOST = "translate.google.com";
const KEYLESS_ENDPOINT = `https://${KEYLESS_HOST}/translate_a/single`;
/** Requests whose GET URL exceeds 2048 bytes switch to POST form encoding without `q` in the URL. */
export const KEYLESS_GET_URL_BYTES = 2048;

const BASIC_ENTITIES: Record<string, string> = {
  "&amp;": "&",
  "&lt;": "<",
  "&gt;": ">",
  "&quot;": "\"",
  "&#39;": "'",
};

/** Decodes basic HTML entities in a single pass so `&amp;lt;` decodes to `&lt;`, never `<`. */
export function decodeBasicEntities(input: string): string {
  return input.replace(/&(amp|lt|gt|quot|#39);/g, (entity) => BASIC_ENTITIES[entity] ?? entity);
}

function extractCorrection(rawField: unknown): string | undefined {
  if (!Array.isArray(rawField)) {
    return undefined;
  }
  if (typeof rawField[1] === "string") {
    const clean = decodeBasicEntities(rawField[1].replace(/<[^>]*>/g, "")).trim();
    if (clean.length > 0) {
      return clean;
    }
  }
  if (typeof rawField[0] === "string") {
    const clean = decodeBasicEntities(rawField[0].replace(/<[^>]*>/g, "")).trim();
    if (clean.length > 0) {
      return clean;
    }
  }
  return undefined;
}

/** Validates and parses the `translate_a/single` array shape (`undefined` on unknown shape). */
export function parseKeylessBody(body: unknown): Translation | undefined {
  if (!Array.isArray(body) || !Array.isArray(body[0]) || typeof body[2] !== "string") {
    return undefined;
  }
  const detected = body[2].trim();
  if (detected.length === 0) {
    return undefined;
  }

  let translated = "";
  let textSegments = 0;
  let pronunciation: string | undefined;

  for (const segment of body[0]) {
    if (!Array.isArray(segment)) {
      continue;
    }
    if (typeof segment[0] === "string") {
      translated += segment[0];
      textSegments += 1;
    } else if (pronunciation === undefined) {
      if (typeof segment[2] === "string" && segment[2].trim().length > 0) {
        pronunciation = segment[2].trim();
      } else if (typeof segment[3] === "string" && segment[3].trim().length > 0) {
        pronunciation = segment[3].trim();
      }
    }
  }

  if (textSegments === 0) {
    return undefined;
  }

  const correction = extractCorrection(body[7]);
  return {
    text: translated,
    detected,
    ...(pronunciation !== undefined ? { pronunciation } : {}),
    ...(correction !== undefined ? { correction } : {}),
  };
}

function hostFromUrl(rawUrl: string): string {
  const withoutScheme = rawUrl.replace(/^https?:\/\//i, "");
  const slashIdx = withoutScheme.search(/[/?#]/);
  const authority = slashIdx === -1 ? withoutScheme : withoutScheme.slice(0, slashIdx);
  return authority.split(":")[0]!.toLowerCase();
}

export function createKeylessRoute(): TranslateRoute {
  return {
    routeKind: "keyless",
    async translate(
      chunk: string,
      from: string | "auto",
      to: string,
      ctx: Pick<QueryContext, "signal" | "log">,
      deadlineMs: number,
    ): Promise<RouteOutcome> {
      const baseParams = {
        client: "dict-chrome-ex",
        sl: from,
        tl: to,
        hl: "en",
        dt: ["t", "ld", "qca", "rm"] as const,
        ie: "UTF-8",
        oe: "UTF-8",
      };
      const getUrl = `${KEYLESS_ENDPOINT}${queryString({ ...baseParams, q: chunk })}`;
      const useGet = utf8ByteLength(getUrl) <= KEYLESS_GET_URL_BYTES;
      const requestUrl = useGet ? getUrl : `${KEYLESS_ENDPOINT}${queryString(baseParams)}`;
      const init: RequestInit = useGet
        ? { method: "GET" }
        : {
            method: "POST",
            headers: {
              "Content-Type": "application/x-www-form-urlencoded;charset=UTF-8",
            },
            body: `q=${encodeURIComponent(chunk)}`,
          };

      let response: Response;
      try {
        response = await fetchWithTimeout(requestUrl, init, ctx, Math.max(1, deadlineMs));
      } catch (err) {
        if (ctx.signal.aborted) {
          throw err;
        }
        if (err instanceof Error && err.name === "TimeoutError") {
          ctx.log("warn", "translate keyless outcome=timeout");
          return { kind: "timeout" };
        }
        const code = err instanceof Error ? (err as { code?: unknown }).code : undefined;
        if (code === "CANCELLED") {
          throw err;
        }
        if (code === "DENIED") {
          ctx.log("warn", "translate keyless outcome=refused reason=denied");
          return { kind: "refused" };
        }
        ctx.log("warn", "translate keyless outcome=unreachable");
        return { kind: "unreachable" };
      }

      if (response.url && hostFromUrl(response.url) !== KEYLESS_HOST) {
        ctx.log("warn", "translate keyless outcome=refused reason=redirect");
        return { kind: "refused" };
      }
      if (response.status === 429 || response.status === 403) {
        ctx.log("warn", `translate keyless outcome=refused status=${response.status}`);
        return { kind: "refused" };
      }
      if (response.status >= 500 && response.status <= 599) {
        ctx.log("warn", `translate keyless outcome=unavailable status=${response.status}`);
        return { kind: "unavailable" };
      }
      if (!response.ok) {
        ctx.log("warn", `translate keyless outcome=refused status=${response.status}`);
        return { kind: "refused" };
      }

      const text = await response.text();
      let parsed: unknown;
      try {
        parsed = JSON.parse(text);
      } catch {
        ctx.log("warn", "translate keyless outcome=refused reason=non_json");
        return { kind: "refused" };
      }
      const translation = parseKeylessBody(parsed);
      if (translation === undefined) {
        ctx.log("warn", "translate keyless outcome=refused reason=bad_shape");
        return { kind: "refused" };
      }
      ctx.log("info", `translate keyless outcome=ok status=${response.status}`);
      return { kind: "ok", translation };
    },
  };
}
