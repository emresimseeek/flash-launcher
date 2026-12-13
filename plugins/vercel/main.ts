// Entry point for the Vercel Flash plugin.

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
  SEARCH_MEMO_MS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";

import {
  isAbortError,
  listVercelDeployments,
  listVercelProjects,
  VERCEL_SERVICE,
  type VercelDeployment,
  type VercelProject,
} from "./src/client.ts";
import {
  buildDeploymentRow,
  buildMissingTokenRow,
  buildProjectDeploymentsPage,
  buildProjectRow,
} from "./src/rows.ts";

const PROJECT_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Next.js", value: "nextjs" },
  { title: "Other", value: "other" },
];

const DEPLOYMENT_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Ready", value: "READY" },
  { title: "Building", value: "BUILDING" },
  { title: "Error", value: "ERROR" },
];

function propString(data: unknown, key: string): string {
  if (typeof data !== "object" || data === null) return "";
  const val = (data as Record<string, unknown>)[key];
  return typeof val === "string" ? val : "";
}

export function createVercelPlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;

  let projectsMemo = memo<readonly VercelProject[]>(LIST_MEMO_MS, async () => []);
  let deploymentsMemo = memo<readonly VercelDeployment[]>(LIST_MEMO_MS, async () => []);

  function resetCaches(): void {
    cacheEpoch += 1;
    projectsMemo.clear();
    deploymentsMemo.clear();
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
      const token = settings.token?.trim() ?? "";
      if (token.length === 0) {
        return {
          rows: [buildMissingTokenRow()],
          layout: { kind: "list", splitView: false },
          emptyView: {
            title: "Vercel token required",
            description: "Open Settings and add a Vercel Access Token to browse projects and deployments.",
            icon: "key",
          },
        };
      }

      const teamId = settings.teamId?.trim() ?? "";
      const command = ctx.command ?? "projects";
      const trimmed = text.trim();
      const activeFilter = ctx.filter ?? "all";

      try {
        if (command === "deployments") {
          deploymentsMemo = memo<readonly VercelDeployment[]>(
            LIST_MEMO_MS,
            () => listVercelDeployments(token, teamId, undefined, ctx),
            ctx.cache,
          );
          const deployments = await deploymentsMemo(`vcl:${cacheEpoch}:deps:${teamId}`);
          const needle = foldForMatch(trimmed);
          const filtered = deployments.filter((dep) => {
            const st = (dep.readyState ?? dep.state ?? "").toUpperCase();
            if (activeFilter !== "all" && st !== activeFilter) return false;
            if (needle.length === 0) return true;
            const hay = `${dep.name} ${dep.url ?? ""} ${dep.meta?.githubCommitRef ?? ""} ${dep.meta?.githubCommitMessage ?? ""}`;
            return foldForMatch(hay).includes(needle);
          });
          return {
            rows: filtered.map(buildDeploymentRow),
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter: {
              placeholder: "Filter deployments",
              selected: activeFilter,
              style: "tabs",
              options: DEPLOYMENT_FILTERS,
            },
            emptyView: {
              title: "No Vercel deployments found",
              description: "Try a different filter tab or check your Team ID setting.",
              icon: "bolt",
            },
          };
        }

        if (trimmed.length > 0) {
          await waitForTypingPause(ctx, TYPING_PAUSE_MS);
        }

        projectsMemo = memo<readonly VercelProject[]>(
          trimmed.length > 0 ? SEARCH_MEMO_MS : LIST_MEMO_MS,
          () => listVercelProjects(token, teamId, trimmed, ctx),
          ctx.cache,
        );
        const projects = await projectsMemo(`vcl:${cacheEpoch}:projs:${teamId}:${trimmed}`);
        const filtered = projects.filter((proj) => {
          const isNext = (proj.framework ?? "").toLowerCase() === "nextjs";
          if (activeFilter === "nextjs") return isNext;
          if (activeFilter === "other") return !isNext;
          return true;
        });

        return {
          rows: filtered.map(buildProjectRow),
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter projects",
            selected: activeFilter,
            style: "tabs",
            options: PROJECT_FILTERS,
          },
          emptyView: {
            title: "No Vercel projects found",
            description: "Try another search term or check your Team ID in plugin settings.",
            icon: "globe",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(VERCEL_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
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
      if (act.id === "projectDeployments") {
        const token = settings.token?.trim() ?? "";
        if (token.length === 0) {
          return { then: { kind: "openSettings" }, message: "Add a Vercel token first" };
        }
        const projectId = propString(act.data, "projectId");
        const projectName = propString(act.data, "projectName") || projectId;
        try {
          const deps = await listVercelDeployments(token, settings.teamId?.trim() ?? "", projectId, ctx);
          return {
            then: {
              kind: "push",
              view: buildProjectDeploymentsPage(projectId, projectName, deps),
            },
          };
        } catch (err) {
          if (isAbortError(err, ctx.signal)) throw err;
          return {
            message: failureRow(VERCEL_SERVICE, failureOf(err, Date.now()), Date.now(), "token").title,
            refresh: false,
          };
        }
      }
      return {};
    },
  } satisfies Plugin;
}

export default createVercelPlugin();
