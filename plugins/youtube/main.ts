import type { ActionContext, Plugin, PluginSettings, QueryAnswer, QueryContext } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  memo,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  SUGGEST_PAUSE_MS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";
import {
  cacheTag,
  fetchYouTubeSuggestions,
  searchYouTubeApi,
  type YouTubeFilterValue,
  type YouTubeItem,
} from "./src/api.ts";
import {
  buildDirectSearchRow,
  buildSuggestionRows,
  buildYouTubeApiRows,
  REFRESH_ACTION_ID,
  typeFilter,
} from "./src/rows.ts";

const SERVICE_NAME = "YouTube";

function readApiKey(settings: PluginSettings): string {
  return typeof settings.apiKey === "string" ? settings.apiKey.trim() : "";
}

function parseTypeFilter(value: string | undefined): YouTubeFilterValue {
  if (value === "video" || value === "channel" || value === "playlist") {
    return value;
  }
  return "all";
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

export function createYouTubePlugin(): Plugin {
  let apiKey = "";
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const suggestMemo = memo<string[]>(SEARCH_MEMO_MS, async (query) => {
    return fetchYouTubeSuggestions(query, activeCtx!);
  });

  const apiMemo = memo<YouTubeItem[]>(SEARCH_MEMO_MS, async (key) => {
    const sep = key.indexOf("\0");
    const kind = parseTypeFilter(key.slice(0, sep));
    const query = key.slice(sep + 1);
    return searchYouTubeApi(query, apiKey, kind, activeCtx!);
  });

  function clearCaches(): void {
    suggestMemo.clear();
    apiMemo.clear();
  }

  return {
    start(settings) {
      apiKey = readApiKey(settings);
      clearCaches();
    },

    settingsChanged(settings) {
      apiKey = readApiKey(settings);
      clearCaches();
    },

    async query(text, ctx): Promise<QueryAnswer> {
      const trimmed = text.trim();
      const hasApiKey = apiKey.length > 0;
      const selected = parseTypeFilter(ctx.filter);
      const filter = hasApiKey ? typeFilter(selected) : undefined;

      if (!trimmed) {
        return {
          rows: [],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
          emptyView: {
            title: "Search YouTube",
            description: hasApiKey
              ? "Type a query to search YouTube videos, channels, and playlists with thumbnails, duration, and view counts."
              : "Type a query for instant keyless YouTube suggestions, or add an optional Data API v3 key in Settings for rich video previews.",
            icon: "play",
          },
        };
      }

      if (trimmed.length < SEARCH_MIN_CHARS) {
        return {
          rows: [buildDirectSearchRow(trimmed, hasApiKey)],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      }

      if (!hasApiKey) {
        const cacheKey = `yt:sug:${cacheTag(trimmed.toLowerCase())}`;
        try {
          await waitForTypingPause(ctx, SUGGEST_PAUSE_MS);
          let suggestions: string[] | undefined;
          const persisted = await ctx.cache.get(cacheKey);
          if (persisted) {
            try {
              const parsed = JSON.parse(persisted) as { expiresAt: number; data: string[] };
              if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
                suggestions = parsed.data;
              }
            } catch {
              // Ignore malformed persisted entry.
            }
          }
          if (!suggestions) {
            activeCtx = ctx;
            suggestions = await suggestMemo(trimmed);
            await ctx.cache.set(
              cacheKey,
              JSON.stringify({ expiresAt: Date.now() + SEARCH_MEMO_MS, data: suggestions }),
            );
          }
          return {
            rows: buildSuggestionRows(trimmed, suggestions),
            layout: { kind: "list", splitView: true },
            window: "studio",
          };
        } catch (error) {
          if (isAbortError(error, ctx.signal)) {
            return {
              rows: [buildDirectSearchRow(trimmed, false)],
              layout: { kind: "list", splitView: true },
              window: "studio",
            };
          }
          return {
            rows: [
              buildDirectSearchRow(trimmed, false),
              failureRow("YouTube suggestions", failureOf(error), Date.now(), "none"),
            ],
            layout: { kind: "list", splitView: true },
            window: "studio",
          };
        }
      }

      const memoKey = `${selected}\0${trimmed}`;
      const cacheKey = `yt:api:${cacheTag(`${cacheTag(apiKey)}\0${memoKey.toLowerCase()}`)}`;
      try {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
        let items: YouTubeItem[] | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: YouTubeItem[] };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
              items = parsed.data;
            }
          } catch {
            // Ignore malformed persisted entry.
          }
        }
        if (!items) {
          activeCtx = ctx;
          items = await apiMemo(memoKey);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + SEARCH_MEMO_MS, data: items }),
          );
        }
        return {
          rows: buildYouTubeApiRows(trimmed, items),
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return {
            rows: [buildDirectSearchRow(trimmed, true)],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
          };
        }
        return {
          rows: [
            failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token"),
            buildDirectSearchRow(trimmed, true),
          ],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      }
    },

    async action(_row, act, ctx: ActionContext) {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        clearCaches();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed YouTube results" };
      }
      return {};
    },
  };
}

export default createYouTubePlugin();
