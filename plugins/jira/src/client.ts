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

function applyAdfMarks(text: string, marks: unknown): string {
  if (!Array.isArray(marks) || marks.length === 0) return text;
  let out = text;
  for (const mark of marks) {
    if (typeof mark !== "object" || mark === null) continue;
    const m = mark as { type?: unknown; attrs?: { href?: unknown } };
    if (m.type === "code") {
      out = `\`${out}\``;
    } else if (m.type === "strong") {
      out = `**${out}**`;
    } else if (m.type === "em") {
      out = `*${out}*`;
    } else if (m.type === "strike") {
      out = `~~${out}~~`;
    } else if (m.type === "link" && typeof m.attrs?.href === "string" && /^https?:\/\//i.test(m.attrs.href)) {
      out = `[${out}](${m.attrs.href})`;
    }
  }
  return out;
}

function renderAdfPlain(node: unknown): string {
  if (typeof node === "string") return node;
  if (typeof node !== "object" || node === null) return "";
  const rec = node as { type?: unknown; text?: unknown; content?: unknown };
  if (rec.type === "text" && typeof rec.text === "string") return rec.text;
  if (rec.type === "hardBreak") return "\n";
  if (!Array.isArray(rec.content)) return "";
  return rec.content.map(renderAdfPlain).join("");
}

export function extractAdfText(node: unknown): string {
  if (typeof node === "string") return node;
  if (typeof node !== "object" || node === null) return "";
  const rec = node as {
    type?: unknown;
    text?: unknown;
    marks?: unknown;
    attrs?: Record<string, unknown>;
    content?: unknown;
  };
  if (rec.type === "text" && typeof rec.text === "string") {
    return applyAdfMarks(rec.text, rec.marks);
  }
  if (rec.type === "hardBreak") {
    return "\n";
  }
  if (rec.type === "rule") {
    return "---\n\n";
  }
  if (rec.type === "mention") {
    const raw = typeof rec.attrs?.["text"] === "string" ? rec.attrs["text"].trim() : "";
    return raw.length > 0 ? (raw.startsWith("@") ? raw : `@${raw}`) : "";
  }
  if (rec.type === "inlineCard") {
    const url = typeof rec.attrs?.["url"] === "string" ? rec.attrs["url"] : "";
    return url;
  }
  if (rec.type === "status") {
    const label = typeof rec.attrs?.["text"] === "string" ? rec.attrs["text"].trim() : "";
    return label.length > 0 ? `\`${label}\`` : "";
  }
  if (rec.type === "codeBlock") {
    const lang = typeof rec.attrs?.["language"] === "string" ? rec.attrs["language"].trim() : "";
    const code = renderAdfPlain(rec).replace(/\n+$/, "");
    return `\`\`\`${lang}\n${code}\n\`\`\`\n\n`;
  }
  if (!Array.isArray(rec.content)) return "";

  if (rec.type === "bulletList") {
    const items = rec.content
      .map((item) => extractAdfText(item).trim())
      .filter((line) => line.length > 0)
      .map((line) => `- ${line.replace(/\n+/g, "\n  ")}`);
    return items.length > 0 ? `${items.join("\n")}\n\n` : "";
  }
  if (rec.type === "orderedList") {
    const items = rec.content
      .map((item) => extractAdfText(item).trim())
      .filter((line) => line.length > 0)
      .map((line, idx) => `${idx + 1}. ${line.replace(/\n+/g, "\n   ")}`);
    return items.length > 0 ? `${items.join("\n")}\n\n` : "";
  }
  if (rec.type === "blockquote") {
    const inner = rec.content
      .map((child) => extractAdfText(child).trim())
      .filter((s) => s.length > 0)
      .join("\n\n");
    if (inner.length === 0) return "";
    return `${inner.split("\n").map((line) => `> ${line}`).join("\n")}\n\n`;
  }

  const parts = rec.content.map((child) => extractAdfText(child)).filter((s) => s.length > 0);
  if (rec.type === "heading") {
    const rawLevel = typeof rec.attrs?.["level"] === "number" ? rec.attrs["level"] : 2;
    const hashes = "#".repeat(Math.min(6, Math.max(2, rawLevel + 1)));
    return parts.length > 0 ? `${hashes} ${parts.join("").trim()}\n\n` : "";
  }
  if (rec.type === "paragraph") {
    return parts.length > 0 ? `${parts.join("")}\n\n` : "";
  }
  if (rec.type === "listItem") {
    return parts.join("").trim();
  }
  if (rec.type === "doc") {
    return parts.join("").replace(/\n{3,}/g, "\n\n").trim();
  }
  return parts.join(" ");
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
