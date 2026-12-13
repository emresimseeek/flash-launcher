// Entry point for the Cloudflare Flash plugin.

import type {
  ActionContext,
  ActionResult,
  ListFilter,
  Plugin,
  PluginSettings,
  QueryAnswer,
  QueryContext,
} from "#flash";
import {
  failureOf,
  failureRow,
  foldForMatch,
  isRetry,
  LIST_MEMO_MS,
  memo,
} from "#flash/helpers";

import {
  CLOUDFLARE_SERVICE,
  isAbortError,
  listDnsRecords,
  listPagesProjects,
  listWorkers,
  listZones,
  resolveAccountId,
  type CfPagesProject,
  type CfWorkerScript,
  type CfZone,
} from "./src/client.ts";
import {
  buildDnsRecordsPage,
  buildMissingTokenRow,
  buildPagesRow,
  buildWorkerRow,
  buildZoneRow,
} from "./src/rows.ts";

const WORKER_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "ES Module", value: "esm" },
  { title: "Service Worker", value: "sw" },
];

const DNS_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Active", value: "active" },
  { title: "Paused", value: "paused" },
];

const PAGES_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Ready", value: "success" },
  { title: "Failed", value: "failure" },
];

function propString(data: unknown, key: string): string {
  if (typeof data !== "object" || data === null) return "";
  const val = (data as Record<string, unknown>)[key];
  return typeof val === "string" ? val : "";
}

