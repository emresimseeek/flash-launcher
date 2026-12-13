import type { ActionContext, ActionResult, Layout, Plugin, QueryAnswer, QueryContext } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  memo,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  SUGGEST_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";
import {
  cacheTag,
  fetchIconSvg,
  fetchIconSvgBatch,
  parseIconId,
  searchIconify,
  type IconCollectionPrefix,
  type IconResult,
  type IconSearchPayload,
} from "./src/api.ts";
import {
  buildIconRows,
  buildStarterRows,
  collectionFilter,
  COPY_SVG_ACTION_ID,
  PASTE_SVG_ACTION_ID,
  REFRESH_ACTION_ID,
} from "./src/rows.ts";

const SERVICE_NAME = "Iconify";

function parsePrefix(value: string | undefined): IconCollectionPrefix {
  if (
    value === "lucide" ||
    value === "heroicons" ||
    value === "tabler" ||
    value === "ph" ||
    value === "simple-icons"
  ) {
    return value;
  }
  return "all";
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

function resolveGridLayout(ctx: QueryContext): Layout {
  if (ctx.views.includes("grid")) {
    return { kind: "grid", columns: 6, aspect: "1", cellStyle: "glyph" };
  }
  return { kind: "list", splitView: true };
}

function extractActionIcon(data: unknown): { id: string; prefix: string; name: string } | undefined {
  if (typeof data !== "object" || data === null) return undefined;
  const obj = data as Record<string, unknown>;
  if (typeof obj["id"] === "string") {
    const parsed = parseIconId(obj["id"]);
    if (parsed) {
      return { id: obj["id"], prefix: parsed.prefix, name: parsed.name };
    }
  }
  return undefined;
}

export function createIconifyPlugin(): Plugin {
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const searchMemo = memo<IconSearchPayload>(SEARCH_MEMO_MS, async (key) => {
    const sep = key.indexOf("\0");
    const prefix = parsePrefix(key.slice(0, sep));
    const query = key.slice(sep + 1);
    const result = await searchIconify(query, prefix, activeCtx!);
    if (result.icons.length === 0) {
      return result;
    }
    const batchSvgs = await fetchIconSvgBatch(result.icons, activeCtx!);
    if (batchSvgs.size === 0) {
      return result;
    }
    const enriched: IconResult[] = result.icons.map((icon) => {
      const inlineSvg = batchSvgs.get(icon.id);
      return inlineSvg ? { ...icon, inlineSvg } : icon;
    });
    return { total: result.total, icons: enriched };
  });

  const svgMemo = memo<string>(SEARCH_MEMO_MS * 5, async (iconId) => {
    const parsed = parseIconId(iconId);
    if (!parsed) {
      throw new Error("Invalid icon identifier");
    }
    return fetchIconSvg(parsed.prefix, parsed.name, activeCtx!);
  });

  function clearCaches(): void {
    searchMemo.clear();
    svgMemo.clear();
  }

  return {
    async query(text, ctx): Promise<QueryAnswer> {
      const prefix = parsePrefix(ctx.filter);
      const filter = collectionFilter(prefix);
      const layout = resolveGridLayout(ctx);
      const trimmed = text.trim();

      if (trimmed.length < SEARCH_MIN_CHARS) {
        return {
          rows: buildStarterRows(prefix),
          layout,
          window: "studio",
          filter,
        };
      }

      const memoKey = `${prefix}\0${trimmed}`;
      const cacheKey = `ico:search:${cacheTag(memoKey.toLowerCase())}`;

      try {
        await waitForTypingPause(ctx, SUGGEST_PAUSE_MS);
        let payload: IconSearchPayload | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: IconSearchPayload };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data?.icons)) {
              payload = parsed.data;
            }
          } catch {
            // Ignore malformed persisted entry.
          }
        }
        if (!payload) {
          activeCtx = ctx;
          payload = await searchMemo(memoKey);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + SEARCH_MEMO_MS, data: payload }),
          );
          for (const icon of payload.icons) {
            if (icon.inlineSvg) {
              await ctx.cache.set(`ico:svg:${icon.id}`, icon.inlineSvg);
            }
          }
        }

        const rows = buildIconRows(payload.icons, payload.total);
        if (rows.length === 0) {
          return {
            rows: [],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
            emptyView: {
              title: "No matching icons",
              description: `No icons matched "${trimmed}"${prefix === "all" ? "" : ` in ${prefix}`}. Try another keyword or switch to All.`,
              icon: "sparkles",
            },
          };
        }
        return {
          rows,
          layout,
          window: "studio",
          filter,
        };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return { rows: [], layout, window: "studio", filter };
        }
        return {
          rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "none")],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      }
    },

    async action(_row, act, ctx: ActionContext): Promise<ActionResult> {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        clearCaches();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed Iconify search" };
      }
      if (act.id === COPY_SVG_ACTION_ID || act.id === PASTE_SVG_ACTION_ID) {
        const icon = extractActionIcon(act.data);
        if (!icon) {
          return { message: "Missing icon identifier" };
        }
        const svgCacheKey = `ico:svg:${icon.id}`;
        try {
          let svg = await ctx.cache.get(svgCacheKey);
          if (!svg) {
            activeCtx = ctx;
            svg = await svgMemo(icon.id);
            await ctx.cache.set(svgCacheKey, svg);
          }
          if (act.id === PASTE_SVG_ACTION_ID) {
            return {
              then: { kind: "pasteText", text: svg },
              hud: `Pasted ${icon.id} SVG`,
              message: `Pasted ${icon.id} SVG`,
            };
          }
          return {
            then: { kind: "copyText", text: svg },
            hud: `Copied ${icon.id} SVG`,
            message: `Copied ${icon.id} SVG`,
          };
        } catch (error) {
          const fail = failureRow(SERVICE_NAME, failureOf(error), Date.now(), "none");
          return { message: fail.title };
        }
      }
      return {};
    },
  };
}

export default createIconifyPlugin();
