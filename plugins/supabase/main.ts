// Entry point for the Supabase Flash plugin.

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
  isAbortError,
  listAllActiveFunctions,
  listProjectFunctions,
  listSupabaseProjects,
  projectRefOf,
  SUPABASE_SERVICE,
  type ProjectFunctionItem,
  type SupabaseProject,
} from "./src/client.ts";
import {
  buildFunctionRow,
  buildMissingTokenRow,
  buildProjectFunctionsPage,
  buildProjectRow,
} from "./src/rows.ts";

const PROJECT_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Active", value: "active" },
  { title: "Paused", value: "paused" },
];

const FUNCTION_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Active", value: "active" },
  { title: "JWT Required", value: "jwt" },
];

function propString(data: unknown, key: string): string {
  if (typeof data !== "object" || data === null) return "";
  const val = (data as Record<string, unknown>)[key];
  return typeof val === "string" ? val : "";
}

export function createSupabasePlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;

  let projectsMemo = memo<readonly SupabaseProject[]>(LIST_MEMO_MS, async () => []);
  let functionsMemo = memo<readonly ProjectFunctionItem[]>(LIST_MEMO_MS, async () => []);

  function resetCaches(): void {
    cacheEpoch += 1;
    projectsMemo.clear();
    functionsMemo.clear();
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
      const accessToken = settings.accessToken?.trim() ?? "";
      if (accessToken.length === 0) {
        return {
          rows: [buildMissingTokenRow()],
          layout: { kind: "list", splitView: false },
          emptyView: {
            title: "Supabase access token required",
            description: "Open Settings and paste a Supabase Personal Access Token to browse projects and Edge Functions.",
            icon: "key",
          },
        };
      }

      const command = ctx.command ?? "projects";
      const needle = foldForMatch(text.trim());
      const activeFilter = ctx.filter ?? "all";

      try {
        if (command === "functions") {
          functionsMemo = memo<readonly ProjectFunctionItem[]>(
            LIST_MEMO_MS,
            () => listAllActiveFunctions(accessToken, ctx),
            ctx.cache,
          );
          const items = await functionsMemo(`supa:${cacheEpoch}:functions`);
          const filtered = items.filter((item) => {
            const st = (item.fn.status ?? "ACTIVE").toUpperCase();
            if (activeFilter === "active" && st !== "ACTIVE") return false;
            if (activeFilter === "jwt" && !item.fn.verify_jwt) return false;
            if (needle.length === 0) return true;
            return foldForMatch(`${item.fn.name} ${item.fn.slug} ${item.projectName} ${item.projectRef}`).includes(needle);
          });
          return {
            rows: filtered.map(buildFunctionRow),
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter: {
              placeholder: "Filter Edge Functions",
              selected: activeFilter,
              style: "tabs",
              options: FUNCTION_FILTERS,
            },
            emptyView: {
              title: "No Edge Functions found",
              description: "Deploy a Supabase Edge Function or clear your search filter.",
              icon: "code",
            },
          };
        }

        projectsMemo = memo<readonly SupabaseProject[]>(
          LIST_MEMO_MS,
          () => listSupabaseProjects(accessToken, ctx),
          ctx.cache,
        );
        const projects = await projectsMemo(`supa:${cacheEpoch}:projects`);
        const filtered = projects.filter((proj) => {
          const st = (proj.status ?? "").toUpperCase();
          if (activeFilter === "active" && !st.startsWith("ACTIVE")) return false;
          if (activeFilter === "paused" && st !== "INACTIVE" && st !== "PAUSED") return false;
          if (needle.length === 0) return true;
          return foldForMatch(`${proj.name} ${projectRefOf(proj)} ${proj.region ?? ""}`).includes(needle);
        });
        return {
          rows: filtered.map(buildProjectRow),
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter Supabase projects",
            selected: activeFilter,
            style: "tabs",
            options: PROJECT_FILTERS,
          },
          emptyView: {
            title: "No Supabase projects found",
            description: "Check your Personal Access Token or adjust your filter.",
            icon: "bolt",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(SUPABASE_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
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
      if (act.id === "inspectFunctions") {
        const accessToken = settings.accessToken?.trim() ?? "";
        if (accessToken.length === 0) {
          return { then: { kind: "openSettings" }, message: "Add a Supabase token first" };
        }
        const projectRef = propString(act.data, "projectRef");
        const projectName = propString(act.data, "projectName") || projectRef;
        try {
          const fns = await listProjectFunctions(accessToken, projectRef, ctx);
          return {
            then: {
              kind: "push",
              view: buildProjectFunctionsPage(projectRef, projectName, fns),
            },
          };
        } catch (err) {
          if (isAbortError(err, ctx.signal)) throw err;
          return {
            message: failureRow(SUPABASE_SERVICE, failureOf(err, Date.now()), Date.now(), "token").title,
            refresh: false,
          };
        }
      }
      return {};
    },
  } satisfies Plugin;
}

export default createSupabasePlugin();
