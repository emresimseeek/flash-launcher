// Entry point for the Jira Cloud Flash plugin.

import type {
  ActionContext,
  ActionResult,
  FieldValue,
  ListFilter,
  Plugin,
  PluginSettings,
  QueryAnswer,
  QueryContext,
  Row,
  SubmitResult,
} from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  LIST_MEMO_MS,
  memo,
  SEARCH_MEMO_MS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";

import {
  createJiraIssue,
  isAbortError,
  JIRA_SERVICE,
  searchJiraIssues,
  type JiraConfig,
  type JiraIssue,
} from "./src/client.ts";
import {
  buildCreatedJiraDetail,
  buildCreateJiraForm,
  CREATE_JIRA_FORM_ID,
} from "./src/pages.ts";
import {
  buildCreateJiraActionRow,
  buildJiraIssueRow,
  buildMissingConfigRow,
} from "./src/rows.ts";

const STATUS_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "To Do", value: "todo" },
  { title: "In Progress", value: "inprogress" },
  { title: "Done", value: "done" },
];

function readConfig(settings: PluginSettings): { config?: JiraConfig; missing: string[] } {
  const apiToken = settings.apiToken?.trim() ?? "";
  const cloudId = settings.cloudId?.trim() ?? "";
  const email = settings.email?.trim() ?? "";
  const missing: string[] = [];
  if (apiToken.length === 0) missing.push("API Token");
  if (cloudId.length === 0) missing.push("Cloud ID");
  if (email.length === 0) missing.push("Account Email");
  if (missing.length > 0) return { missing };
  return { config: { apiToken, cloudId, email }, missing: [] };
}

function propString(data: unknown, key: string): string {
  if (typeof data !== "object" || data === null) return "";
  const val = (data as Record<string, unknown>)[key];
  return typeof val === "string" ? val : "";
}

export function createJiraPlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;
  let searchCache = memo<readonly JiraIssue[]>(LIST_MEMO_MS, async () => []);

  function resetCache(): void {
    cacheEpoch += 1;
    searchCache.clear();
  }

  return {
    start(nextSettings: PluginSettings) {
      settings = nextSettings;
      resetCache();
    },
    settingsChanged(nextSettings: PluginSettings) {
      settings = nextSettings;
      resetCache();
    },
    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      const { config, missing } = readConfig(settings);
      if (!config) {
        return {
          rows: [buildMissingConfigRow(missing)],
          layout: { kind: "list", splitView: false },
          emptyView: {
            title: "Jira Cloud setup required",
            description: `Open Settings and configure ${missing.join(", ")} to browse and create Jira issues.`,
            icon: "key",
          },
        };
      }

      const trimmed = text.trim();
      const command = ctx.command ?? "issues";
      if (command === "create") {
        return {
          rows: [buildCreateJiraActionRow(trimmed)],
          layout: { kind: "list", splitView: true },
          window: "studio",
          emptyView: {
            title: "Create Jira Issue",
            description: "Type an issue summary and press Enter to open the form.",
            icon: "plus",
          },
        };
      }

      if (trimmed.length > 0) {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
      }

      const statusFilter = ctx.filter ?? "all";
      const cacheKey = `jira:${cacheEpoch}:${config.cloudId}:${statusFilter}:${trimmed}`;
      searchCache = memo<readonly JiraIssue[]>(
        trimmed.length > 0 ? SEARCH_MEMO_MS : LIST_MEMO_MS,
        () => searchJiraIssues(config, trimmed, statusFilter, ctx),
        ctx.cache,
      );

      try {
        const issues = await searchCache(cacheKey);
        const rows: Row[] = issues.map(buildJiraIssueRow);
        if (ctx.views.includes("form")) {
          rows.push(buildCreateJiraActionRow(trimmed));
        }
        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter Jira status",
            selected: statusFilter,
            style: "tabs",
            options: STATUS_FILTERS,
          },
          emptyView: {
            title: "No Jira issues found",
            description: "Try searching by issue key (e.g. PLAT-42), summary keywords, or switching status tabs.",
            icon: "doc",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(JIRA_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
          layout: { kind: "list", splitView: false },
        };
      }
    },
    async action(_row, act, ctx: ActionContext): Promise<ActionResult> {
      if (isRetry(act)) {
        resetCache();
        await ctx.cache.clear();
        return { refresh: true };
      }
      if (act.id === "openCreateForm") {
        const { config } = readConfig(settings);
        if (!config) {
          return { then: { kind: "openSettings" }, message: "Configure Jira Cloud settings first" };
        }
        return {
          then: {
            kind: "push",
            view: buildCreateJiraForm(propString(act.data, "summary")),
          },
        };
      }
      return {};
    },
    async submit(
      page: { id: string },
      values: Record<string, FieldValue>,
      ctx: ActionContext,
    ): Promise<SubmitResult> {
      if (page.id !== CREATE_JIRA_FORM_ID) {
        return {};
      }
      const { config, missing } = readConfig(settings);
      if (!config) {
        return { errors: { _form: `Configure ${missing.join(", ")} in settings first.` } };
      }
      const projectKey = typeof values["projectKey"] === "string" ? values["projectKey"].trim().toUpperCase() : "";
      const issueType = typeof values["issueType"] === "string" ? values["issueType"].trim() : "Task";
      const summary = typeof values["summary"] === "string" ? values["summary"].trim() : "";
      const priority = typeof values["priority"] === "string" ? values["priority"].trim() : "Medium";
      const description = typeof values["description"] === "string" ? values["description"] : "";

      const errors: Record<string, string> = {};
      if (projectKey.length === 0) errors["projectKey"] = "Enter a Jira project key (e.g. PLAT)";
      if (summary.length === 0) errors["summary"] = "Enter an issue summary";
      if (Object.keys(errors).length > 0) {
        return { errors };
      }

      try {
        const created = await createJiraIssue(
          config,
          { projectKey, issueType, summary, priority, description },
          ctx,
        );
        resetCache();
        await ctx.cache.clear();
        return {
          then: {
            kind: "replace",
            view: buildCreatedJiraDetail(created, summary, projectKey, issueType, description),
          },
          message: `Created ${created.key}`,
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          errors: { _form: failureRow(JIRA_SERVICE, failureOf(err, Date.now()), Date.now(), "token").title },
        };
      }
    },
  } satisfies Plugin;
}

export default createJiraPlugin();
