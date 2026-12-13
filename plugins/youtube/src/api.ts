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
  readonly channelId?: string;
  readonly channelUrl?: string;
  readonly publishedAt: string;
  readonly url: string;
  readonly thumbnailUrl?: string;
  readonly duration?: string;
  readonly viewCount?: number;
  readonly isLive: boolean;
}

interface RawYouTubeThumbnail {
  readonly url?: string;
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
      readonly channelId?: string;
      readonly publishedAt?: string;
      readonly liveBroadcastContent?: string;
      readonly thumbnails?: {
        readonly high?: RawYouTubeThumbnail;
        readonly medium?: RawYouTubeThumbnail;
        readonly default?: RawYouTubeThumbnail;
      };
    };
  }[];
}

interface RawYouTubeVideosResponse {
  readonly items?: readonly {
    readonly id?: string;
    readonly contentDetails?: { readonly duration?: string };
    readonly statistics?: { readonly viewCount?: string };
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

export function formatIsoDuration(iso: string | undefined): string | undefined {
  if (!iso) return undefined;
  const match = iso.match(/^PT(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?$/);
  if (!match) return undefined;
  const hours = Number.parseInt(match[1] ?? "0", 10);
  const mins = Number.parseInt(match[2] ?? "0", 10);
  const secs = Number.parseInt(match[3] ?? "0", 10);
  if (hours === 0 && mins === 0 && secs === 0) return undefined;
  const pad = (n: number): string => (n < 10 ? `0${n}` : String(n));
  if (hours > 0) {
    return `${hours}:${pad(mins)}:${pad(secs)}`;
  }
  return `${mins}:${pad(secs)}`;
}

function permittedThumbnail(url: string | undefined): string | undefined {
  if (!url || !url.startsWith("https://")) return undefined;
  try {
    const host = new URL(url).hostname.toLowerCase();
    if (host === "i.ytimg.com" || host === "yt3.ggpht.com") {
      return url;
    }
  } catch {
    return undefined;
  }
  return undefined;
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

async function fetchVideoDetails(
  videoIds: readonly string[],
  apiKey: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<Map<string, { duration?: string; viewCount?: number }>> {
  const details = new Map<string, { duration?: string; viewCount?: number }>();
  if (videoIds.length === 0) return details;
  const url = `${YOUTUBE_DATA_API_BASE}/videos${queryString({
    part: "contentDetails,statistics",
    id: videoIds.join(","),
  })}`;
  try {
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
    if (!response.ok) return details;
    const body = (await response.json()) as RawYouTubeVideosResponse;
    for (const entry of body?.items ?? []) {
      if (!entry || typeof entry.id !== "string" || !entry.id) continue;
      const duration = formatIsoDuration(entry.contentDetails?.duration);
      const rawViews = entry.statistics?.viewCount;
      const parsedViews = typeof rawViews === "string" ? Number.parseInt(rawViews, 10) : Number.NaN;
      details.set(entry.id, {
        duration,
        viewCount: Number.isFinite(parsedViews) && parsedViews >= 0 ? parsedViews : undefined,
      });
    }
  } catch {
    // Best-effort enrichment; search items still render cleanly without video stats.
  }
  return details;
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

    const thumbs = snippet.thumbnails;
    const thumbnailUrl = permittedThumbnail(thumbs?.high?.url ?? thumbs?.medium?.url ?? thumbs?.default?.url);
    const channelId =
      typeof snippet.channelId === "string" && snippet.channelId.length > 0 ? snippet.channelId : undefined;

    items.push({
      id,
      kind,
      title: decodeHtmlEntities(typeof snippet.title === "string" ? snippet.title : id),
      description: decodeHtmlEntities(typeof snippet.description === "string" ? snippet.description : ""),
      channelTitle: decodeHtmlEntities(typeof snippet.channelTitle === "string" ? snippet.channelTitle : ""),
      channelId,
      channelUrl: channelId ? `https://www.youtube.com/channel/${encodeURIComponent(channelId)}` : undefined,
      publishedAt: typeof snippet.publishedAt === "string" ? snippet.publishedAt.slice(0, 10) : "",
      url: urlOut,
      thumbnailUrl,
      isLive: snippet.liveBroadcastContent === "live",
    });
  }

  const videoIds = items.filter((item) => item.kind === "video").map((item) => item.id);
  if (videoIds.length > 0) {
    const details = await fetchVideoDetails(videoIds, apiKey, ctx);
    if (details.size > 0) {
      return items.map((item) => {
        if (item.kind !== "video") return item;
        const stats = details.get(item.id);
        if (!stats) return item;
        return {
          ...item,
          duration: stats.duration,
          viewCount: stats.viewCount,
        };
      });
    }
  }

  return items;
}
