// Entry point for the Linear Flash plugin.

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
  createLinearIssue,
  isAbortError,
  LINEAR_SERVICE,
  listLinearIssues,
  resolveTeamByKey,
  searchLinearIssues,
  type LinearIssue,
} from "./src/client.ts";
import { buildCreatedIssueDetail, buildCreateIssueForm, CREATE_FORM_ID } from "./src/pages.ts";
import { buildCreateActionRow, buildLinearIssueRow, buildMissingApiKeyRow } from "./src/rows.ts";

const ISSUE_FILTERS: ListFilter["options"] = [
  { title: "Active", value: "active" },
  { title: "All", value: "all" },
  { title: "Backlog", value: "backlog" },
  { title: "Completed", value: "completed" },
];

function applyFilter(issues: readonly LinearIssue[], filter: string): readonly LinearIssue[] {
  if (filter === "all") return issues;
  if (filter === "backlog") {
    return issues.filter((i) => i.state?.type === "backlog" || i.state?.type === "triage");
  }
  if (filter === "completed") {
    return issues.filter((i) => i.state?.type === "completed" || i.state?.type === "canceled");
  }
  // "active"
  return issues.filter((i) => i.state?.type !== "completed" && i.state?.type !== "canceled");
}

function propString(data: unknown, key: string): string {
  if (typeof data !== "object" || data === null) return "";
  const val = (data as Record<string, unknown>)[key];
  return typeof val === "string" ? val : "";
}

export function createLinearPlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;
  let issuesCache = memo<readonly LinearIssue[]>(LIST_MEMO_MS, async () => []);

  function resetCache(): void {
    cacheEpoch += 1;
    issuesCache.clear();
  }

  function missingKeyAnswer(): QueryAnswer {
    return {
      rows: [buildMissingApiKeyRow()],
      layout: { kind: "list", splitView: false },
      emptyView: {
        title: "Linear API key required",
        description: "Open Settings and paste a Linear Personal API Key to browse and create issues.",
        icon: "key",
      },
    };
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
      const apiKey = settings.apiKey?.trim() ?? "";
      if (apiKey.length === 0) {
        return missingKeyAnswer();
      }
      const teamKey = settings.teamKey?.trim() ?? "";
      const trimmed = text.trim();
      const command = ctx.command ?? "issues";

      if (command === "create") {
        return {
          rows: [buildCreateActionRow(trimmed, teamKey)],
          layout: { kind: "list", splitView: true },
          window: "studio",
          emptyView: {
            title: "Create Linear Issue",
            description: "Type an issue title and press Enter to open the issue form.",
            icon: "plus",
          },
        };
      }

      if (trimmed.length > 0) {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
      }

      const activeFilter = ctx.filter ?? "active";
      const key = `lin:${cacheEpoch}:${teamKey}:${trimmed}`;
      issuesCache = memo<readonly LinearIssue[]>(
        trimmed.length > 0 ? SEARCH_MEMO_MS : LIST_MEMO_MS,
        () =>
          trimmed.length > 0
            ? searchLinearIssues(apiKey, trimmed, teamKey, ctx)
            : listLinearIssues(apiKey, teamKey, ctx),
        ctx.cache,
      );

      try {
        const raw = await issuesCache(key);
        const filtered = applyFilter(raw, activeFilter);
        const rows: Row[] = filtered.map(buildLinearIssueRow);
        if (ctx.views.includes("form")) {
          rows.push(buildCreateActionRow(trimmed, teamKey));
        }
        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter Linear issues",
            selected: activeFilter,
            style: "tabs",
            options: ISSUE_FILTERS,
          },
          emptyView: {
            title: "No Linear issues found",
            description: "Try another query, switch status filter, or create a new issue.",
            icon: "doc",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(LINEAR_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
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
        const apiKey = settings.apiKey?.trim() ?? "";
        if (apiKey.length === 0) {
          return { then: { kind: "openSettings" }, message: "Add a Linear API key first" };
        }
        const initialTitle = propString(act.data, "title");
        return {
          then: {
            kind: "push",
            view: buildCreateIssueForm(settings.teamKey?.trim() ?? "", initialTitle),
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
      if (page.id !== CREATE_FORM_ID) {
        return {};
      }
      const apiKey = settings.apiKey?.trim() ?? "";
      if (apiKey.length === 0) {
        return { errors: { _form: "Add a Linear Personal API Key in settings first." } };
      }
      const title = typeof values["title"] === "string" ? values["title"].trim() : "";
      const teamKey = typeof values["teamKey"] === "string" ? values["teamKey"].trim().toUpperCase() : "";
      const description = typeof values["description"] === "string" ? values["description"] : "";
      const priorityRaw = typeof values["priority"] === "string" ? Number(values["priority"]) : 0;

      const errors: Record<string, string> = {};
      if (title.length === 0) errors["title"] = "Enter an issue title";
      if (teamKey.length === 0) errors["teamKey"] = "Enter a Linear team key (e.g. ENG)";
      if (Object.keys(errors).length > 0) {
        return { errors };
      }

      try {
        const team = await resolveTeamByKey(apiKey, teamKey, ctx);
        if (!team) {
          return { errors: { teamKey: `Team "${teamKey}" not found in Linear` } };
        }
        const created = await createLinearIssue(
          apiKey,
          {
            teamId: team.id,
            title,
            description,
            priority: Number.isFinite(priorityRaw) ? priorityRaw : 0,
          },
          ctx,
        );
        resetCache();
        await ctx.cache.clear();
        return {
          then: { kind: "replace", view: buildCreatedIssueDetail(created) },
          message: `Created ${created.identifier}`,
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          errors: { _form: failureRow(LINEAR_SERVICE, failureOf(err, Date.now()), Date.now(), "token").title },
        };
      }
    },
  } satisfies Plugin;
}

export default createLinearPlugin();
