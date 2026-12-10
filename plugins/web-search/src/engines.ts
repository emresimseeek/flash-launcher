import type { QueryContext } from "#flash";
import {
  SEARCH_MEMO_MS,
  fetchJson,
  memo,
  queryString,
  readSuggestions,
} from "#flash/helpers";

export type SearchEngine = "Google" | "DuckDuckGo";

export const MAX_SUGGESTIONS = 8;

export interface EngineSpec {
  readonly name: SearchEngine;
  searchUrl(query: string): string;
  suggestUrl(query: string): string;
}

const ENGINES: Record<SearchEngine, EngineSpec> = {
  Google: {
    name: "Google",
    searchUrl: (q) => `https://www.google.com/search${queryString({ q })}`,
    suggestUrl: (q) =>
      `https://suggestqueries.google.com/complete/search${queryString({ client: "firefox", q })}`,
  },
  DuckDuckGo: {
    name: "DuckDuckGo",
    searchUrl: (q) => `https://duckduckgo.com/${queryString({ q })}`,
    suggestUrl: (q) =>
      `https://duckduckgo.com/ac/${queryString({ q, type: "list" })}`,
  },
};

export function resolveEngine(name: SearchEngine): EngineSpec {
  return name === "DuckDuckGo" ? ENGINES.DuckDuckGo : ENGINES.Google;
}

/** Deduplicates suggestions against the raw query and caps at MAX_SUGGESTIONS. */
export function filterSuggestions(query: string, items: readonly string[]): string[] {
  const out: string[] = [];
  const seen = new Set<string>([query.toLowerCase()]);
  for (const item of items) {
    const trimmed = item.trim();
    if (!trimmed) continue;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(trimmed);
    if (out.length >= MAX_SUGGESTIONS) break;
  }
  return out;
}

/** Creates a memoized suggestion fetcher bound to the active plugin query context. */
export function createSuggestionFetcher() {
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const cachedFetch = memo<string[]>(SEARCH_MEMO_MS, async (cacheKey) => {
    const splitAt = cacheKey.indexOf("\0");
    const engineName = cacheKey.slice(0, splitAt) as SearchEngine;
    const query = cacheKey.slice(splitAt + 1);
    const ctx = activeCtx;
    if (!ctx) throw new Error("missing query context");
    const url = resolveEngine(engineName).suggestUrl(query);
    const body = await fetchJson<unknown>(url, ctx);
    return filterSuggestions(query, readSuggestions(body));
  });

  return (engine: SearchEngine, query: string, ctx: Pick<QueryContext, "signal">) => {
    activeCtx = ctx;
    return cachedFetch(`${engine}\0${query}`);
  };
}
