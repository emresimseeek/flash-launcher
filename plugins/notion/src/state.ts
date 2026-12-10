// In-memory state, RAM memos, token owner classification, and Notion API actions.

import type { PluginSettings, QueryContext } from "#flash";
import {
  type CredentialInfo,
  type CredentialKind,
  credentialKind,
  currentCredentialEpoch,
  type Failure,
  LIST_MEMO_MS,
  memo,
  type MemoHandle,
  queryString,
  SEARCH_MEMO_MS,
  WRITE_TIMEOUT_MS,
} from "#flash/helpers";

import {
  type NotionMarkdownResponse,
  type NotionObject,
  notionRequest,
  type NotionSearchResponse,
  type NotionSelfResponse,
  pageIdFrom,
} from "./client.ts";
import { RECENT_PAGE_SIZE, SEARCH_PAGE_SIZE } from "./limits.ts";
import { commonMarkFromNotion, notionMarkdownFrom, truncatePreviewMarkdown } from "./markdown.ts";

export type TokenKind = "user" | "workspace";

export type NotionListOutcome =
  | { readonly ok: true; readonly items: NotionObject[]; readonly credential: CredentialKind }
  | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind };

export type NotionPreviewOutcome =
  | { readonly ok: true; readonly markdown: string }
  | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind };

export type NotionCreateOutcome =
  | { readonly ok: true; readonly page: NotionObject }
  | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind }
  | { readonly needsParentSetting: true; readonly reason: "invalid" | "missing_for_internal" };

const RATE_COOLDOWN_FALLBACK_MS = 60_000;
const SEARCH_PATH = `/search${queryString({ filter_properties: "title" })}`;

class NotionFailureError extends Error {
  readonly failure: Failure;
  readonly credential: CredentialKind;

  constructor(failure: Failure, credential: CredentialKind) {
    super(failure.kind);
    this.name = "NotionFailureError";
    this.failure = failure;
    this.credential = credential;
  }
}

export class NotionState {
  private token = "";
  private parentRaw = "";
  private parentPageId: string | undefined;
  private invalidParent = false;
  private tokenKind: TokenKind | undefined;
  private activeCredential: CredentialKind = "none";
  private credentialEpoch: number | undefined;
  private cooldownUntilMs: number | undefined;
  private ctxRef: Pick<QueryContext, "signal" | "log" | "auth"> | undefined;

  private recentMemo!: MemoHandle<NotionObject[]>;
  private searchMemo!: MemoHandle<NotionObject[]>;
  private previewMemo!: MemoHandle<string>;

  constructor() {
    this.resetMemos();
  }

  private resetMemos(): void {
    this.recentMemo = memo(LIST_MEMO_MS, async () => this.fetchRecentUncached());
    this.searchMemo = memo(SEARCH_MEMO_MS, async (query) => this.fetchSearchUncached(query));
    this.previewMemo = memo(SEARCH_MEMO_MS, async (pageId) => this.fetchPreviewUncached(pageId));
  }

  private clearMemos(): void {
    this.recentMemo.clear();
    this.searchMemo.clear();
    this.previewMemo.clear();
  }

  private clearAccountState(replaceMemos: boolean): void {
    this.tokenKind = undefined;
    this.cooldownUntilMs = undefined;
    if (replaceMemos) {
      this.resetMemos();
    } else {
      this.afterWrite();
    }
  }

  setSettings(settings: PluginSettings): void {
    this.token = typeof settings["token"] === "string" ? settings["token"] : "";
    this.parentRaw = typeof settings["parent"] === "string" ? settings["parent"].trim() : "";
    this.parentPageId = pageIdFrom(this.parentRaw);
    this.invalidParent = this.parentRaw.length > 0 && this.parentPageId === undefined;
    this.clearAccountState(true);
  }

  async prepareCredential(ctx: Pick<QueryContext, "auth">): Promise<CredentialInfo> {
    const info = await credentialKind(ctx, this.token);
    this.activeCredential = info.kind;
    if (this.credentialEpoch !== info.epoch) {
      this.credentialEpoch = info.epoch;
      this.clearAccountState(true);
    }
    return info;
  }

