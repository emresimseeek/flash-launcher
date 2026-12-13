// Row builders for Jira Cloud issues and configuration setup states.

import type { Action, BadgeTone, MetadataEntry, Row, RowBadge } from "#flash";

import { extractAdfText, type JiraIssue } from "./client.ts";

function statusTone(categoryKey: string | undefined): BadgeTone {
  switch (categoryKey) {
    case "done":
      return "success";
    case "indeterminate":
      return "accent";
    case "new":
      return "warning";
    default:
      return "neutral";
  }
}

function priorityTone(name: string | undefined): BadgeTone {
  switch ((name ?? "").toLowerCase()) {
    case "highest":
    case "blocker":
    case "critical":
      return "danger";
    case "high":
      return "warning";
    default:
      return "neutral";
  }
}

function browseUrlFor(issue: JiraIssue): string | undefined {
  if (typeof issue.self === "string" && /^https:\/\/[^/]+\.atlassian\.net\//i.test(issue.self)) {
    const idx = issue.self.indexOf("/rest/");
    if (idx > 0) {
      return `${issue.self.slice(0, idx)}/browse/${issue.key}`;
    }
  }
  return undefined;
}

export function buildMissingConfigRow(missingFields: readonly string[]): Row {
  const list = missingFields.join(", ");
  return {
    id: "setup:jira-config",
    title: "Configure Jira Cloud Credentials",
    subtitle: `Missing ${list} — open plugin settings to connect Jira Cloud`,
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      {
        kind: "openUrl",
        title: "Create Atlassian API Token",
        url: "https://id.atlassian.com/manage-profile/security/api-tokens",
      },
    ],
  };
}

export function buildCreateJiraActionRow(initialSummary: string): Row {
  const title = initialSummary.length > 0
    ? `Create Jira Issue “${initialSummary}”…`
    : "Create New Jira Issue…";
  return {
    id: "cmd:create-jira",
    title,
    subtitle: "Open the native form to create a Jira Cloud issue",
    section: "Create",
    icon: "plus",
    badges: [{ text: "Form", tone: "accent" }],
    detail: {
      markdown: "### Create Jira Cloud Issue\n\nPress Enter to open the native issue creation form.",
    },
    actions: [
      {
        kind: "run",
        id: "openCreateForm",
        title: "Open Issue Form",
        icon: "plus",
        data: { summary: initialSummary },
      },
    ],
  };
}

export function buildJiraIssueRow(issue: JiraIssue): Row {
  const fields = issue.fields ?? {};
  const summary = fields.summary?.trim() || "Untitled Issue";
  const statusName = fields.status?.name ?? "Unknown";
  const statusCat = fields.status?.statusCategory?.key;
  const issueType = fields.issuetype?.name ?? "Issue";
  const priorityName = fields.priority?.name ?? "Medium";
  const assignee = fields.assignee?.displayName ?? "Unassigned";
  const projectLabel = fields.project?.key
    ? `${fields.project.name ?? fields.project.key} (${fields.project.key})`
    : undefined;
  const updated = typeof fields.updated === "string" && fields.updated.length >= 10
    ? fields.updated.slice(0, 10)
    : undefined;

  const browseUrl = browseUrlFor(issue);
  const rawDesc = extractAdfText(fields.description).trim();
  const markdownDesc = rawDesc.length > 0
    ? rawDesc.length > 1400 ? `${rawDesc.slice(0, 1400)}\n\n…` : rawDesc
    : "_No description provided._";

  const badges: RowBadge[] = [
    { text: issue.key, tone: "accent" },
    { text: statusName, tone: statusTone(statusCat) },
    { text: priorityName, tone: priorityTone(priorityName) },
  ];

  const metadata: MetadataEntry[] = [
    { label: "Issue", text: issue.key, ...(browseUrl ? { url: browseUrl } : {}) },
    { label: "Status", text: statusName },
    { label: "Type", text: issueType },
    { label: "Priority", text: priorityName },
    { label: "Assignee", text: assignee },
    ...(projectLabel ? [{ label: "Project", text: projectLabel }] : []),
    ...(updated ? [{ label: "Updated", text: updated }] : []),
    ...(Array.isArray(fields.labels) && fields.labels.length > 0
      ? [{ label: "Labels", text: fields.labels.join(", ") }]
      : []),
  ];

  const actions: Action[] = [
    ...(browseUrl ? [{ kind: "openUrl" as const, title: "Open in Jira", url: browseUrl, icon: "globe" }] : []),
    { kind: "copyText", title: "Copy Issue Key", text: issue.key, icon: "copy" },
    ...(browseUrl ? [{ kind: "copyText" as const, title: "Copy Issue URL", text: browseUrl, icon: "copy" }] : []),
    { kind: "copyText", title: "Copy Key & Summary", text: `${issue.key}: ${summary}`, icon: "code" },
    { kind: "copyText", title: "Copy JQL Query", text: `key = "${issue.key}"`, icon: "search" },
    { kind: "pasteText", title: "Paste Issue Key", text: issue.key },
    { kind: "run", id: "openCreateForm", title: "Create New Issue…", icon: "plus" },
  ];

  return {
    id: `jira:${issue.id}`,
    title: summary,
    subtitle: `${assignee} · ${issueType}`,
    accessory: updated,
    section: statusName,
    icon: "doc",
    badges: badges.slice(0, 3),
    detail: {
      markdown: `# ${issue.key} · ${summary}\n\n${markdownDesc}`,
      metadata,
    },
    actions,
  };
}
