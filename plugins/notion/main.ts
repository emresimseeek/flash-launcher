// Entry point for Flash for Notion.

import type { ActionContext, FieldValue, ListFilter, Plugin, PluginSettings, QueryAnswer, QueryContext, Row, SubmitResult } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  SEARCH_MIN_CHARS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";

import { isAbortError } from "./src/client.ts";
import { SERVICE_NAME } from "./src/limits.ts";
import {
  buildCreatedPageDetailView,
  buildNewPageForm,
  buildPreviewDetailPage,
} from "./src/pages.ts";
import {
  buildCreateFromQueryRow,
  buildEmptyQueryRows,
  buildNotionEmptySharedRow,
  buildNotionSetupRow,
  buildSearchItemRow,
} from "./src/rows.ts";
import { NotionState } from "./src/state.ts";

function dataObject(data: unknown): Record<string, unknown> {
  return typeof data === "object" && data !== null ? (data as Record<string, unknown>) : {};
}

function stringProp(obj: Record<string, unknown>, key: string): string {
  const val = obj[key];
  return typeof val === "string" ? val : "";
}

export function createNotionPlugin() {
  const state = new NotionState();

  async function handleQuery(text: string, ctx: QueryContext): Promise<Row[]> {
    let cred;
    try {
      cred = await state.prepareCredential(ctx);
    } catch (err) {
      if (isAbortError(err, ctx.signal)) {
        throw err;
      }
      return [failureRow(SERVICE_NAME, failureOf(err, Date.now()), Date.now(), "signIn")];
    }
    if (cred.kind === "none") {
      return [buildNotionSetupRow()];
    }

    const trimmed = text.trim();
    const invalidParent = state.hasInvalidParent();
    const internalNeedsParent = state.isInternalWithoutParent();

    if (trimmed.length === 0) {
      const recent = await state.loadRecent(ctx);
      if (!recent.ok) {
        return buildEmptyQueryRows([], { views: ctx.views }, { invalidParent, internalNeedsParent }).concat(
          failureRow(SERVICE_NAME, recent.failure, Date.now(), recent.credential),
        );
      }
      return buildEmptyQueryRows(
        recent.items,
        { views: ctx.views },
        {
          invalidParent,
          internalNeedsParent,
          emptySignedIn: recent.credential === "signIn" && recent.items.length === 0,
        },
      );
    }

    const createRow = buildCreateFromQueryRow(trimmed, { invalidParent });
    if (trimmed.length < SEARCH_MIN_CHARS) {
      return [createRow];
    }

    await waitForTypingPause(ctx, TYPING_PAUSE_MS);
    const searched = await state.searchPages(trimmed, ctx);
    if (!searched.ok) {
      return [failureRow(SERVICE_NAME, searched.failure, Date.now(), searched.credential), createRow];
    }
    const rows =
      searched.items.length === 0 && searched.credential === "signIn"
        ? [buildNotionEmptySharedRow()]
        : searched.items.map((item) => buildSearchItemRow(item, { views: ctx.views }));
    rows.push(createRow);
    return rows;
  }

  async function handleAction(
    _row: { id: string; view?: string },
    act: { id: string; data?: unknown },
    ctx: ActionContext,
  ) {
    if (isRetry(act)) {
      state.afterWrite();
      return { refresh: true };
    }
    let cred;
    try {
      cred = await state.prepareCredential(ctx);
    } catch (err) {
      if (isAbortError(err, ctx.signal)) {
        throw err;
      }
      return {
        message: failureRow(SERVICE_NAME, failureOf(err, Date.now()), Date.now(), "signIn").title,
        refresh: false,
      };
    }
    if (cred.kind === "none") {
      return { then: { kind: "openSettings" as const }, message: "Sign in to Notion" };
    }
    const data = dataObject(act.data);
    if (act.id === "newPage") {
      const target = await state.ensureCreateTarget(ctx);
      if ("needsParentSetting" in target) {
        const message =
          target.reason === "invalid"
            ? "Fix the page for new pages first"
            : "Set a page for new pages first";
        return { then: { kind: "openSettings" as const }, message };
      }
      if (!target.ok) {
        return {
          message: failureRow(SERVICE_NAME, target.failure, Date.now(), target.credential).title,
          refresh: false,
        };
      }
      return { then: { kind: "push" as const, view: buildNewPageForm() } };
    }
    if (act.id === "capture") {
      const title = stringProp(data, "title");
      const created = await state.createPage(title, undefined, ctx);
      if ("needsParentSetting" in created) {
        const message =
          created.reason === "invalid"
            ? "Fix the page for new pages first"
            : "Set a page for new pages first";
        return { then: { kind: "openSettings" as const }, message };
      }
      if (!created.ok) {
        return {
          message: failureRow(SERVICE_NAME, created.failure, Date.now(), created.credential).title,
          refresh: false,
        };
      }
      return { then: { kind: "setQuery" as const, text: "" }, message: "Page created" };
    }
    if (act.id === "preview") {
      const pageId = stringProp(data, "id");
      const title = stringProp(data, "title") || "Untitled";
      const url = stringProp(data, "url");
      const preview = await state.loadPreview(pageId, ctx);
      if (!preview.ok) {
        return {
          message: failureRow(SERVICE_NAME, preview.failure, Date.now(), preview.credential).title,
          refresh: false,
        };
      }
      return {
        then: {
          kind: "push" as const,
          view: buildPreviewDetailPage(pageId, title, preview.markdown, url),
        },
      };
    }
    return {};
  }

  async function handleSubmit(
    page: { id: string },
    values: Record<string, FieldValue>,
    ctx: ActionContext,
  ): Promise<SubmitResult> {
    if (page.id !== "new-page") {
      return {};
    }
    const title = typeof values["title"] === "string" ? values["title"].trim() : "";
    if (!title) {
      return { errors: { title: "Enter a title" } };
    }
    let cred;
    try {
      cred = await state.prepareCredential(ctx);
    } catch (err) {
      if (isAbortError(err, ctx.signal)) {
        throw err;
      }
      return {
        errors: {
          _form: failureRow(SERVICE_NAME, failureOf(err, Date.now()), Date.now(), "signIn").title,
        },
      };
    }
    if (cred.kind === "none") {
      return { errors: { _form: "Sign in to Notion" } };
    }
    const content = typeof values["content"] === "string" ? values["content"] : "";
    const created = await state.createPage(title, content, ctx);
    if ("needsParentSetting" in created) {
      const msg =
        created.reason === "invalid"
          ? "Fix the page for new pages in settings"
          : "Set a page for new pages in settings";
      return { errors: { _form: msg } };
    }
    if (!created.ok) {
      return {
        errors: {
          _form: failureRow(SERVICE_NAME, created.failure, Date.now(), created.credential).title,
        },
      };
    }
    const detailView = buildCreatedPageDetailView(
      created.page.id,
      title,
      content,
      created.page.url,
    );
    return {
      then: { kind: "replace" as const, view: detailView },
      message: "Page created",
    };
  }

  const NOTION_FILTER_OPTIONS: ListFilter["options"] = [
    { title: "All", value: "all" },
    { title: "Pages", value: "pages" },
    { title: "Databases", value: "databases" },
  ];

  function applyNotionFilter(rows: Row[], filter: string | undefined): Row[] {
    if (!filter || filter === "all") return rows;
    return rows.filter((row) => {
      if (row.id === "error" || row.id.startsWith("cmd:")) return true;
      if (filter === "pages") return row.id.startsWith("page:");
      if (filter === "databases") return row.id.startsWith("source:");
      return true;
    });
  }

  return {
    start(settings: PluginSettings) {
      state.setSettings(settings);
    },
    settingsChanged(settings: PluginSettings) {
      state.setSettings(settings);
    },
    async query(text: string, ctx: QueryContext): Promise<QueryAnswer> {
      const effectiveText = ctx.command === "recent" && text.trim().length === 0 ? "" : text;
      const rawRows = await handleQuery(effectiveText, ctx);
      const isSetup = rawRows.length === 1 && rawRows[0]?.id === "error" && rawRows[0]?.title === "Sign in to Notion";
      const rows = isSetup ? rawRows : applyNotionFilter(rawRows, ctx.filter);
      return {
        rows,
        layout: { kind: "list", splitView: !isSetup },
        ...(isSetup
          ? {}
          : {
              window: "studio" as const,
              filter: {
                placeholder: "Filter Notion",
                selected: ctx.filter ?? "all",
                style: "tabs" as const,
                options: NOTION_FILTER_OPTIONS,
              },
            }),
        emptyView: {
          title: "No Notion pages found",
          description: "Type at least 2 characters to search your workspace or create a new page.",
          icon: "doc",
        },
      };
    },
    action: handleAction,
    submit: handleSubmit,
  } satisfies Plugin;
}

export default createNotionPlugin();
