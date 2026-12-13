// GitHub REST API client (`api.github.com`) for repositories, pull requests, and issues.

import type { QueryContext } from "#flash";
import { fetchJson, queryString } from "#flash/helpers";

export const GITHUB_SERVICE = "GitHub";
const API_BASE = "https://api.github.com";

export interface GitHubOwner {
  readonly login?: string;
}

export interface GitHubRepo {
  readonly id: number;
  readonly name: string;
  readonly full_name: string;
  readonly description?: string | null;
  readonly html_url: string;
  readonly clone_url?: string;
  readonly ssh_url?: string;
  readonly private?: boolean;
  readonly fork?: boolean;
  readonly archived?: boolean;
  readonly language?: string | null;
  readonly stargazers_count?: number;
  readonly forks_count?: number;
  readonly open_issues_count?: number;
  readonly default_branch?: string;
  readonly updated_at?: string;
  readonly topics?: readonly string[];
  readonly owner?: GitHubOwner;
}

export interface GitHubLabel {
  readonly name?: string;
}

export interface GitHubIssueItem {
  readonly id: number;
  readonly number: number;
  readonly title: string;
  readonly state: string;
  readonly draft?: boolean;
  readonly html_url: string;
  readonly repository_url?: string;
  readonly body?: string | null;
  readonly comments?: number;
  readonly updated_at?: string;
  readonly created_at?: string;
  readonly user?: GitHubOwner | null;
  readonly labels?: readonly GitHubLabel[];
  readonly pull_request?: {
    readonly merged_at?: string | null;
  };
}

interface SearchResponse<T> {
  readonly items?: readonly T[];
}

function githubHeaders(token: string): Record<string, string> {
  return {
    Authorization: `Bearer ${token}`,
    Accept: "application/vnd.github+json",
    "X-GitHub-Api-Version": "2022-11-28",
  };
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) {
    return true;
  }
  return err instanceof Error && err.name === "AbortError";
}

export function repoNameFromApiUrl(url: string | undefined): string {
  if (!url) return "";
  const marker = "/repos/";
  const idx = url.indexOf(marker);
  return idx >= 0 ? url.slice(idx + marker.length) : "";
}

export async function fetchRepos(
  token: string,
  query: string,
  defaultOrg: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly GitHubRepo[]> {
  const trimmed = query.trim();
  const org = defaultOrg.trim();
  if (trimmed.length === 0 && org.length === 0) {
    const qs = queryString({
      sort: "updated",
      per_page: 25,
      affiliation: "owner,collaborator,organization_member",
    });
    const list = await fetchJson<GitHubRepo[]>(
      `${API_BASE}/user/repos${qs}`,
      ctx,
      { headers: githubHeaders(token) },
    );
    return Array.isArray(list) ? list : [];
  }
  const qualifiers: string[] = [];
  if (trimmed.length > 0) qualifiers.push(trimmed);
  if (org.length > 0 && !/\b(?:org|user|repo):/i.test(trimmed)) {
    qualifiers.push(`user:${org}`);
  }
  const qs = queryString({
    q: qualifiers.join(" "),
    sort: "updated",
    per_page: 25,
  });
  const res = await fetchJson<SearchResponse<GitHubRepo>>(
    `${API_BASE}/search/repositories${qs}`,
    ctx,
    { headers: githubHeaders(token) },
  );
  return Array.isArray(res?.items) ? res.items : [];
}

export async function fetchIssuesOrPrs(
  token: string,
  kind: "pr" | "issue",
  query: string,
  filter: string,
  defaultOrg: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly GitHubIssueItem[]> {
  const trimmed = query.trim();
  const org = defaultOrg.trim();
  const parts: string[] = [kind === "pr" ? "is:pr" : "is:issue"];

  if (filter === "open") {
    parts.push("is:open");
  } else if (filter === "merged" && kind === "pr") {
    parts.push("is:merged");
  } else if (filter === "closed") {
    parts.push("is:closed");
  }

  if (org.length > 0 && !/\b(?:org|user|repo):/i.test(trimmed)) {
    parts.push(`user:${org}`);
  } else if (trimmed.length === 0) {
    parts.push("involves:@me");
  }

  if (trimmed.length > 0) {
    parts.push(trimmed);
  }

  const qs = queryString({
    q: parts.join(" "),
    sort: "updated",
    per_page: 25,
  });
  const res = await fetchJson<SearchResponse<GitHubIssueItem>>(
    `${API_BASE}/search/issues${qs}`,
    ctx,
    { headers: githubHeaders(token) },
  );
  return Array.isArray(res?.items) ? res.items : [];
}
