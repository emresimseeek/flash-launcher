import type { ActionContext, Plugin, PluginSettings, QueryAnswer, QueryContext } from "#flash";
import { failureOf, failureRow, isRetry, LIST_MEMO_MS, memo } from "#flash/helpers";
import {
  cacheTag,
  extractFigmaFileKey,
  getFileSummaryByKey,
  listTeamFiles,
  listTeamProjects,
  type FigmaFileSummary,
  type FigmaProject,
} from "./src/api.ts";
import {
  buildFigmaFileRows,
  buildFigmaProjectRows,
  missingFigmaTeamAnswer,
  missingFigmaTokenAnswer,
  projectFilter,
  REFRESH_ACTION_ID,
} from "./src/rows.ts";

const SERVICE_NAME = "Figma";

interface FigmaConfig {
  accessToken: string;
  teamId: string;
}

interface TeamFilesPayload {
  teamName: string;
  projects: FigmaProject[];
  files: FigmaFileSummary[];
}

interface TeamProjectsPayload {
  teamName: string;
  projects: FigmaProject[];
}

function readConfig(settings: PluginSettings): FigmaConfig {
  return {
    accessToken: typeof settings.accessToken === "string" ? settings.accessToken.trim() : "",
    teamId: typeof settings.teamId === "string" ? settings.teamId.trim() : "",
  };
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

export function createFigmaPlugin(): Plugin {
  let config: FigmaConfig = { accessToken: "", teamId: "" };
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const filesMemo = memo<TeamFilesPayload>(LIST_MEMO_MS, async () => {
    return listTeamFiles(config.accessToken, config.teamId, activeCtx!);
  });

  const projectsMemo = memo<TeamProjectsPayload>(LIST_MEMO_MS, async () => {
    return listTeamProjects(config.accessToken, config.teamId, activeCtx!);
  });

  function clearCaches(): void {
    filesMemo.clear();
    projectsMemo.clear();
  }

  return {
    start(settings) {
      config = readConfig(settings);
      clearCaches();
    },

    settingsChanged(settings) {
      config = readConfig(settings);
      clearCaches();
    },

    async query(text, ctx): Promise<QueryAnswer> {
      if (!config.accessToken) {
        return missingFigmaTokenAnswer();
      }

      const directKey = ctx.command !== "projects" ? extractFigmaFileKey(text) : undefined;
      if (directKey) {
        try {
          const summary = await getFileSummaryByKey(config.accessToken, directKey, ctx);
          return {
            rows: buildFigmaFileRows([summary], "", "all"),
            layout: { kind: "list", splitView: true },
            window: "studio",
          };
        } catch (error) {
          if (isAbortError(error, ctx.signal)) {
            return { rows: [], layout: { kind: "list", splitView: true }, window: "studio" };
          }
          return {
            rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
            layout: { kind: "list", splitView: true },
            window: "studio",
          };
        }
      }

      if (!config.teamId) {
        return missingFigmaTeamAnswer();
      }

      const tag = cacheTag(config.accessToken, config.teamId);

      if (ctx.command === "projects") {
        const cacheKey = `figma:projects:${tag}`;
        try {
          let payload: TeamProjectsPayload | undefined;
          const persisted = await ctx.cache.get(cacheKey);
          if (persisted) {
            try {
              const parsed = JSON.parse(persisted) as { expiresAt: number; data: TeamProjectsPayload };
              if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data?.projects)) {
                payload = parsed.data;
              }
            } catch {
              // Ignore corrupted cache entry.
            }
          }
          if (!payload) {
            activeCtx = ctx;
            payload = await projectsMemo(cacheKey);
            await ctx.cache.set(
              cacheKey,
              JSON.stringify({ expiresAt: Date.now() + LIST_MEMO_MS, data: payload }),
            );
          }

          const rows = buildFigmaProjectRows(payload.projects, payload.teamName, text);
          if (rows.length === 0) {
            return {
              rows: [],
              layout: { kind: "list", splitView: true },
              window: "studio",
              emptyView: {
                title: text.trim() ? "No matching Figma projects" : "No projects in this Figma team",
                description: "Verify your Team ID and Personal Access Token permissions.",
                icon: "folder",
              },
            };
          }
          return { rows, layout: { kind: "list", splitView: true }, window: "studio" };
        } catch (error) {
          if (isAbortError(error, ctx.signal)) {
            return { rows: [], layout: { kind: "list", splitView: true }, window: "studio" };
          }
          return {
            rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
            layout: { kind: "list", splitView: true },
            window: "studio",
          };
        }
      }

      const cacheKey = `figma:files:${tag}`;
      try {
        let payload: TeamFilesPayload | undefined;
        const persisted = await ctx.cache.get(cacheKey);
        if (persisted) {
          try {
            const parsed = JSON.parse(persisted) as { expiresAt: number; data: TeamFilesPayload };
            if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data?.files)) {
              payload = parsed.data;
            }
          } catch {
            // Ignore corrupted cache entry.
          }
        }
        if (!payload) {
          activeCtx = ctx;
          payload = await filesMemo(cacheKey);
          await ctx.cache.set(
            cacheKey,
            JSON.stringify({ expiresAt: Date.now() + LIST_MEMO_MS, data: payload }),
          );
        }

        const selected = ctx.filter ?? "all";
        const filter = projectFilter(payload.projects, selected);
        const rows = buildFigmaFileRows(payload.files, text, selected);
        if (rows.length === 0) {
          return {
            rows: [],
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter,
            emptyView: {
              title: text.trim() ? "No matching Figma files" : "No Figma files found",
              description: "Try a different filename or switch project filter.",
              icon: "image",
            },
          };
        }
        return { rows, layout: { kind: "list", splitView: true }, window: "studio", filter };
      } catch (error) {
        if (isAbortError(error, ctx.signal)) {
          return { rows: [], layout: { kind: "list", splitView: true }, window: "studio" };
        }
        return {
          rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
          layout: { kind: "list", splitView: true },
          window: "studio",
        };
      }
    },

    async action(_row, act, ctx: ActionContext) {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        clearCaches();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed Figma workspace" };
      }
      return {};
    },
  };
}

export default createFigmaPlugin();
