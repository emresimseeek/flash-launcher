// Entry point for the npm & crates.io Flash plugin.

import type {
  ActionContext,
  ActionResult,
  ListFilter,
  Plugin,
  QueryAnswer,
  QueryContext,
  Row,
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
  isAbortError,
  REGISTRY_SERVICE,
  searchCrates,
  searchNpm,
  type CrateResult,
  type NpmPackageResult,
} from "./src/client.ts";
import { buildCrateRow, buildNpmRow, buildSuggestionRows } from "./src/rows.ts";

const REGISTRY_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "npm", value: "npm" },
  { title: "crates.io", value: "crates" },
];

export function createNpmCratesPlugin(): Plugin {
  let cacheEpoch = 0;
  let npmMemo = memo<readonly NpmPackageResult[]>(SEARCH_MEMO_MS, async () => []);
  let cratesMemo = memo<readonly CrateResult[]>(SEARCH_MEMO_MS, async () => []);

  function resetCaches(): void {
    cacheEpoch += 1;
    npmMemo.clear();
    cratesMemo.clear();
  }

  return {
    start() {
      resetCaches();
    },
    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      const command = ctx.command === "npm" || ctx.command === "crates" ? ctx.command : "search";
      const activeFilter = command === "search" ? (ctx.filter ?? "all") : command;
      const trimmed = text.trim();

      const filterConfig: ListFilter | undefined = command === "search"
        ? {
            placeholder: "Registry",
            selected: activeFilter,
            style: "tabs",
            options: REGISTRY_FILTERS,
          }
        : undefined;

      const starterEmptyView = {
        title: "Search npm & crates.io",
        description: 'Type a package or crate name such as "typescript", "zod", "serde", or "tokio".',
        icon: "search",
      };

      const emptyView = {
        title: "No matching packages",
        description: `No packages matched “${trimmed}”. Try another keyword or switch registry tabs.`,
        icon: "code",
      };

      if (trimmed.length < SEARCH_MIN_CHARS) {
        return {
          rows: buildSuggestionRows(command),
          layout: { kind: "list", splitView: true },
          window: "studio",
          ...(filterConfig ? { filter: filterConfig } : {}),
          emptyView: starterEmptyView,
        };
      }

      await waitForTypingPause(ctx, TYPING_PAUSE_MS);

      const loadNpm = (size: number): Promise<readonly NpmPackageResult[]> => {
        npmMemo = memo<readonly NpmPackageResult[]>(
          SEARCH_MEMO_MS,
          () => searchNpm(trimmed, size, ctx),
          ctx.cache,
        );
        return npmMemo(`npm:${cacheEpoch}:${size}:${trimmed.toLowerCase()}`);
      };

      const loadCrates = (size: number): Promise<readonly CrateResult[]> => {
        cratesMemo = memo<readonly CrateResult[]>(
          SEARCH_MEMO_MS,
          () => searchCrates(trimmed, size, ctx),
          ctx.cache,
        );
        return cratesMemo(`crates:${cacheEpoch}:${size}:${trimmed.toLowerCase()}`);
      };

      try {
        if (activeFilter === "npm") {
          const pkgs = await loadNpm(15);
          return {
            rows: pkgs.map(buildNpmRow),
            layout: { kind: "list", splitView: true },
            window: "studio",
            ...(filterConfig ? { filter: filterConfig } : {}),
            emptyView,
          };
        }

        if (activeFilter === "crates") {
          const crates = await loadCrates(15);
          return {
            rows: crates.map(buildCrateRow),
            layout: { kind: "list", splitView: true },
            window: "studio",
            ...(filterConfig ? { filter: filterConfig } : {}),
            emptyView,
          };
        }

        // Combined search across both npm and crates.io in parallel
        const [npmRes, cratesRes] = await Promise.allSettled([
          loadNpm(8),
          loadCrates(8),
        ]);

        if (npmRes.status === "rejected" && isAbortError(npmRes.reason, ctx.signal)) {
          throw npmRes.reason;
        }
        if (cratesRes.status === "rejected" && isAbortError(cratesRes.reason, ctx.signal)) {
          throw cratesRes.reason;
        }

        const rows: Row[] = [];
        if (npmRes.status === "fulfilled") {
          rows.push(...npmRes.value.map(buildNpmRow));
        }
        if (cratesRes.status === "fulfilled") {
          rows.push(...cratesRes.value.map(buildCrateRow));
        }

        if (rows.length === 0 && npmRes.status === "rejected" && cratesRes.status === "rejected") {
          throw npmRes.reason;
        }

        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          ...(filterConfig ? { filter: filterConfig } : {}),
          emptyView,
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(REGISTRY_SERVICE, failureOf(err, Date.now()), Date.now(), "none")],
          layout: { kind: "list", splitView: false },
          ...(filterConfig ? { filter: filterConfig } : {}),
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

export default createNpmCratesPlugin();
