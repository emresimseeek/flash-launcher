// Entry point for the GitHub Flash plugin.

import type {
  ActionContext,
  ActionResult,
  ListFilter,
  Plugin,
  PluginSettings,
  QueryAnswer,
  QueryContext,
  Row,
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
  fetchIssuesOrPrs,
  fetchRepos,
  GITHUB_SERVICE,
  isAbortError,
  type GitHubIssueItem,
  type GitHubRepo,
} from "./src/client.ts";
import { buildIssueOrPrRow, buildMissingTokenRow, buildRepoRow } from "./src/rows.ts";

const REPO_FILTERS: ListFilter["options"] = [
  { title: "All", value: "all" },
  { title: "Public", value: "public" },
  { title: "Private", value: "private" },
  { title: "Forks", value: "forks" },
];

const PR_FILTERS: ListFilter["options"] = [
  { title: "Open", value: "open" },
  { title: "Merged", value: "merged" },
  { title: "Closed", value: "closed" },
  { title: "All", value: "all" },
];

const ISSUE_FILTERS: ListFilter["options"] = [
  { title: "Open", value: "open" },
  { title: "Closed", value: "closed" },
  { title: "All", value: "all" },
];

function filterRepos(repos: readonly GitHubRepo[], filter: string): readonly GitHubRepo[] {
  if (filter === "public") return repos.filter((r) => !r.private);
  if (filter === "private") return repos.filter((r) => Boolean(r.private));
  if (filter === "forks") return repos.filter((r) => Boolean(r.fork));
  return repos;
}

export function createGitHubPlugin(): Plugin {
  let settings: PluginSettings = {};
  let cacheEpoch = 0;

  let repoCache = memo<readonly GitHubRepo[]>(SEARCH_MEMO_MS, async () => []);
  let issueCache = memo<readonly GitHubIssueItem[]>(LIST_MEMO_MS, async () => []);

  function resetCaches(): void {
    cacheEpoch += 1;
    repoCache.clear();
    issueCache.clear();
  }

  function missingTokenAnswer(): QueryAnswer {
    return {
      rows: [buildMissingTokenRow()],
      layout: { kind: "list", splitView: false },
      emptyView: {
        title: "GitHub token required",
        description: "Open Settings and add a Personal Access Token to browse repositories, pull requests, and issues.",
        icon: "key",
      },
    };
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
        return missingTokenAnswer();
      }

      const command = ctx.command ?? "repos";
      const defaultOrg = settings.defaultOrg?.trim() ?? "";
      const trimmed = text.trim();

      if (trimmed.length > 0) {
        await waitForTypingPause(ctx, TYPING_PAUSE_MS);
      }

      const epoch = cacheEpoch;
      if (command === "prs" || command === "issues") {
        const kind = command === "prs" ? "pr" : "issue";
        const activeFilter = ctx.filter ?? "open";
        const cacheKey = `gh:${epoch}:${kind}:${activeFilter}:${defaultOrg}:${trimmed}`;
        issueCache = memo<readonly GitHubIssueItem[]>(
          trimmed.length > 0 ? SEARCH_MEMO_MS : LIST_MEMO_MS,
          () => fetchIssuesOrPrs(token, kind, trimmed, activeFilter, defaultOrg, ctx),
          ctx.cache,
        );
        try {
          const items = await issueCache(cacheKey);
          const rows: Row[] = items.map((item) => buildIssueOrPrRow(item, kind));
          return {
            rows,
            layout: { kind: "list", splitView: true },
            window: "studio",
            filter: {
              placeholder: kind === "pr" ? "Filter PRs" : "Filter issues",
              selected: activeFilter,
              style: "tabs",
              options: kind === "pr" ? PR_FILTERS : ISSUE_FILTERS,
            },
            emptyView: {
              title: kind === "pr" ? "No pull requests found" : "No issues found",
              description: "Try a different query, state tab, or default organization in settings.",
              icon: kind === "pr" ? "code" : "doc",
            },
          };
        } catch (err) {
          if (isAbortError(err, ctx.signal)) throw err;
          return {
            rows: [failureRow(GITHUB_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
            layout: { kind: "list", splitView: false },
          };
        }
      }

      // Default command: repos
      const activeFilter = ctx.filter ?? "all";
      const cacheKey = `gh:${epoch}:repos:${defaultOrg}:${trimmed}`;
      repoCache = memo<readonly GitHubRepo[]>(
        trimmed.length > 0 ? SEARCH_MEMO_MS : LIST_MEMO_MS,
        () => fetchRepos(token, trimmed, defaultOrg, ctx),
        ctx.cache,
      );
      try {
        const repos = await repoCache(cacheKey);
        const rows = filterRepos(repos, activeFilter).map(buildRepoRow);
        return {
          rows,
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter: {
            placeholder: "Filter repositories",
            selected: activeFilter,
            style: "tabs",
            options: REPO_FILTERS,
          },
          emptyView: {
            title: "No repositories found",
            description: "Type a repository name or adjust your Default Organization setting.",
            icon: "code",
          },
        };
      } catch (err) {
        if (isAbortError(err, ctx.signal)) throw err;
        return {
          rows: [failureRow(GITHUB_SERVICE, failureOf(err, Date.now()), Date.now(), "token")],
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
      return {};
    },
  } satisfies Plugin;
}

export default createGitHubPlugin();
