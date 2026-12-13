import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, queryString, readSuggestions } from "#flash/helpers";

export const YOUTUBE_DATA_API_BASE = "https://www.googleapis.com/youtube/v3";
export const YOUTUBE_SUGGEST_BASE = "https://suggestqueries.google.com/complete/search";

export type YouTubeResultKind = "video" | "channel" | "playlist";
export type YouTubeFilterValue = "all" | "video" | "channel" | "playlist";

export interface YouTubeItem {
  readonly id: string;
  readonly kind: YouTubeResultKind;
  readonly title: string;
  readonly description: string;
  readonly channelTitle: string;
  readonly publishedAt: string;
  readonly url: string;
  readonly isLive: boolean;
}

interface RawYouTubeSearchResponse {
  readonly items?: readonly {
    readonly id?: {
      readonly kind?: string;
      readonly videoId?: string;
      readonly channelId?: string;
      readonly playlistId?: string;
    };
    readonly snippet?: {
      readonly title?: string;
      readonly description?: string;
      readonly channelTitle?: string;
      readonly publishedAt?: string;
      readonly liveBroadcastContent?: string;
    };
  }[];
}

export function youtubeSearchUrl(query: string): string {
  return `https://www.youtube.com/results${queryString({ search_query: query })}`;
}

export function cacheTag(text: string): string {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

export function decodeHtmlEntities(input: string): string {
  return input
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"")
    .replace(/&#39;/g, "'")
    .replace(/&apos;/g, "'");
}

export async function fetchYouTubeSuggestions(
  query: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<string[]> {
  const url = `${YOUTUBE_SUGGEST_BASE}${queryString({
    client: "firefox",
    ds: "yt",
    q: query,
  })}`;
  const response = await fetchWithTimeout(
    url,
    { method: "GET", headers: { Accept: "application/json" } },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const raw = readSuggestions(await response.json());
  const lowerQuery = query.trim().toLowerCase();
  const seen = new Set<string>([lowerQuery]);
  const out: string[] = [];
  for (const item of raw) {
    const key = item.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(item);
      if (out.length >= 8) break;
    }
  }
  return out;
}

export async function searchYouTubeApi(
  query: string,
  apiKey: string,
  typeFilter: YouTubeFilterValue,
  ctx: Pick<QueryContext, "signal">,
): Promise<YouTubeItem[]> {
  const typeParam = typeFilter === "all" ? "video,channel,playlist" : typeFilter;
  const url = `${YOUTUBE_DATA_API_BASE}/search${queryString({
    part: "snippet",
    q: query,
    type: typeParam,
    maxResults: 15,
  })}`;
  const response = await fetchWithTimeout(
    url,
    {
      method: "GET",
      headers: {
        "X-Goog-Api-Key": apiKey,
        Accept: "application/json",
      },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as RawYouTubeSearchResponse;
  const raw = Array.isArray(body?.items) ? body.items : [];
  const items: YouTubeItem[] = [];

  for (const entry of raw) {
    const snippet = entry?.snippet;
    const rawId = entry?.id;
    if (!snippet || !rawId) continue;

    let kind: YouTubeResultKind = "video";
    let id = "";
    let urlOut = "";

    if (typeof rawId.videoId === "string" && rawId.videoId) {
      kind = "video";
      id = rawId.videoId;
      urlOut = `https://www.youtube.com/watch?v=${encodeURIComponent(id)}`;
    } else if (typeof rawId.channelId === "string" && rawId.channelId) {
      kind = "channel";
      id = rawId.channelId;
      urlOut = `https://www.youtube.com/channel/${encodeURIComponent(id)}`;
    } else if (typeof rawId.playlistId === "string" && rawId.playlistId) {
      kind = "playlist";
      id = rawId.playlistId;
      urlOut = `https://www.youtube.com/playlist?list=${encodeURIComponent(id)}`;
    } else {
      continue;
    }

    items.push({
      id,
      kind,
      title: decodeHtmlEntities(typeof snippet.title === "string" ? snippet.title : id),
      description: decodeHtmlEntities(typeof snippet.description === "string" ? snippet.description : ""),
      channelTitle: decodeHtmlEntities(typeof snippet.channelTitle === "string" ? snippet.channelTitle : ""),
      publishedAt: typeof snippet.publishedAt === "string" ? snippet.publishedAt.slice(0, 10) : "",
      url: urlOut,
      isLive: snippet.liveBroadcastContent === "live",
    });
  }

  return items;
}
