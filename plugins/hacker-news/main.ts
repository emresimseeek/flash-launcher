import type { ActionContext, Plugin, QueryAnswer, QueryContext } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  LIST_MEMO_MS,
  memo,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";
import {
  cacheTag,
  fetchHnFeed,
  searchHnAlgolia,
  type HnFeedKind,
  type HnSearchSort,
  type HnStory,
} from "./src/api.ts";
import {
  buildHnStoryRows,
  feedFilter,
  REFRESH_ACTION_ID,
  sortFilter,
} from "./src/rows.ts";

const SERVICE_NAME = "Hacker News";

function parseFeed(value: string | undefined): HnFeedKind {
  if (value === "new" || value === "best" || value === "ask" || value === "show") {
    return value;
  }
  return "top";
}

function parseSort(value: string | undefined): HnSearchSort {
  return value === "relevance" ? "relevance" : "date";
}

function feedHeading(feed: HnFeedKind): string {
  switch (feed) {
    case "new":
      return "Newest Stories";
    case "best":
      return "Best Stories";
    case "ask":
      return "Ask HN";
    case "show":
      return "Show HN";
    default:
      return "Top Stories";
  }
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

export function createHackerNewsPlugin(): Plugin {
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const feedMemo = memo<HnStory[]>(LIST_MEMO_MS, async (feedKey) => {
    return fetchHnFeed(parseFeed(feedKey), activeCtx!);
  });

  const searchMemo = memo<HnStory[]>(SEARCH_MEMO_MS, async (key) => {
    const sep = key.indexOf("\0");
    const sort = parseSort(key.slice(0, sep));
    const query = key.slice(sep + 1);
    return searchHnAlgolia(query, sort, activeCtx!);
  });

  function clearCaches(): void {
    feedMemo.clear();
    searchMemo.clear();
  }

  return {
    async query(text, ctx): Promise<QueryAnswer> {
      const trimmed = text.trim();

      if (ctx.command === "search") {
        const defaultSort: HnSearchSort = trimmed.length >= SEARCH_MIN_CHARS ? "relevance" : "date";
        const sort: HnSearchSort =
          ctx.filter === "relevance" || ctx.filter === "date" ? ctx.filter : defaultSort;
        const filter = sortFilter(sort);
        const memoKey = `${sort}\0${trimmed}`;
        const cacheKey = `hn:search:${cacheTag(memoKey.toLowerCase())}`;

        try {
          if (trimmed.length >= SEARCH_MIN_CHARS) {
            await waitForTypingPause(ctx, TYPING_PAUSE_MS);
          }
          let stories: HnStory[] | undefined;
          const persisted = await ctx.cache.get(cacheKey);
          if (persisted) {
            try {
              const parsed = JSON.parse(persisted) as { expiresAt: number; data: HnStory[] };
              if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
                stories = parsed.data;
              }
            } catch {
              // Ignore corrupted cache entry.
            }
          }
          if (!stories) {
            activeCtx = ctx;
            stories = await searchMemo(memoKey);
            await ctx.cache.set(
              cacheKey,
              JSON.stringify({ expiresAt: Date.now() + SEARCH_MEMO_MS, data: stories }),
            );
          }

          const section = trimmed ? `Search: "${trimmed}"` : "Latest Hacker News Stories";
          const rows = buildHnStoryRows(stories, trimmed, section, false);
          if (rows.length === 0) {
            return {
              rows: [],
              layout: { kind: "list", splitView: true },
              window: "studio",
              filter,
              emptyView: {
                title: "No Hacker News stories matched",
                description: trimmed
                  ? `No stories matched "${trimmed}". Try broader keywords.`
                  : "No stories returned right now.",
                icon: "search",
              },
            };
          }
          return { rows, layout: { kind: "list", splitView: true }, window: "studio", filter };
        } catch (error) {
          if (isAbortError(error, ctx.signal)) {
            return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
          }
          return {
            rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "none")],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
          };
        }
      }

      const feed = parseFeed(ctx.filter);
      const filter = feedFilter(feed);
      const cacheKey = `hn:feed:${feed}`;
      try {
        let stories: HnStory[] | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: HnStory[] };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
              stories = parsed.data;
            }
          } catch {
            // Ignore corrupted cache entry.
          }
        }
        if (!stories) {
          activeCtx = ctx;
          stories = await feedMemo(feed);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + LIST_MEMO_MS, data: stories }),
          );
        }

        const rows = buildHnStoryRows(stories, trimmed, feedHeading(feed), true);
        if (rows.length === 0) {
          return {
            rows: [],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
            emptyView: {
              title: "No matching stories in this feed",
              description: "Try a different keyword or use `hnnew` for full Algolia archive search.",
              icon: "search",
            },
          };
        }
        return { rows, layout: { kind: "list", splitView: true }, window: "studio", filter };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
        }
        return {
          rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "none")],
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
        return { refresh: true, message: "Refreshed Hacker News" };
      }
      return {};
    },
  };
}

export default createHackerNewsPlugin();
