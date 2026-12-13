import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, queryString } from "#flash/helpers";

export const ICONIFY_API_BASE = "https://api.iconify.design";

export type IconCollectionPrefix =
  | "all"
  | "lucide"
  | "heroicons"
  | "tabler"
  | "ph"
  | "simple-icons";

export interface IconCollectionInfo {
  readonly prefix: string;
  readonly name: string;
  readonly author: string;
  readonly license: string;
  readonly height?: number;
  readonly total?: number;
}

export interface IconResult {
  readonly id: string;
  readonly prefix: string;
  readonly name: string;
  readonly svgUrl: string;
  readonly pageUrl: string;
  readonly collection: IconCollectionInfo;
  readonly inlineSvg?: string;
}

export interface IconSearchPayload {
  readonly total: number;
  readonly icons: readonly IconResult[];
}

interface RawIconifySearchResponse {
  readonly icons?: readonly string[];
  readonly total?: number;
  readonly collections?: Record<
    string,
    {
      readonly name?: string;
      readonly total?: number;
      readonly height?: number;
      readonly author?: { readonly name?: string };
      readonly license?: { readonly title?: string; readonly spdx?: string };
    }
  >;
}

interface RawIconifySetResponse {
  readonly width?: number;
  readonly height?: number;
  readonly icons?: Record<
    string,
    {
      readonly body?: string;
      readonly width?: number;
      readonly height?: number;
    }
  >;
}

export function cacheTag(text: string): string {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

export function parseIconId(iconId: string): { prefix: string; name: string } | undefined {
  const sep = iconId.indexOf(":");
  if (sep <= 0 || sep >= iconId.length - 1) {
    return undefined;
  }
  const prefix = iconId.slice(0, sep);
  const name = iconId.slice(sep + 1);
  if (!/^[a-z0-9-]+$/.test(prefix) || !/^[a-z0-9-]+$/.test(name)) {
    return undefined;
  }
  return { prefix, name };
}

export function iconSvgUrl(prefix: string, name: string): string {
  return `${ICONIFY_API_BASE}/${encodeURIComponent(prefix)}/${encodeURIComponent(name)}.svg`;
}

function buildInlineSvg(body: string, width: number, height: number): string | undefined {
  const trimmed = body.trim();
  if (!trimmed || trimmed.length > 16_000 || /<script\b/i.test(trimmed)) {
    return undefined;
  }
  const w = Number.isFinite(width) && width > 0 ? Math.round(width) : 24;
  const h = Number.isFinite(height) && height > 0 ? Math.round(height) : 24;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="24" height="24">${trimmed}</svg>`;
}

export async function searchIconify(
  query: string,
  prefix: IconCollectionPrefix,
  ctx: Pick<QueryContext, "signal">,
): Promise<IconSearchPayload> {
  const url = `${ICONIFY_API_BASE}/search${queryString({
    query,
    limit: 36,
    prefix: prefix === "all" ? undefined : prefix,
  })}`;
  const response = await fetchWithTimeout(
    url,
    { method: "GET", headers: { Accept: "application/json" } },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as RawIconifySearchResponse;
  const rawIcons = Array.isArray(body?.icons) ? body.icons : [];
  const collections = body?.collections && typeof body.collections === "object" ? body.collections : {};
  const icons: IconResult[] = [];

  for (const rawId of rawIcons) {
    if (typeof rawId !== "string") continue;
    const parsed = parseIconId(rawId);
    if (!parsed) continue;
    const rawCol = collections[parsed.prefix];
    const col: IconCollectionInfo = {
      prefix: parsed.prefix,
      name: typeof rawCol?.name === "string" && rawCol.name ? rawCol.name : parsed.prefix,
      author: typeof rawCol?.author?.name === "string" ? rawCol.author.name : "",
      license:
        typeof rawCol?.license?.spdx === "string" && rawCol.license.spdx
          ? rawCol.license.spdx
          : typeof rawCol?.license?.title === "string"
            ? rawCol.license.title
            : "Open Source",
      height: typeof rawCol?.height === "number" ? rawCol.height : undefined,
      total: typeof rawCol?.total === "number" ? rawCol.total : undefined,
    };
    icons.push({
      id: rawId,
      prefix: parsed.prefix,
      name: parsed.name,
      svgUrl: iconSvgUrl(parsed.prefix, parsed.name),
      pageUrl: `https://icon-sets.iconify.design/${encodeURIComponent(parsed.prefix)}/${encodeURIComponent(parsed.name)}/`,
      collection: col,
    });
  }

  return {
    total: typeof body?.total === "number" ? body.total : icons.length,
    icons,
  };
}

export async function fetchIconSvgBatch(
  icons: readonly IconResult[],
  ctx: Pick<QueryContext, "signal">,
): Promise<Map<string, string>> {
  const byPrefix = new Map<string, string[]>();
  for (const icon of icons) {
    const list = byPrefix.get(icon.prefix);
    if (list) {
      if (list.length < 36) {
        list.push(icon.name);
      }
    } else if (byPrefix.size < 6) {
      byPrefix.set(icon.prefix, [icon.name]);
    }
  }

  const svgs = new Map<string, string>();
  const entries = Array.from(byPrefix.entries());
  await Promise.all(
    entries.map(async ([prefix, names]) => {
      const url = `${ICONIFY_API_BASE}/${encodeURIComponent(prefix)}.json${queryString({
        icons: names.join(","),
      })}`;
      try {
        const response = await fetchWithTimeout(
          url,
          { method: "GET", headers: { Accept: "application/json" } },
          ctx,
        );
        if (!response.ok) return;
        const body = (await response.json()) as RawIconifySetResponse;
        const defaultW = typeof body?.width === "number" ? body.width : 24;
        const defaultH = typeof body?.height === "number" ? body.height : 24;
        const iconMap = body?.icons;
        if (!iconMap || typeof iconMap !== "object") return;
        for (const name of names) {
          const entry = iconMap[name];
          if (!entry || typeof entry.body !== "string") continue;
          const svg = buildInlineSvg(
            entry.body,
            typeof entry.width === "number" ? entry.width : defaultW,
            typeof entry.height === "number" ? entry.height : defaultH,
          );
          if (svg) {
            svgs.set(`${prefix}:${name}`, svg);
          }
        }
      } catch {
        // Best-effort SVG preview batch; search results still render cleanly without it.
      }
    }),
  );

  return svgs;
}

export async function fetchIconSvg(
  prefix: string,
  name: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<string> {
  const url = iconSvgUrl(prefix, name);
  const response = await fetchWithTimeout(
    url,
    { method: "GET", headers: { Accept: "image/svg+xml" } },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const svg = (await response.text()).trim();
  if (!svg.startsWith("<svg")) {
    throw new HttpError(502, "Unexpected SVG payload");
  }
  return svg;
}
