// Jira Cloud REST API v3 client via `api.atlassian.com/ex/jira/<cloudId>/rest/api/3`.

import type { QueryContext } from "#flash";
import { fetchJson, fetchWithTimeout, HttpError, queryString, WRITE_TIMEOUT_MS } from "#flash/helpers";

export const JIRA_SERVICE = "Jira Cloud";
const GATEWAY_BASE = "https://api.atlassian.com/ex/jira";
const BASE64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

export interface JiraConfig {
  readonly apiToken: string;
  readonly cloudId: string;
  readonly email: string;
}

export interface JiraStatus {
  readonly name?: string;
  readonly statusCategory?: {
    readonly key?: string;
    readonly name?: string;
  };
}

export interface JiraIssueFields {
  readonly summary?: string;
  readonly description?: unknown;
  readonly updated?: string;
  readonly status?: JiraStatus | null;
  readonly priority?: { readonly name?: string } | null;
  readonly issuetype?: { readonly name?: string } | null;
  readonly assignee?: { readonly displayName?: string } | null;
  readonly project?: { readonly key?: string; readonly name?: string } | null;
  readonly labels?: readonly string[];
}

export interface JiraIssue {
  readonly id: string;
  readonly key: string;
  readonly self?: string;
  readonly fields?: JiraIssueFields;
}

export interface CreatedJiraIssue {
  readonly id: string;
  readonly key: string;
  readonly self?: string;
}

interface JiraSearchResponse {
  readonly issues?: readonly JiraIssue[];
}

export function isAbortError(err: unknown, signal?: AbortSignal): boolean {
  if (signal?.aborted) return true;
  return err instanceof Error && err.name === "AbortError";
}

export function encodeBase64Utf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const b0 = bytes[i] ?? 0;
    const b1 = bytes[i + 1] ?? 0;
    const b2 = bytes[i + 2] ?? 0;
    const triplet = (b0 << 16) | (b1 << 8) | b2;
    out += BASE64_CHARS[(triplet >>> 18) & 0x3f];
    out += BASE64_CHARS[(triplet >>> 12) & 0x3f];
    out += i + 1 < bytes.length ? BASE64_CHARS[(triplet >>> 6) & 0x3f] : "=";
    out += i + 2 < bytes.length ? BASE64_CHARS[triplet & 0x3f] : "=";
  }
  return out;
}

function jiraHeaders(cfg: JiraConfig): Record<string, string> {
  return {
    Authorization: `Basic ${encodeBase64Utf8(`${cfg.email}:${cfg.apiToken}`)}`,
    Accept: "application/json",
    "Content-Type": "application/json",
  };
}

function apiUrl(cloudId: string, path: string): string {
  return `${GATEWAY_BASE}/${encodeURIComponent(cloudId)}/rest/api/3${path}`;
}

export function extractAdfText(node: unknown): string {
  if (typeof node === "string") return node;
  if (typeof node !== "object" || node === null) return "";
  const rec = node as { type?: unknown; text?: unknown; content?: unknown };
  if (rec.type === "text" && typeof rec.text === "string") {
    return rec.text;
  }
  if (rec.type === "hardBreak") {
    return "\n";
  }
  if (!Array.isArray(rec.content)) return "";
  const parts = rec.content.map((child) => extractAdfText(child)).filter((s) => s.length > 0);
  if (rec.type === "paragraph" || rec.type === "heading" || rec.type === "listItem") {
    return parts.join("") + "\n\n";
  }
  return parts.join(rec.type === "doc" ? "" : " ");
}

function escapeJql(text: string): string {
  return text.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
}

export function buildJql(query: string, statusFilter: string): string {
  const clauses: string[] = [];
  const trimmed = query.trim();

  if (/^[A-Z][A-Z0-9]+-\d+$/i.test(trimmed)) {
    clauses.push(`key = "${trimmed.toUpperCase()}"`);
  } else if (trimmed.length > 0) {
    const escaped = escapeJql(trimmed);
    clauses.push(`(summary ~ "${escaped}" OR description ~ "${escaped}")`);
  }

  if (statusFilter === "todo") {
    clauses.push('statusCategory = "To Do"');
  } else if (statusFilter === "inprogress") {
    clauses.push('statusCategory = "In Progress"');
  } else if (statusFilter === "done") {
    clauses.push('statusCategory = "Done"');
  }

  const where = clauses.length > 0 ? clauses.join(" AND ") : "updated >= -90d";
  return `${where} ORDER BY updated DESC`;
}

export async function searchJiraIssues(
  cfg: JiraConfig,
  query: string,
  statusFilter: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<readonly JiraIssue[]> {
  const qs = queryString({
    jql: buildJql(query, statusFilter),
    maxResults: 25,
    fields: "summary,status,priority,issuetype,assignee,project,updated,description,labels",
  });
  const res = await fetchJson<JiraSearchResponse>(
    `${apiUrl(cfg.cloudId, "/search/jql")}${qs}`,
    ctx,
    { headers: jiraHeaders(cfg) },
  );
  return Array.isArray(res?.issues) ? res.issues : [];
}

export interface CreateJiraIssueInput {
  readonly projectKey: string;
  readonly issueType: string;
  readonly summary: string;
  readonly priority?: string;
  readonly description?: string;
}

export async function createJiraIssue(
  cfg: JiraConfig,
  input: CreateJiraIssueInput,
  ctx: Pick<QueryContext, "signal">,
): Promise<CreatedJiraIssue> {
  const fields: Record<string, unknown> = {
    project: { key: input.projectKey.trim().toUpperCase() },
    issuetype: { name: input.issueType },
    summary: input.summary.trim(),
  };
  if (input.priority && input.priority.length > 0) {
    fields["priority"] = { name: input.priority };
  }
  const desc = input.description?.trim() ?? "";
  if (desc.length > 0) {
    fields["description"] = {
      type: "doc",
      version: 1,
      content: desc.split(/\r?\n\r?\n/).map((para) => ({
        type: "paragraph",
        content: [{ type: "text", text: para }],
      })),
    };
  }
  const response = await fetchWithTimeout(
    apiUrl(cfg.cloudId, "/issue"),
    {
      method: "POST",
      headers: jiraHeaders(cfg),
      body: JSON.stringify({ fields }),
    },
    ctx,
    WRITE_TIMEOUT_MS,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  return (await response.json()) as CreatedJiraIssue;
}
