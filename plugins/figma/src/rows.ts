import type { Action, ListFilter, QueryAnswer, Row } from "#flash";
import { foldForMatch, markdownFromPlainText } from "#flash/helpers";
import type { FigmaFileSummary, FigmaProject } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-figma";

export function missingFigmaTokenAnswer(): QueryAnswer {
  return {
    rows: [],
    layout: { kind: "list", splitView: true },
    window: "studio",
    emptyView: {
      title: "Connect Figma in Settings",
      description:
        "Add a Figma Personal Access Token (figd_...) and Team ID in Plugin Settings to browse projects and design files.",
      icon: "key",
    },
  };
}

export function missingFigmaTeamAnswer(): QueryAnswer {
  return {
    rows: [],
    layout: { kind: "list", splitView: true },
    window: "studio",
    emptyView: {
      title: "Set Your Figma Team ID",
      description:
        "Add your numeric Figma Team ID in Plugin Settings to browse team projects, or paste a figma.com/design/... URL to inspect a file directly.",
      icon: "folder",
    },
  };
}

export function projectFilter(projects: readonly FigmaProject[], selected: string): ListFilter | undefined {
  if (projects.length <= 1) {
    return undefined;
  }
  return {
    placeholder: "Project",
    style: "dropdown",
    selected: selected || "all",
    options: [
      { value: "all", title: "All Projects" },
      ...projects.slice(0, 20).map((p) => ({ value: p.id, title: p.name })),
    ],
  };
}

function formatDate(iso: string): string {
  if (!iso) return "Unknown";
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return iso;
  return new Date(parsed).toISOString().slice(0, 16).replace("T", " ") + " UTC";
}

function shortIsoDate(iso: string): string | undefined {
  if (!iso) return undefined;
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return undefined;
  return new Date(parsed).toISOString().slice(0, 10);
}

export function buildFigmaFileRows(
  files: readonly FigmaFileSummary[],
  query: string,
  selectedProjectId: string,
): Row[] {
  const folded = foldForMatch(query.trim());
  const filtered = files.filter((file) => {
    if (selectedProjectId && selectedProjectId !== "all" && file.projectId !== selectedProjectId) {
      return false;
    }
    if (!folded) return true;
    return foldForMatch(`${file.name} ${file.projectName} ${file.key}`).includes(folded);
  });

  return filtered.map((file): Row => {
    const isFigJam = file.editorType === "figjam";
    const editorLabel = isFigJam ? "FigJam" : "Figma";
    const designUrl = isFigJam
      ? `https://www.figma.com/board/${encodeURIComponent(file.key)}`
      : `https://www.figma.com/design/${encodeURIComponent(file.key)}`;
    const updated = formatDate(file.lastModified);
    const shortDate = shortIsoDate(file.lastModified);
    const mdLink = `[${file.name}](${designUrl})`;

    const actions: Action[] = [
      { kind: "openUrl", title: `Open in ${editorLabel}`, url: designUrl, target: "browser", icon: "link" },
      { kind: "copyText", title: "Copy Design Link", text: designUrl, icon: "copy" },
      { kind: "pasteText", title: "Paste Design Link", text: designUrl, icon: "doc" },
      { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
      { kind: "copyText", title: "Copy File Key", text: file.key, icon: "code" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Files", icon: "refresh" },
    ];

    return {
      id: `file:${file.key}`,
      title: file.name,
      subtitle: shortDate ? `Updated ${shortDate}` : `Key ${file.key}`,
      accessory: file.key,
      section: file.projectName,
      icon: "image",
      ...(file.thumbnailUrl ? { image: file.thumbnailUrl } : {}),
      badges: [{ text: editorLabel, tone: isFigJam ? "orange" : "purple" }],
      detail: {
        markdown: [
          `### ${markdownFromPlainText(file.name)}`,
          `**${editorLabel}** · **Project:** ${markdownFromPlainText(file.projectName)}`,
          `**File Key:** \`${file.key}\` · **Last Modified:** ${updated}`,
        ].join("\n\n"),
        metadata: [
          { label: "Editor", text: editorLabel },
          { label: "Project", text: file.projectName },
          { label: "File Key", text: file.key },
          { label: "Last Modified", text: updated },
          { label: "Design Link", text: `Open in ${editorLabel}`, url: designUrl },
        ],
      },
      actions,
    };
  });
}

export function buildFigmaProjectRows(
  projects: readonly FigmaProject[],
  teamName: string,
  query: string,
): Row[] {
  const folded = foldForMatch(query.trim());
  const filtered = projects.filter((proj) => {
    if (!folded) return true;
    return foldForMatch(`${proj.name} ${proj.id}`).includes(folded);
  });

  return filtered.map((proj): Row => {
    const projectUrl = `https://www.figma.com/files/project/${encodeURIComponent(proj.id)}`;
    const actions: Action[] = [
      { kind: "openUrl", title: "Open Project in Figma", url: projectUrl, target: "browser", icon: "link" },
      { kind: "copyText", title: "Copy Project Link", text: projectUrl, icon: "copy" },
      { kind: "copyText", title: "Copy Project ID", text: proj.id, icon: "code" },
      { kind: "pasteText", title: "Paste Project Link", text: projectUrl, icon: "doc" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Projects", icon: "refresh" },
    ];

    return {
      id: `project:${proj.id}`,
      title: proj.name,
      subtitle: `Project ID ${proj.id}`,
      accessory: proj.id,
      section: teamName,
      icon: "folder",
      badges: [{ text: "Project", tone: "accent" }],
      detail: {
        markdown: [
          `### ${markdownFromPlainText(proj.name)}`,
          `**Team:** ${markdownFromPlainText(teamName)}`,
          `**Project ID:** \`${proj.id}\``,
        ].join("\n\n"),
        metadata: [
          { label: "Team", text: teamName },
          { label: "Project ID", text: proj.id },
          { label: "URL", text: "Open in Figma", url: projectUrl },
        ],
      },
      actions,
    };
  });
}
