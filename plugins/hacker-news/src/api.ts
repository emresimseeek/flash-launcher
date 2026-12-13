import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, queryString } from "#flash/helpers";

export const HN_FIREBASE_BASE = "https://hacker-news.firebaseio.com/v0";
export const HN_ALGOLIA_BASE = "https://hn.algolia.com/api/v1";
const MAX_FEED_STORIES = 20;

export type HnFeedKind = "top" | "new" | "best" | "ask" | "show";
export type HnSearchSort = "relevance" | "date";

export interface HnStory {
  readonly id: number;
  readonly title: string;
  readonly url: string;
  readonly hnUrl: string;
  readonly host: string;
  readonly points: number;
  readonly comments: number;
  readonly author: string;
  readonly createdAtMs: number;
  readonly textSnippet: string;
}

interface RawFirebaseItem {
  readonly id?: number;
  readonly title?: string;
  readonly url?: string;
  readonly score?: number;
  readonly descendants?: number;
  readonly by?: string;
  readonly time?: number;
  readonly text?: string;
  readonly deleted?: boolean;
  readonly dead?: boolean;
}

interface RawAlgoliaResponse {
  readonly hits?: readonly {
    readonly objectID?: string;
    readonly title?: string;
    readonly story_title?: string;
    readonly url?: string;
    readonly story_url?: string;
    readonly points?: number;
    readonly num_comments?: number;
    readonly author?: string;
    readonly created_at_i?: number;
    readonly story_text?: string;
  }[];
}

export function extractHost(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return "news.ycombinator.com";
  }
}

function stripBasicHtml(input: string): string {
  return input
    .replace(/<p>/gi, "\n\n")
    .replace(/<[^>]+>/g, "")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, "\"")
    .replace(/&#x27;|&#39;/g, "'")
    .trim();
}

export function cacheTag(text: string): string {
  let hash = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

async function fetchJsonChecked<T>(url: string, ctx: Pick<QueryContext, "signal">): Promise<T> {
  const response = await fetchWithTimeout(
    url,
    { method: "GET", headers: { Accept: "application/json" } },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  return (await response.json()) as T;
}

export async function fetchHnFeed(
  feed: HnFeedKind,
  ctx: Pick<QueryContext, "signal">,
): Promise<HnStory[]> {
  const ids = await fetchJsonChecked<readonly number[]>(
    `${HN_FIREBASE_BASE}/${feed}stories.json`,
    ctx,
  );
  const slice = Array.isArray(ids) ? ids.slice(0, MAX_FEED_STORIES) : [];
  const rawItems = await Promise.all(
    slice.map((id) => fetchJsonChecked<RawFirebaseItem | null>(`${HN_FIREBASE_BASE}/item/${id}.json`, ctx)),
  );

  const stories: HnStory[] = [];
  for (const item of rawItems) {
    if (!item || item.deleted || item.dead || typeof item.id !== "number" || typeof item.title !== "string") {
      continue;
    }
    const hnUrl = `https://news.ycombinator.com/item?id=${item.id}`;
    const url = typeof item.url === "string" && item.url.startsWith("http") ? item.url : hnUrl;
    stories.push({
      id: item.id,
      title: item.title.trim(),
      url,
      hnUrl,
      host: extractHost(url),
      points: typeof item.score === "number" ? item.score : 0,
      comments: typeof item.descendants === "number" ? item.descendants : 0,
      author: typeof item.by === "string" ? item.by : "unknown",
      createdAtMs: typeof item.time === "number" ? item.time * 1000 : 0,
      textSnippet: typeof item.text === "string" ? stripBasicHtml(item.text).slice(0, 600) : "",
    });
  }
  return stories;
}

export async function searchHnAlgolia(
  query: string,
  sort: HnSearchSort,
  ctx: Pick<QueryContext, "signal">,
): Promise<HnStory[]> {
  const endpoint = sort === "date" ? "search_by_date" : "search";
  const url = `${HN_ALGOLIA_BASE}/${endpoint}${queryString({
    tags: "story",
    hitsPerPage: 20,
    query: query || undefined,
  })}`;
  const body = await fetchJsonChecked<RawAlgoliaResponse>(url, ctx);
  const hits = Array.isArray(body?.hits) ? body.hits : [];
  const stories: HnStory[] = [];

  for (const hit of hits) {
    if (!hit || typeof hit.objectID !== "string") continue;
    const id = Number.parseInt(hit.objectID, 10);
    if (!Number.isFinite(id)) continue;
    const title = (hit.title ?? hit.story_title ?? "").trim();
    if (!title) continue;
    const hnUrl = `https://news.ycombinator.com/item?id=${id}`;
    const rawUrl = hit.url ?? hit.story_url ?? "";
    const resolvedUrl = typeof rawUrl === "string" && rawUrl.startsWith("http") ? rawUrl : hnUrl;
    stories.push({
      id,
      title,
      url: resolvedUrl,
      hnUrl,
      host: extractHost(resolvedUrl),
      points: typeof hit.points === "number" ? hit.points : 0,
      comments: typeof hit.num_comments === "number" ? hit.num_comments : 0,
      author: typeof hit.author === "string" ? hit.author : "unknown",
      createdAtMs: typeof hit.created_at_i === "number" ? hit.created_at_i * 1000 : 0,
      textSnippet: typeof hit.story_text === "string" ? stripBasicHtml(hit.story_text).slice(0, 600) : "",
    });
  }
  return stories;
}
