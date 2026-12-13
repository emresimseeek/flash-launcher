// Form and detail page builders for Jira Cloud issue creation.

import type { Action, MetadataEntry, Page } from "#flash";

import type { CreatedJiraIssue } from "./client.ts";

export const CREATE_JIRA_FORM_ID = "create-jira-issue";

export function buildCreateJiraForm(initialSummary = ""): Extract<Page, { kind: "form" }> {
  return {
    id: CREATE_JIRA_FORM_ID,
    kind: "form",
    title: "Create Jira Issue",
    submitTitle: "Create Issue",
    fields: [
      {
        kind: "text",
        id: "projectKey",
        title: "Project Key",
        required: true,
        maxChars: 32,
        placeholder: "e.g. PLAT",
        info: "Jira project key prefix (e.g. PLAT in PLAT-123).",
      },
      {
        kind: "choice",
        id: "issueType",
        title: "Issue Type",
        required: true,
        default: "Task",
        choices: [
          { title: "Task", value: "Task" },
          { title: "Bug", value: "Bug" },
          { title: "Story", value: "Story" },
          { title: "Epic", value: "Epic" },
        ],
      },
      {
        kind: "text",
        id: "summary",
        title: "Summary",
        required: true,
        maxChars: 255,
        default: initialSummary || undefined,
        placeholder: "Short summary of the issue",
      },
      {
        kind: "choice",
        id: "priority",
        title: "Priority",
        default: "Medium",
        choices: [
          { title: "Highest", value: "Highest" },
          { title: "High", value: "High" },
          { title: "Medium", value: "Medium" },
          { title: "Low", value: "Low" },
          { title: "Lowest", value: "Lowest" },
        ],
      },
      {
        kind: "textArea",
        id: "description",
        title: "Description",
        placeholder: "Details, reproduction steps, or acceptance criteria (optional)",
      },
    ],
  };
}

export function buildCreatedJiraDetail(
  created: CreatedJiraIssue,
  summary: string,
  projectKey: string,
  issueType: string,
  description: string,
): Extract<Page, { kind: "detail" }> {
  const metadata: MetadataEntry[] = [
    { label: "Issue Key", text: created.key },
    { label: "Project", text: projectKey.toUpperCase() },
    { label: "Type", text: issueType },
    { label: "ID", text: created.id },
  ];
  const actions: Action[] = [
    { kind: "copyText", title: "Copy Issue Key", text: created.key, icon: "copy" },
    { kind: "pasteText", title: "Paste Issue Key", text: created.key },
    { kind: "copyText", title: "Copy Summary", text: `${created.key}: ${summary}`, icon: "code" },
  ];
  const body = description.trim() || "_Issue created in Jira Cloud._";
  return {
    id: `created:${created.id}`,
    kind: "detail",
    window: "studio",
    title: `${created.key}: ${summary}`,
    markdown: `# ${created.key} · ${summary}\n\n${body}`,
    metadata,
    actions,
  };
}