  hasInvalidParent(): boolean {
    return this.invalidParent;
  }

  isInternalWithoutParent(): boolean {
    return (
      this.activeCredential !== "signIn" &&
      this.parentPageId === undefined &&
      !this.invalidParent &&
      this.tokenKind === "workspace"
    );
  }

  afterWrite(): void {
    this.clearMemos();
  }

  private activeCooldown(nowMs = Date.now()): Failure | undefined {
    if (this.cooldownUntilMs !== undefined && nowMs < this.cooldownUntilMs) {
      return { kind: "rateLimited", readyAtMs: this.cooldownUntilMs };
    }
    this.cooldownUntilMs = undefined;
    return undefined;
  }

  private recordFailure(failure: Failure, nowMs = Date.now()): Failure {
    if (failure.kind === "rateLimited") {
      this.cooldownUntilMs = failure.readyAtMs ?? nowMs + RATE_COOLDOWN_FALLBACK_MS;
    }
    return failure;
  }

  private async requestOrCooldown<T>(
    op: string,
    method: "GET" | "POST",
    pathAndQuery: string,
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
    options: {
      readonly body?: unknown;
      readonly timeoutMs?: number;
      readonly previewNoAccess?: boolean;
      readonly retryOnAuthFailure?: boolean;
    } = {},
  ) {
    const waiting = this.activeCooldown();
    if (waiting !== undefined) {
      return { ok: false as const, failure: waiting, credential: this.activeCredential };
    }
    const prevEpoch = this.credentialEpoch;
    const prevCredential = this.activeCredential;
    const res = await notionRequest<T>(op, method, pathAndQuery, ctx, {
      ...options,
      pastedToken: this.token,
      fallbackCredential: this.activeCredential,
    });
    const nextEpoch = currentCredentialEpoch();
    const transitioned =
      (prevEpoch !== undefined && nextEpoch !== prevEpoch) ||
      (prevCredential === "signIn" && res.credential === "token");
    if (transitioned) {
      this.clearAccountState(false);
      if (prevEpoch !== undefined) {
        this.credentialEpoch = nextEpoch;
      }
    }
    this.activeCredential = res.credential;
    if (!res.ok) {
      return {
        ok: false as const,
        failure: this.recordFailure(res.failure),
        credential: res.credential,
      };
    }
    return res;
  }

  private async fetchRecentUncached(): Promise<NotionObject[]> {
    const res = await this.requestOrCooldown<NotionSearchResponse>(
      "recent",
      "POST",
      SEARCH_PATH,
      this.ctxRef!,
      {
        body: {
          sort: { timestamp: "last_edited_time", direction: "descending" },
          page_size: RECENT_PAGE_SIZE,
        },
      },
    );
    if (!res.ok) {
      throw new NotionFailureError(res.failure, res.credential);
    }
    return res.data.results ?? [];
  }

  private async fetchSearchUncached(query: string): Promise<NotionObject[]> {
    const res = await this.requestOrCooldown<NotionSearchResponse>(
      "search",
      "POST",
      SEARCH_PATH,
      this.ctxRef!,
      {
        body: {
          query,
          page_size: SEARCH_PAGE_SIZE,
        },
      },
    );
    if (!res.ok) {
      throw new NotionFailureError(res.failure, res.credential);
    }
    return res.data.results ?? [];
  }

  private async fetchPreviewUncached(pageId: string): Promise<string> {
    const path = `/pages/${encodeURIComponent(pageId)}/markdown${queryString({
      markdown_version: "v2",
    })}`;
    const res = await this.requestOrCooldown<NotionMarkdownResponse>(
      "preview",
      "GET",
      path,
      this.ctxRef!,
      { previewNoAccess: true },
    );
    if (!res.ok) {
      throw new NotionFailureError(res.failure, res.credential);
    }
    const rawMd = typeof res.data.markdown === "string" ? res.data.markdown : "";
    const converted = commonMarkFromNotion(rawMd);
    return truncatePreviewMarkdown(converted, Boolean(res.data.truncated));
  }

