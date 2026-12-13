import type { ActionContext, Plugin, PluginSettings, QueryAnswer, QueryContext } from "#flash";
import {
  failureOf,
  failureRow,
  isRetry,
  LIST_MEMO_MS,
  memo,
  SEARCH_MEMO_MS,
  SEARCH_MIN_CHARS,
  TYPING_PAUSE_MS,
  waitForTypingPause,
} from "#flash/helpers";
import {
  listSlackChannels,
  searchSlackMessages,
  tokenCacheTag,
  type SlackChannel,
  type SlackMessageMatch,
} from "./src/api.ts";
import {
  buildChannelRows,
  buildMessageRows,
  channelFilter,
  missingSlackTokenAnswer,
  REFRESH_ACTION_ID,
  searchScopeFilter,
  type ChannelFilterValue,
  type SearchScopeValue,
} from "./src/rows.ts";

const SERVICE_NAME = "Slack";

interface SlackConfig {
  token: string;
  defaultChannel: string;
}

function readConfig(settings: PluginSettings): SlackConfig {
  return {
    token: typeof settings.token === "string" ? settings.token.trim() : "",
    defaultChannel: typeof settings.defaultChannel === "string" ? settings.defaultChannel.trim() : "",
  };
}

function isAbortError(error: unknown, signal: AbortSignal): boolean {
  return signal.aborted || (error instanceof Error && error.name === "AbortError");
}

function parseChannelFilter(value: string | undefined): ChannelFilterValue {
  if (value === "public" || value === "private" || value === "dm") {
    return value;
  }
  return "all";
}

function parseSearchScope(value: string | undefined): SearchScopeValue {
  return value === "default" ? "default" : "all";
}

export function createSlackPlugin(): Plugin {
  let config: SlackConfig = { token: "", defaultChannel: "" };
  let activeCtx: Pick<QueryContext, "signal"> | undefined;

  const channelsMemo = memo<SlackChannel[]>(LIST_MEMO_MS, async () => {
    return listSlackChannels(config.token, activeCtx!);
  });

  const searchMemo = memo<SlackMessageMatch[]>(SEARCH_MEMO_MS, async (key) => {
    const query = key.slice(key.indexOf(":") + 1);
    return searchSlackMessages(config.token, query, activeCtx!);
  });

  function clearCaches(): void {
    channelsMemo.clear();
    searchMemo.clear();
  }

  async function queryChannels(text: string, ctx: QueryContext): Promise<QueryAnswer> {
    const selected = parseChannelFilter(ctx.filter);
    const filter = channelFilter(selected);
    const cacheKey = `channels:${tokenCacheTag(config.token)}`;
    try {
      let channels: SlackChannel[] | undefined;
      const persisted = await ctx.cache.get(cacheKey);
      if (persisted) {
        try {
          const parsed = JSON.parse(persisted) as { expiresAt: number; data: SlackChannel[] };
          if (Date.now() < parsed.expiresAt && Array.isArray(parsed.data)) {
            channels = parsed.data;
          }
        } catch {
          // Ignore malformed persisted cache and reload.
        }
      }
      if (!channels) {
        activeCtx = ctx;
        channels = await channelsMemo(cacheKey);
        await ctx.cache.set(
          cacheKey,
          JSON.stringify({ expiresAt: Date.now() + LIST_MEMO_MS, data: channels }),
        );
      }
      const rows = buildChannelRows(channels, text, selected, config.defaultChannel);
      if (rows.length === 0) {
        return {
          rows: [],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
          emptyView: {
            title: text.trim() ? "No matching Slack channels" : "No Slack channels found",
            description: text.trim()
              ? "Try a different channel name or switch filter tabs."
              : "Verify your Slack token includes channels:read and im:read scopes.",
            icon: "message",
          },
        };
      }
      return {
        rows,
        layout: { kind: "list", splitView: true },
        window: "studio",
        filter,
      };
    } catch (error) {
      if (isAbortError(error, ctx.signal)) {
        return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
      }
      return {
        rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
        layout: { kind: "list", splitView: true },
        window: "studio",
        filter,
      };
    }
  }

  async function querySearch(text: string, ctx: QueryContext): Promise<QueryAnswer> {
    const scope = parseSearchScope(ctx.filter);
    const filter = searchScopeFilter(scope, config.defaultChannel);
    const trimmed = text.trim();
    if (trimmed.length < SEARCH_MIN_CHARS) {
      return {
        rows: [],
        layout: { kind: "list", splitView: true },
        window: "studio",
        filter,
        emptyView: {
          title: "Search Slack Messages",
          description: "Type at least 2 characters to search messages across your workspace.",
          icon: "search",
        },
      };
    }

    const cleanDefault = config.defaultChannel.replace(/^#/, "");
    const effectiveQuery =
      scope === "default" && cleanDefault ? `in:#${cleanDefault} ${trimmed}` : trimmed;

    try {
      await waitForTypingPause(ctx, TYPING_PAUSE_MS);
      const cacheKey = `${tokenCacheTag(config.token)}:${effectiveQuery}`;
      activeCtx = ctx;
      const matches = await searchMemo(cacheKey);
      const rows = buildMessageRows(matches, effectiveQuery);
      if (rows.length === 0) {
        return {
          rows: [],
          layout: { kind: "list", splitView: true },
          window: "studio",
          filter,
          emptyView: {
            title: "No Slack messages matched",
            description: `No workspace messages matched "${effectiveQuery}".`,
            icon: "search",
          },
        };
      }
      return {
        rows,
        layout: { kind: "list", splitView: true },
        window: "studio",
        filter,
      };
    } catch (error) {
      if (isAbortError(error, ctx.signal)) {
        return { rows: [], layout: { kind: "list", splitView: true }, window: "studio", filter };
      }
      return {
        rows: [failureRow(SERVICE_NAME, failureOf(error), Date.now(), "token")],
        layout: { kind: "list", splitView: true },
        window: "studio",
        filter,
      };
    }
  }

  return {
    start(settings) {
      config = readConfig(settings);
      clearCaches();
    },

    settingsChanged(settings) {
      config = readConfig(settings);
      clearCaches();
    },

    async query(text, ctx): Promise<QueryAnswer> {
      if (!config.token) {
        return missingSlackTokenAnswer();
      }
      if (ctx.command === "search") {
        return querySearch(text, ctx);
      }
      return queryChannels(text, ctx);
    },

    async action(_row, act, ctx: ActionContext) {
      if (isRetry(act) || act.id === REFRESH_ACTION_ID) {
        clearCaches();
        await ctx.cache.clear();
        return { refresh: true, message: "Refreshed Slack" };
      }
      return {};
    },
  };
}

export default createSlackPlugin();
