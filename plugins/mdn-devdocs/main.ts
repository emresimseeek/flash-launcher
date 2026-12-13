// Entry point for the MDN & DevDocs Flash plugin.

import type {
  ActionContext,
  ActionResult,
  ListFilter,
  Plugin,
  QueryAnswer,
  QueryContext,
} from "#flash";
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
  DOCS_SERVICE,
  fetchDevDocsIndex,
  isAbortError,
  matchDevDocsEntries,
  searchMdn,
  type DevDocsEntry,
  type DocSearchHit,
} from "./src/client.ts";
import { buildDocHitRow, buildQuickRefRows } from "./src/rows.ts";

const DEVDOCS_INDEX_TTL_MS = 10 * 60_000;

const DOC_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "MDN", value: "mdn" },
  { title: "TypeScript", value: "typescript" },
  { title: "Rust", value: "rust" },
  { title: "CSS", value: "css" },
];

const DOCSET_LABELS: Record<string, string> = {
  typescript: "TypeScript",
  rust: "Rust",
  css: "CSS",
};

export function createMdnDevDocsPlugin(): Plugin {
  let cacheEpoch = 0;
  let mdnMemo = memo<readonly DocSearchHit[]>(SEARCH_MEMO_MS, async () => []);
  let devDocsMemo = memo<readonly DevDocsEntry[]>(DEVDOCS_INDEX_TTL_MS, async () => []);

  function resetCaches(): void {
    cacheEpoch += 1;
    mdnMemo.clear();
    devDocsMemo.clear();
  }

  return {
    start() {
      resetCaches();
    },
    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      const activeFilter = ctx.filter ?? "all";
      const trimmed = text.trim();

      const baseAnswer = {
        layout: { kind: "list" as const, splitView: true },
        window: "studio" as const,
        filter: {
          placeholder: "Documentation source",
          selected: activeFilter,
          style: "tabs" as const,
          options: DOC_FILTERS,
        },
        emptyView: {
          title: "No documentation matches",
          description: `No docs matched “${trimmed}”. Try queries like "fetch", "grid", or "Array.prototype.map".`,
          icon: "doc",
        },
      };

      if (trimmed.length < SEARCH_MIN_CHARS) {
        return {
          ...baseAnswer,
          rows: buildQuickRefRows(),
          emptyView: {
            title: "Search MDN & DevDocs",
            description: 'Try queries like "fetch", "grid", or "Array.prototype.map".',
            icon: "search",
          },
        };
      }

      await waitForTypingPause(ctx, TYPING_PAUSE_MS);

      const loadMdn = (): Promise<readonly DocSearchHit[]> => {
        mdnMemo = memo<readonly DocSearchHit[]>(
          SEARCH_MEMO_MS,
          () => searchMdn(trimmed, ctx),
          ctx.cache,
        );
        return mdnMemo(`mdn:${cacheEpoch}:${trimmed.toLowerCase()}`);
      };

      const loadDevDocs = async (docset: string): Promise<readonly DocSearchHit[]> => {
        devDocsMemo = memo<readonly DevDocsEntry[]>(
          DEVDOCS_INDEX_TTL_MS,
          () => fetchDevDocsIndex(docset, ctx),
          ctx.cache,
        );
        const entries = await devDocsMemo(`devdocs:${cacheEpoch}:${docset}`);
        return matchDevDocsEntries(docset, DOCSET_LABELS[docset] ?? docset, entries, trimmed);
      };

      try {
        if (activeFilter === "mdn") {
          const hits = await loadMdn();
          return { ...baseAnswer, rows: hits.map(buildDocHitRow) };
        }
        if (activeFilter === "typescript" || activeFilter === "rust" || activeFilter === "css") {
          const hits = await loadDevDocs(activeFilter);
          return { ...baseAnswer, rows: hits.map(buildDocHitRow) };
        }

        // "all": combine MDN + TypeScript DevDocs in parallel, tolerating a partial source outage.
        const [mdnResult, devResult] = await Promise.allSettled([
          loadMdn(),
          loadDevDocs("typescript"),
        ]);

        if (mdnResult.status === "rejected" && isAbortError(mdnResult.reason, ctx.signal)) {
          throw mdnResult.reason;
        }
        if (devResult.status === "rejected" && isAbortError(devResult.reason, ctx.signal)) {
          throw devResult.reason;
        }

        const hits: DocSearchHit[] = [];
        if (mdnResult.status === "fulfilled") hits.push(...mdnResult.value);
        if (devResult.status === "fulfilled") hits.push(...devResult.value.slice(0, 6));

        if (hits.length === 0 && mdnResult.status === "rejected") {
          throw mdnResult.reason;
        }

        return {
          ...baseAnswer,
          rows: hits.map(buildDocHitRow),
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(DOCS_SERVICE, failureOf(err, Date.now()), Date.now(), "none")],
          layout: { kind: "list", splitView: false },
          filter: baseAnswer.filter,
        };
      }
    },
    async action(_row, act, ctx: ActionContext): Promise<ActionResult> {
      if (isRetry(act)) {
        resetCaches();
        await ctx.cache.clear();
        return { refresh: true };
      }
      return {};
    },
  } satisfies Plugin;
}

export default createMdnDevDocsPlugin();