  async loadRecent(ctx: Pick<QueryContext, "signal" | "log" | "auth">): Promise<NotionListOutcome> {
    this.ctxRef = ctx;
    try {
      const items = await this.recentMemo("recent");
      return { ok: true, items, credential: this.activeCredential };
    } catch (err) {
      if (err instanceof NotionFailureError) {
        return { ok: false, failure: err.failure, credential: err.credential };
      }
      throw err;
    }
  }

  async searchPages(
    query: string,
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  ): Promise<NotionListOutcome> {
    this.ctxRef = ctx;
    try {
      const items = await this.searchMemo(query);
      return { ok: true, items, credential: this.activeCredential };
    } catch (err) {
      if (err instanceof NotionFailureError) {
        return { ok: false, failure: err.failure, credential: err.credential };
      }
      throw err;
    }
  }

  async loadPreview(
    pageId: string,
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  ): Promise<NotionPreviewOutcome> {
    this.ctxRef = ctx;
    try {
      const markdown = await this.previewMemo(pageId);
      return { ok: true, markdown };
    } catch (err) {
      if (err instanceof NotionFailureError) {
        return { ok: false, failure: err.failure, credential: err.credential };
      }
      throw err;
    }
  }

  async resolveTokenKind(
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  ): Promise<
    | { readonly ok: true; readonly kind: TokenKind }
    | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind }
  > {
    if (this.tokenKind !== undefined) {
      return { ok: true, kind: this.tokenKind };
    }
    const res = await this.requestOrCooldown<NotionSelfResponse>("self", "GET", "/users/me", ctx);
    if (!res.ok) {
      return res;
    }
    const ownerType = res.data.bot?.owner?.type;
    const kind: TokenKind = ownerType === "user" ? "user" : "workspace";
    this.tokenKind = kind;
    return { ok: true, kind };
  }

  async ensureCreateTarget(
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  ): Promise<
    | { readonly ok: true; readonly parentPageId?: string }
    | { readonly ok: false; readonly failure: Failure; readonly credential: CredentialKind }
    | { readonly needsParentSetting: true; readonly reason: "invalid" | "missing_for_internal" }
  > {
    if (this.invalidParent) {
      return { needsParentSetting: true, reason: "invalid" };
    }
    if (this.parentPageId !== undefined) {
      return { ok: true, parentPageId: this.parentPageId };
    }
    if (this.activeCredential === "signIn") {
      return { ok: true };
    }
    const tokenRes = await this.resolveTokenKind(ctx);
    if (!tokenRes.ok) {
      return tokenRes;
    }
    if (tokenRes.kind === "workspace") {
      return { needsParentSetting: true, reason: "missing_for_internal" };
    }
    return { ok: true };
  }

  async createPage(
    title: string,
    markdownContent: string | undefined,
    ctx: Pick<QueryContext, "signal" | "log" | "auth">,
  ): Promise<NotionCreateOutcome> {
    const target = await this.ensureCreateTarget(ctx);
    if ("needsParentSetting" in target) {
      return target;
    }
    if (!target.ok) {
      return target;
    }

    const payload: Record<string, unknown> = {
      properties: {
        title: {
          title: [{ text: { content: title } }],
        },
      },
    };
    if (target.parentPageId !== undefined) {
      payload["parent"] = { page_id: target.parentPageId };
    }
    if (markdownContent !== undefined && markdownContent.trim().length > 0) {
      payload["markdown"] = notionMarkdownFrom(markdownContent);
      payload["markdown_version"] = "v2";
    }

    const res = await this.requestOrCooldown<NotionObject>("createPage", "POST", "/pages", ctx, {
      body: payload,
      timeoutMs: WRITE_TIMEOUT_MS,
      retryOnAuthFailure: false,
    });
    if (!res.ok) {
      return res;
    }
    this.afterWrite();
    return { ok: true, page: res.data };
  }
}
