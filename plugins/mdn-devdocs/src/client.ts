// MDN Web Docs & DevDocs HTTP client (`developer.mozilla.org`, `documents.devdocs.io`).

import type { QueryContext } from "#flash";
import { fetchJson, foldForMatch, queryString } from "#flash/helpers";

export const DOCS_SERVICE = "MDN & DevDocs";
const MDN_BASE = "https://developer.mozilla.org";
const DEVDOCS_DOCS_BASE = "https://documents.devdocs.io";
const DEVDOCS_WEB_BASE = "https://devdocs.io";

export interface MdnDocument {
  readonly mdn_url: string;
  readonly title: string;
  readonly summary?: string;
  readonly slug?: string;
  readonly locale?: string;
  readonly score?: number;
}

interface MdnSearchResponse {
  readonly documents?: readonly MdnDocument[];
}

export interface DevDocsEntry {
  readonly name: string;
  readonly path: string;
  readonly type?: string;
}

interface DevDocsIndex {
  readonly entries?: readonly DevDocsEntry[];
}

export interface DocSearchHit {
  readonly id: string;
  readonly source: "mdn" | "devdocs";
  readonly docset: string;
  readonly title: string;
  readonly summary: string;
  readonly url: string;
  readonly category?: string;
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

export async function searchMdn(
  query: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly DocSearchHit[]> {
  const qs = queryString({
    q: query.trim(),
    locale: "en-US",
    size: 12,
  });
  const res = await fetchJson<MdnSearchResponse>(
    `${MDN_BASE}/api/v1/search${qs}`,
    ctx,
    { headers: { Accept: "application/json" } },
  );
  const docs = Array.isArray(res?.documents) ? res.documents : [];
  return docs.map((doc) => {
    const rel = doc.mdn_url.startsWith("/") ? doc.mdn_url : `/${doc.mdn_url}`;
    const segments = (doc.slug ?? rel).split("/").filter(Boolean);
    const category = segments[0] === "Web" && segments[1] ? segments[1] : segments[0] ?? "Web";
    return {
      id: `mdn:${rel}`,
      source: "mdn",
      docset: "MDN",
      title: doc.title,
      summary: (doc.summary ?? "").replace(/\s+/g, " ").trim(),
      url: `${MDN_BASE}${rel}`,
      category,
    };
  });
}

export async function fetchDevDocsIndex(
  docset: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly DevDocsEntry[]> {
  const res = await fetchJson<DevDocsIndex>(
    `${DEVDOCS_DOCS_BASE}/${encodeURIComponent(docset)}/index.json`,
    ctx,
    { headers: { Accept: "application/json" } },
  );
  return Array.isArray(res?.entries) ? res.entries : [];
}

export function matchDevDocsEntries(
  docset: string,
  label: string,
  entries: readonly DevDocsEntry[],
  query: string,
  limit = 12,
): readonly DocSearchHit[] {
  const needle = foldForMatch(query.trim());
  if (needle.length === 0) return [];

  const exact: DevDocsEntry[] = [];
  const prefix: DevDocsEntry[] = [];
  const contains: DevDocsEntry[] = [];

  for (const entry of entries) {
    const folded = foldForMatch(entry.name);
    if (folded === needle) {
      exact.push(entry);
    } else if (folded.startsWith(needle)) {
      prefix.push(entry);
    } else if (folded.includes(needle) || foldForMatch(entry.type ?? "").includes(needle)) {
      contains.push(entry);
    }
  }

  return [...exact, ...prefix, ...contains].slice(0, limit).map((entry) => ({
    id: `devdocs:${docset}:${entry.path}`,
    source: "devdocs",
    docset: label,
    title: entry.name,
    summary: entry.type ? `${label} reference · ${entry.type}` : `${label} API documentation`,
    url: `${DEVDOCS_WEB_BASE}/${encodeURIComponent(docset)}/${entry.path}`,
    category: entry.type ?? label,
  }));
}
