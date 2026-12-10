// Detail preview and page-creation form builders for Notion.

import type { Action, Page } from "#flash";

import { PAGE_TITLE_MAX_CHARS } from "./limits.ts";

const PAGE_TITLE_MAX_BYTES = 256;

function cutUtf8Bytes(text: string, maxBytes: number): string {
  let bytes = 0;
  let out = "";
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    const chBytes = cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
    if (bytes + chBytes > maxBytes) {
      break;
    }
    bytes += chBytes;
    out += ch;
  }
  return out;
}

export function pageUrlActions(url: string | null | undefined, rawTitle?: string): Action[] {
  const actions: Action[] = [];
  if (typeof url === "string" && /^https?:\/\//i.test(url)) {
    actions.push({ kind: "openUrl", title: "Open in Notion", url });
    actions.push({ kind: "copyText", title: "Copy Link", text: url });
  }
  if (rawTitle !== undefined && rawTitle.length > 0) {
    actions.push({ kind: "copyText", title: "Copy Title", text: rawTitle });
  }
  return actions;
}

export function buildPreviewDetailPage(
  pageId: string,
  title: string,
  markdown: string,
  url: string | null | undefined,
): Extract<Page, { kind: "detail" }> {
  return {
    id: `preview:${pageId}`,
    kind: "detail",
    title: cutUtf8Bytes(title, PAGE_TITLE_MAX_BYTES),
    markdown,
    actions: pageUrlActions(url),
  };
}

export function buildCreatedPageDetailView(
  pageId: string,
  title: string,
  markdown: string,
  url: string | null | undefined,
): Extract<Page, { kind: "detail" }> {
  return {
    id: `created:${pageId}`,
    kind: "detail",
    title: cutUtf8Bytes(title, PAGE_TITLE_MAX_BYTES),
    markdown,
    actions: pageUrlActions(url, title),
  };
}

export function buildNewPageForm(): Extract<Page, { kind: "form" }> {
  return {
    id: "new-page",
    kind: "form",
    title: "New Page",
    submitTitle: "Create Page",
    fields: [
      {
        kind: "text",
        id: "title",
        title: "Title",
        required: true,
        maxChars: PAGE_TITLE_MAX_CHARS,
        placeholder: "Page title",
      },
      {
        kind: "textArea",
        id: "content",
        title: "Content",
        placeholder: "Markdown content (optional)",
      },
    ],
  };
}