export function createCloudflarePlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;

  let workersMemo = memo<{ accountId: string; workers: readonly CfWorkerScript[] }>(
    LIST_MEMO_MS,
    async () => ({ accountId: "", workers: [] }),
  );
  let zonesMemo = memo<readonly CfZone[]>(LIST_MEMO_MS, async () => []);
  let pagesMemo = memo<{ accountId: string; projects: readonly CfPagesProject[] }>(
    LIST_MEMO_MS,
    async () => ({ accountId: "", projects: [] }),
  );

  function resetCaches(): void {
    cacheEpoch += 1;
    workersMemo.clear();
    zonesMemo.clear();
    pagesMemo.clear();
  }

  return {
    start(nextSettings: PluginSettings) {
      settings = nextSettings;
      resetCaches();
    },
    settingsChanged(nextSettings: PluginSettings) {
      settings = nextSettings;
      resetCaches();
    },
    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      const apiToken = settings.apiToken?.trim() ?? "";
      if (apiToken.length === 0) {
        return {
          rows: [buildMissingTokenRow()],
          layout: { kind: "list", splitView: false },
          emptyView: {
            title: "Cloudflare API token required",
            description: "Open Settings and add a Cloudflare API Token to browse Workers, DNS zones, and Pages.",
            icon: "key",
          },
        };
      }

      const command = ctx.command ?? "workers";
      const needle = foldForMatch(text.trim());
      const activeFilter = ctx.filter ?? "all";
      const configuredAccount = settings.accountId?.trim() ?? "";

      try {
        if (command === "dns") {
          zonesMemo = memo<readonly CfZone[]>(
            LIST_MEMO_MS,
            () => listZones(apiToken, ctx),
            ctx.cache,
          );
          const zones = await zonesMemo(`cf:${cacheEpoch}:zones`);
          const filtered = zones.filter((zone) => {
            if (activeFilter === "active" && (zone.paused || zone.status !== "active")) return false;
            if (activeFilter === "paused" && !zone.paused) return false;
            if (needle.length === 0) return true;
            return foldForMatch(`${zone.name} ${zone.id}`).includes(needle);
          });
          return {
            rows: filtered.map(buildZoneRow),
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter: {
              placeholder: "Filter DNS zones",
              selected: activeFilter,
              style: "tabs",
              options: DNS_FILTERS,
            },
            emptyView: {
              title: "No Cloudflare DNS zones found",
              description: "Check your token's Zone:Read permission or adjust your search query.",
              icon: "globe",
            },
          };
        }

        if (command === "pages") {
          pagesMemo = memo<{ accountId: string; projects: readonly CfPagesProject[] }>(
            LIST_MEMO_MS,
            async () => {
              const accountId = await resolveAccountId(apiToken, configuredAccount, ctx);
              const projects = await listPagesProjects(apiToken, accountId, ctx);
              return { accountId, projects };
            },
            ctx.cache,
          );
          const { accountId, projects } = await pagesMemo(`cf:${cacheEpoch}:pages:${configuredAccount}`);
          const filtered = projects.filter((proj) => {
            const st = proj.latest_deployment?.latest_stage?.status ?? "";
            if (activeFilter === "success" && st !== "success") return false;
            if (activeFilter === "failure" && st !== "failure") return false;
            if (needle.length === 0) return true;
            return foldForMatch(`${proj.name} ${proj.subdomain ?? ""} ${(proj.domains ?? []).join(" ")}`).includes(needle);
          });
          return {
            rows: filtered.map((proj) => buildPagesRow(proj, accountId)),
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter: {
              placeholder: "Filter Pages projects",
              selected: activeFilter,
              style: "tabs",
              options: PAGES_FILTERS,
            },
            emptyView: {
              title: "No Cloudflare Pages projects found",
              description: "Verify your Account ID and Pages:Read token permission.",
              icon: "globe",
            },
          };
        }

        // Default command: workers
        workersMemo = memo<{ accountId: string; workers: readonly CfWorkerScript[] }>(
          LIST_MEMO_MS,
          async () => {
            const accountId = await resolveAccountId(apiToken, configuredAccount, ctx);
            const workers = await listWorkers(apiToken, accountId, ctx);
            return { accountId, workers };
          },
          ctx.cache,
        );
        const { accountId, workers } = await workersMemo(`cf:${cacheEpoch}:workers:${configuredAccount}`);
        const filtered = workers.filter((w) => {
          if (activeFilter === "esm" && w.script_format === "sw") return false;
          if (activeFilter === "sw" && w.script_format !== "sw") return false;
          if (needle.length === 0) return true;
          return foldForMatch(`${w.id} ${(w.handlers ?? []).join(" ")}`).includes(needle);
        });
        return {
          rows: filtered.map((w) => buildWorkerRow(w, accountId)),
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter Workers",
            selected: activeFilter,
            style: "tabs",
            options: WORKER_FILTERS,
          },
          emptyView: {
            title: "No Cloudflare Workers found",
            description: "Check your Workers Scripts:Read permission or adjust your query.",
            icon: "bolt",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(CLOUDFLARE_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
          layout: { kind: "list", splitView: false },
        };
      }
    },
    async action(_row, act, ctx: ActionContext): Promise<ActionResult> {
      if (isRetry(act)) {
        resetCaches();
        await ctx.cache.clear();
        return { refresh: true };
      }
      if (act.id === "inspectDns") {
        const apiToken = settings.apiToken?.trim() ?? "";
        if (apiToken.length === 0) {
          return { then: { kind: "openSettings" }, message: "Add a Cloudflare API token first" };
        }
        const zoneId = propString(act.data, "zoneId");
        const zoneName = propString(act.data, "zoneName") || zoneId;
        const dashUrl = propString(act.data, "dashUrl") || "https://dash.cloudflare.com";
        try {
          const records = await listDnsRecords(apiToken, zoneId, ctx);
          return {
            then: {
              kind: "push",
              view: buildDnsRecordsPage(zoneId, zoneName, records, dashUrl),
            },
          };
        } catch (err) {
          if (isAbortError(err, ctx.signal)) throw err;
          return {
            message: failureRow(CLOUDFLARE_SERVICE, failureOf(err, Date.now()), Date.now(), "token").title,
            refresh: false,
          };
        }
      }
      return {};
    },
  } satisfies Plugin;
}

export default createCloudflarePlugin();
