// Row builders for Linear issues and setup/create actions.

import type { Action, BadgeTone, MetadataEntry, Row, RowBadge } from "#flash";

import type { LinearIssue } from "./client.ts";
import { priorityLabel } from "./pages.ts";

function priorityTone(priority: number | undefined): BadgeTone {
  switch (priority) {
    case 1:
      return "danger";
    case 2:
      return "warning";
    case 3:
      return "accent";
    default:
      return "neutral";
  }
}

function stateTone(type: string | undefined): BadgeTone {
  switch (type) {
    case "started":
      return "accent";
    case "completed":
      return "success";
    case "canceled":
      return "danger";
    case "backlog":
    case "triage":
      return "warning";
    default:
      return "neutral";
  }
}

function shortDate(iso: string | undefined): string | undefined {
  return typeof iso === "string" && iso.length >= 10 ? iso.slice(0, 10) : undefined;
}

export function buildMissingApiKeyRow(): Row {
  return {
    id: "setup:linear-key",
    title: "Add Linear Personal API Key",
    subtitle: "Open plugin settings to paste your Linear API key",
    icon: "key",
    badges: [{ text: "Setup", tone: "warning" }],
    actions: [
      { kind: "openSettings", title: "Open Settings" },
      { kind: "openUrl", title: "Open Linear API Settings", url: "https://linear.app/settings/api" },
    ],
  };
}

export function buildCreateActionRow(initialTitle: string, teamKey: string): Row {
  const label = initialTitle.length > 0 ? `Create Linear Issue “${initialTitle}”…` : "Create New Linear Issue…";
  return {
    id: "cmd:create-issue",
    title: label,
    subtitle: teamKey ? `Team ${teamKey.toUpperCase()} · Opens native issue form` : "Opens native Linear issue form",
    section: "Create",
    icon: "plus",
    badges: [{ text: "Form", tone: "accent" }],
    detail: {
      markdown: `### Create Linear Issue\n\nOpen the native form to create a new issue${teamKey ? ` in team **${teamKey.toUpperCase()}**` : ""}.`,
    },
    actions: [
      {
        kind: "run",
        id: "openCreateForm",
        title: "Open Issue Form",
        icon: "plus",
        data: { title: initialTitle },
      },
    ],
  };
}

export function buildLinearIssueRow(issue: LinearIssue): Row {
  const stateName = issue.state?.name ?? "Unknown";
  const prio = priorityLabel(issue.priority);
  const assignee = issue.assignee?.displayName ?? issue.assignee?.name ?? "Unassigned";
  const teamLabel = issue.team?.name ?? issue.team?.key;
  const updated = shortDate(issue.updatedAt);
  const labels = (issue.labels?.nodes ?? [])
    .map((l) => l.name?.trim() ?? "")
    .filter((name) => name.length > 0);

  const badges: RowBadge[] = [
    { text: issue.identifier, tone: "purple" },
    { text: stateName, tone: stateTone(issue.state?.type) },
  ];
  if (typeof issue.priority === "number" && issue.priority > 0) {
    badges.push({ text: prio, tone: priorityTone(issue.priority) });
  }

  const metadata: MetadataEntry[] = [
    { label: "Issue", text: issue.identifier, url: issue.url },
    { label: "Status", text: stateName },
    { label: "Priority", text: prio },
    { label: "Assignee", text: assignee },
    ...(issue.team?.key ? [{ label: "Team", text: `${issue.team.name ?? issue.team.key} (${issue.team.key})` }] : []),
    ...(issue.branchName ? [{ label: "Git Branch", text: issue.branchName }] : []),
    ...(updated ? [{ label: "Updated", text: updated }] : []),
    ...(labels.length > 0 ? [{ label: "Labels", text: labels.join(", ") }] : []),
  ];

  const actions: Action[] = [
    { kind: "openUrl", title: "Open in Linear", url: issue.url, icon: "globe" },
    ...(issue.branchName
      ? [{ kind: "copyText" as const, title: "Copy Git Branch", text: issue.branchName, icon: "code" }]
      : []),
    { kind: "copyText", title: "Copy Issue URL", text: issue.url, icon: "copy" },
    { kind: "copyText", title: "Copy Issue ID", text: issue.identifier, icon: "code" },
    { kind: "pasteText", title: "Paste Issue ID", text: issue.identifier },
    { kind: "run", id: "openCreateForm", title: "Create New Issue…", icon: "plus" },
  ];

  const body = issue.description?.trim() || "_No description provided._";
  const clipped = body.length > 1400 ? `${body.slice(0, 1400)}\n\n…` : body;
  const branchBlock = issue.branchName
    ? `\n\n\`\`\`bash\ngit checkout -b ${issue.branchName}\n\`\`\``
    : "";

  return {
    id: `issue:${issue.id}`,
    title: issue.title,
    subtitle: teamLabel ? `${assignee} · ${teamLabel}` : assignee,
    accessory: updated,
    section: stateName,
    icon: "doc",
    badges: badges.slice(0, 3),
    detail: {
      markdown: `# ${issue.identifier} · ${issue.title}\n\n${clipped}${branchBlock}`,
      metadata,
    },
    actions,
  };
}
