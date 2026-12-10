// Row builders for Notion pages, databases, command rows, and parent-setting notices.

import type { Action, MetadataEntry, Row } from "#flash";
import { failureRow } from "#flash/helpers";

import type { NotionObject, NotionRichText } from "./client.ts";
import { SERVICE_NAME } from "./limits.ts";
import { pageUrlActions } from "./pages.ts";

export interface NotionCapabilities {
  readonly views: readonly string[];
}

function joinRichText(arr: unknown): string {
  if (!Array.isArray(arr)) {
    return "";
  }
  let text = "";
  for (const item of arr as NotionRichText[]) {
    if (typeof item?.plain_text === "string") {
      text += item.plain_text;
    } else if (typeof item?.text?.content === "string") {
      text += item.text.content;
    }
  }
  return text;
}

export function extractPlainTitle(item: NotionObject): string {
  if (item.object === "page" && item.properties && typeof item.properties === "object") {
    for (const prop of Object.values(item.properties)) {
      if (prop && prop.type === "title") {
        const joined = joinRichText(prop.title).trim();
        return joined.length > 0 ? joined : "Untitled";
      }
    }
  }
  const topTitle = joinRichText(item.title).trim();
  return topTitle.length > 0 ? topTitle : "Untitled";
}

export function formatNotionDisplayTitle(item: NotionObject): {
  readonly displayTitle: string;
  readonly plainTitle: string;
} {
  const plainTitle = extractPlainTitle(item);
  const emoji =
    item.icon?.type === "emoji" && typeof item.icon.emoji === "string" ? item.icon.emoji : "";
  const displayTitle = emoji.length > 0 ? `${emoji} ${plainTitle}` : plainTitle;
  return { displayTitle, plainTitle };
}

function formatParentLabel(parent: NotionObject["parent"]): string | undefined {
  if (!parent?.type) return undefined;
  if (parent.workspace || parent.type === "workspace") return "Workspace";
  if (parent.type === "database_id") return "Database";
  if (parent.type === "page_id") return "Sub-page";
  return parent.type;
}

export function buildSearchItemRow(item: NotionObject, caps: NotionCapabilities): Row {
  const { displayTitle, plainTitle } = formatNotionDisplayTitle(item);
  const isDataSource = item.object === "data_source" || item.object === "database";
  const prefix = isDataSource ? "source" : "page";
  const parentLabel = formatParentLabel(item.parent);
  const editedDate =
    typeof item.last_edited_time === "string" && item.last_edited_time.length >= 10
      ? item.last_edited_time.slice(0, 10)
      : undefined;

  const metadata: MetadataEntry[] = [
    { label: "Kind", text: isDataSource ? "Database" : "Page" },
    ...(parentLabel ? [{ label: "Location", text: parentLabel }] : []),
    ...(editedDate ? [{ label: "Last Edited", text: editedDate }] : []),
    { label: "ID", text: item.id },
  ];

  if (isDataSource) {
    return {
      id: `${prefix}:${item.id}`,
      title: displayTitle,
      subtitle: "Database",
      section: "Databases",
      icon: "folder",
      badges: [{ text: "Database", tone: "purple" }],
      detail: {
        markdown: `# ${displayTitle}\n\nNotion database.${item.url ? `\n\n[Open in Notion](${item.url})` : ""}`,
        metadata,
      },
      actions: pageUrlActions(item.url),
    };
  }

  const actions: Action[] = [];
  if (typeof item.url === "string" && /^https?:\/\//i.test(item.url)) {
    actions.push({ kind: "openUrl", title: "Open in Notion", url: item.url });
    actions.push({ kind: "copyText", title: "Copy Link", text: item.url });
  }
  if (caps.views.includes("detail")) {
    actions.push({
      kind: "run",
      id: "preview",
      title: "Preview",
      data: { id: item.id, title: displayTitle, url: item.url ?? "" },
    });
  }
  actions.push({ kind: "copyText", title: "Copy Title", text: plainTitle });

  return {
    id: `${prefix}:${item.id}`,
    title: displayTitle,
    subtitle: "Page",
    section: "Pages",
    icon: "doc",
    badges: [{ text: "Page", tone: "accent" }],
    detail: {
      markdown: `# ${displayTitle}\n\nPress **Preview** to load full Markdown blocks from Notion.`,
      metadata,
    },
    actions,
  };
}

export function buildParentProblemRow(
  id: string,
  title: string,
): Row {
  return {
    id,
    title,
    actions: [{ kind: "openSettings", title: "Open Settings" }],
  };
}

export function buildNotionSetupRow(nowMs = Date.now()): Row {
  return failureRow(
    SERVICE_NAME,
    { kind: "signInRequired", detail: "Or paste a token in settings" },
    nowMs,
    "none",
  );
}

export function buildNotionEmptySharedRow(): Row {
  return {
    id: "empty",
    title: "No pages found",
    subtitle: "Flash sees only the pages you shared when you signed in",
    actions: [{ kind: "openSettings", title: "Open Settings" }],
  };
}

export function buildEmptyQueryRows(
  items: readonly NotionObject[],
  caps: NotionCapabilities,
  options: {
    readonly invalidParent: boolean;
    readonly internalNeedsParent: boolean;
    readonly emptySignedIn?: boolean;
  },
): Row[] {
  const rows: Row[] = [];
  if (options.invalidParent) {
    rows.push(buildParentProblemRow("cmd:fix-parent", "Fix the page for new pages"));
  } else if (options.internalNeedsParent) {
    rows.push(buildParentProblemRow("cmd:need-parent", "Set a page for new pages"));
  } else if (caps.views.includes("form")) {
    rows.push({
      id: "cmd:new-page",
      title: "New Page…",
      section: "Create",
      icon: "plus",
      detail: {
        markdown: "### Create Notion Page\n\nOpen the native form to write Markdown content directly into Notion.",
      },
      actions: [{ kind: "run", id: "newPage", title: "New Page…" }],
    });
  }
  for (const item of items) {
    rows.push(buildSearchItemRow(item, caps));
  }
  if (options.emptySignedIn && items.length === 0) {
    rows.push(buildNotionEmptySharedRow());
  }
  return rows;
}

export function buildCreateFromQueryRow(
  text: string,
  options: { readonly invalidParent: boolean },
): Row {
  if (options.invalidParent) {
    return buildParentProblemRow("cmd:fix-parent-query", "Fix the page for new pages");
  }
  return {
    id: "cmd:new-page-query",
    title: `New Page “${text}”`,
    section: "Create",
    icon: "plus",
    detail: {
      markdown: `### Quick Capture\n\nCreate a new Notion page titled **${text}**.`,
    },
    actions: [
      {
        kind: "run",
        id: "capture",
        title: "Create Page",
        data: { title: text },
      },
    ],
  };
}
