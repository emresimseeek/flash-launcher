import type { ActionContext, Plugin, PluginSettings, QueryAnswer, QueryContext } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  memo,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";
import {
  cacheTag,
  normalizeCountry,
  searchAppleMusic,
  searchSpotify,
  type MusicItem,
  type MusicProvider,
} from "./src/api.ts";
import {
  buildMusicRows,
  missingSpotifyTokenAnswer,
  providerFilter,
  REFRESH_ACTION_ID,
} from "./src/rows.ts";

interface MusicConfig {
  spotifyToken: string;
  country: string;
}

function readConfig(settings: PluginSettings): MusicConfig {
  return {
    spotifyToken: typeof settings.spotifyToken === "string" ? settings.spotifyToken.trim() : "",
    country: normalizeCountry(typeof settings.country === "string" ? settings.country : undefined),
  };
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

function resolveProvider(ctx: QueryContext, config: MusicConfig): MusicProvider {
  if (ctx.filter === "spotify" || ctx.filter === "apple") {
    return ctx.filter;
  }
  if (ctx.command === "apple") {
    return "apple";
  }
  return config.spotifyToken ? "spotify" : "apple";
}

export function createMusicPlugin(): Plugin {
  let config: MusicConfig = { spotifyToken: "", country: "US" };
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const searchMemo = memo<MusicItem[]>(SEARCH_MEMO_MS, async (key) => {
    const parts = key.split("\0");
    const provider = parts[0] as MusicProvider;
    const country = parts[1] ?? "US";
    const term = parts[2] ?? "";
    if (provider === "spotify") {
      return searchSpotify(term, config.spotifyToken, country, activeCtx!);
    }
    return searchAppleMusic(term, country, activeCtx!);
  });

  return {
    start(settings) {
      config = readConfig(settings);
      searchMemo.clear();
    },

    settingsChanged(settings) {
      config = readConfig(settings);
      searchMemo.clear();
    },

    async query(text, ctx): Promise<QueryAnswer> {
      const provider = resolveProvider(ctx, config);
      const filter = providerFilter(provider);

      if (provider === "spotify" && !config.spotifyToken) {
        return missingSpotifyTokenAnswer();
      }

      const trimmed = text.trim();
      if (trimmed.length < SEARCH_MIN_CHARS) {
        return {
          rows: [],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
          emptyView: {
            title: provider === "spotify" ? "Search Spotify Catalog" : "Search Apple Music Catalog",
            description: `Type at least 2 characters to search tracks, albums, and artists (${config.country} storefront).`,
            icon: "music",
          },
        };
      }

      const serviceName = provider === "spotify" ? "Spotify" : "Apple Music";
      const tokenTag = provider === "spotify" ? cacheTag(config.spotifyToken) : "public";
      const memoKey = `${provider}\0${config.country}\0${trimmed.toLowerCase()}\0${tokenTag}`;
      const cacheKey = `music:${cacheTag(memoKey)}`;

      try {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
        let items: MusicItem[] | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: MusicItem[] };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
              items = parsed.data;
            }
          } catch {
            // Ignore corrupted cache entry.
          }
        }
        if (!items) {
          activeCtx = ctx;
          items = await searchMemo(memoKey);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + SEARCH_MEMO_MS, data: items }),
          );
        }

        const rows = buildMusicRows(items);
        if (rows.length === 0) {
          return {
            rows: [],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
            emptyView: {
              title: `No ${serviceName} matches`,
              description: `No tracks, albums, or artists matched "${trimmed}".`,
              icon: "music",
            },
          };
        }
        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
        }
        return {
          rows: [
            failureRow(
              serviceName,
              failureOf(error),
              Date.now(),
              provider === "spotify" ? "token" : "none",
            ),
          ],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
        };
      }
    },

    async action(_row, act, ctx: ActionContext) {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        searchMemo.clear();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed music results" };
      }
      return {};
    },
  };
}

export default createMusicPlugin();
