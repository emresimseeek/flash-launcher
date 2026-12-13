// Form and detail page builders for Linear issue creation.

import type { Action, MetadataEntry, Page } from "#flash";

import type { LinearIssue } from "./client.ts";

export const CREATE_FORM_ID = "create-linear-issue";

export function priorityLabel(priority: number | undefined): string {
  switch (priority) {
    case 1:
      return "Urgent";
    case 2:
      return "High";
    case 3:
      return "Medium";
    case 4:
      return "Low";
    default:
      return "No Priority";
  }
}

export function buildCreateIssueForm(
  defaultTeamKey: string,
  initialTitle = "",
): Extract<Page, { kind: "form" }> {
  return {
    id: CREATE_FORM_ID,
    kind: "form",
    title: "Create Linear Issue",
    submitTitle: "Create Issue",
    fields: [
      {
        kind: "text",
        id: "title",
        title: "Title",
        required: true,
        maxChars: 240,
        default: initialTitle || undefined,
        placeholder: "Short summary of the issue",
      },
      {
        kind: "text",
        id: "teamKey",
        title: "Team Key",
        required: true,
        maxChars: 24,
        default: defaultTeamKey || undefined,
        placeholder: "e.g. ENG",
        info: "Linear team key shown before issue numbers (e.g. ENG-123).",
      },
      {
        kind: "choice",
        id: "priority",
        title: "Priority",
        default: "0",
        choices: [
          { title: "No Priority", value: "0" },
          { title: "Urgent", value: "1" },
          { title: "High", value: "2" },
          { title: "Medium", value: "3" },
          { title: "Low", value: "4" },
        ],
      },
      {
        kind: "textArea",
        id: "description",
        title: "Description",
        placeholder: "Markdown details, reproduction steps, or acceptance criteria (optional)",
      },
    ],
  };
}

export function buildCreatedIssueDetail(issue: LinearIssue): Extract<Page, { kind: "detail" }> {
  const metadata: MetadataEntry[] = [
    { label: "Issue", text: issue.identifier, url: issue.url },
    ...(issue.team?.key ? [{ label: "Team", text: `${issue.team.name ?? issue.team.key} (${issue.team.key})` }] : []),
    ...(issue.state?.name ? [{ label: "State", text: issue.state.name }] : []),
    { label: "Priority", text: priorityLabel(issue.priority) },
    ...(issue.branchName ? [{ label: "Git Branch", text: issue.branchName }] : []),
  ];
  const actions: Action[] = [
    { kind: "openUrl", title: "Open in Linear", url: issue.url, icon: "globe" },
    ...(issue.branchName
      ? [{ kind: "copyText" as const, title: "Copy Git Branch", text: issue.branchName, icon: "code" }]
      : []),
    { kind: "copyText", title: "Copy Issue URL", text: issue.url, icon: "copy" },
    { kind: "copyText", title: "Copy Issue ID", text: issue.identifier, icon: "code" },
  ];
  const body = issue.description?.trim() || "_Issue created without description._";
  const branchBlock = issue.branchName
    ? `\n\n\`\`\`bash\ngit checkout -b ${issue.branchName}\n\`\`\``
    : "";
  return {
    id: `created:${issue.id}`,
    kind: "detail",
    window: "studio",
    title: `${issue.identifier}: ${issue.title}`,
    markdown: `# ${issue.identifier} · ${issue.title}\n\n${body}${branchBlock}`,
    metadata,
    actions,
  };
}
