// Linear GraphQL API client (`api.linear.app/graphql`).

import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, WRITE_TIMEOUT_MS } from "#flash/helpers";

export const LINEAR_SERVICE = "Linear";
const GRAPHQL_URL = "https://api.linear.app/graphql";

export interface LinearState {
  readonly name?: string;
  readonly type?: string;
}

export interface LinearTeam {
  readonly id: string;
  readonly key: string;
  readonly name?: string;
}

export interface LinearUser {
  readonly name?: string;
  readonly displayName?: string;
}

export interface LinearLabel {
  readonly name?: string;
}

export interface LinearIssue {
  readonly id: string;
  readonly identifier: string;
  readonly title: string;
  readonly description?: string | null;
  readonly url: string;
  readonly branchName?: string | null;
  readonly priority?: number;
  readonly updatedAt?: string;
  readonly state?: LinearState | null;
  readonly team?: LinearTeam | null;
  readonly assignee?: LinearUser | null;
  readonly labels?: { readonly nodes?: readonly LinearLabel[] } | null;
}

interface GraphQlEnvelope<T> {
  readonly data?: T;
  readonly errors?: ReadonlyArray<{ readonly message?: string }>;
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

async function linearGraphQl<T>(
  apiKey: string,
  query: string,
  variables: Record<string, unknown>,
  ctx: Pick<QueryContext, "signal">,
  timeoutMs?: number,
): Promise<T> {
  const response = await fetchWithTimeout(
    GRAPHQL_URL,
    {
      method: "POST",
      headers: {
        Authorization: apiKey,
        "Content-Type": "application/json",
      },
      body: JSON.stringify({ query, variables }),
    },
    ctx,
    timeoutMs,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const res = (await response.json()) as GraphQlEnvelope<T>;
  if (Array.isArray(res.errors) && res.errors.length > 0) {
    const msg = res.errors[0]?.message ?? "Linear GraphQL error";
    if (/auth|unauthori[sz]ed|invalid.*key/i.test(msg)) {
      throw new HttpError(401, msg);
    }
    throw new HttpError(400, msg);
  }
  if (res.data === undefined) {
    throw new HttpError(502, "Empty Linear GraphQL response");
  }
  return res.data;
}

const ISSUE_FIELDS = `
  id
  identifier
  title
  description
  url
  branchName
  priority
  updatedAt
  state { name type }
  team { id key name }
  assignee { name displayName }
  labels(first: 6) { nodes { name } }
`;

export async function listLinearIssues(
  apiKey: string,
  teamKey: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly LinearIssue[]> {
  const cleanTeam = teamKey.trim().toUpperCase();
  const query = cleanTeam.length > 0
    ? `query ListIssues($teamKey: String!) {
        issues(first: 25, orderBy: updatedAt, filter: { team: { key: { eq: $teamKey } } }) {
          nodes { ${ISSUE_FIELDS} }
        }
      }`
    : `query ListIssues {
        issues(first: 25, orderBy: updatedAt) {
          nodes { ${ISSUE_FIELDS} }
        }
      }`;
  const data = await linearGraphQl<{ issues?: { nodes?: readonly LinearIssue[] } }>(
    apiKey,
    query,
    cleanTeam.length > 0 ? { teamKey: cleanTeam } : {},
    ctx,
  );
  return Array.isArray(data.issues?.nodes) ? data.issues.nodes : [];
}

export async function searchLinearIssues(
  apiKey: string,
  term: string,
  teamKey: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly LinearIssue[]> {
  const cleanTeam = teamKey.trim().toUpperCase();
  const query = `query SearchIssues($term: String!) {
    issueSearch(query: $term, first: 25) {
      nodes { ${ISSUE_FIELDS} }
    }
  }`;
  const data = await linearGraphQl<{ issueSearch?: { nodes?: readonly LinearIssue[] } }>(
    apiKey,
    query,
    { term: term.trim() },
    ctx,
  );
  const nodes = Array.isArray(data.issueSearch?.nodes) ? data.issueSearch.nodes : [];
  if (cleanTeam.length === 0) return nodes;
  return nodes.filter((issue) => (issue.team?.key ?? "").toUpperCase() === cleanTeam);
}

export async function resolveTeamByKey(
  apiKey: string,
  teamKey: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<LinearTeam | null> {
  const cleanKey = teamKey.trim().toUpperCase();
  if (cleanKey.length === 0) return null;
  const query = `query FindTeam($key: String!) {
    teams(filter: { key: { eq: $key } }, first: 1) {
      nodes { id key name }
    }
  }`;
  const data = await linearGraphQl<{ teams?: { nodes?: readonly LinearTeam[] } }>(
    apiKey,
    query,
    { key: cleanKey },
    ctx,
  );
  return data.teams?.nodes?.[0] ?? null;
}

export interface CreateLinearIssueInput {
  readonly teamId: string;
  readonly title: string;
  readonly description?: string;
  readonly priority?: number;
}

export async function createLinearIssue(
  apiKey: string,
  input: CreateLinearIssueInput,
  ctx: Pick<QueryContext, "signal">,
): Promise<LinearIssue> {
  const query = `mutation CreateIssue($input: IssueCreateInput!) {
    issueCreate(input: $input) {
      success
      issue { ${ISSUE_FIELDS} }
    }
  }`;
  const payload: Record<string, unknown> = {
    teamId: input.teamId,
    title: input.title,
  };
  if (input.description && input.description.trim().length > 0) {
    payload["description"] = input.description.trim();
  }
  if (typeof input.priority === "number" && input.priority >= 0 && input.priority <= 4) {
    payload["priority"] = input.priority;
  }
  const data = await linearGraphQl<{
    issueCreate?: { success?: boolean; issue?: LinearIssue };
  }>(apiKey, query, { input: payload }, ctx, WRITE_TIMEOUT_MS);
  const issue = data.issueCreate?.issue;
  if (!data.issueCreate?.success || !issue) {
    throw new HttpError(400, "Linear did not confirm issue creation");
  }
  return issue;
}
