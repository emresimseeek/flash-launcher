import type { QueryContext } from "#flash";
import { fetchWithTimeout, HttpError, queryString } from "#flash/helpers";

export const SLACK_API_BASE = "https://slack.com/api";

export interface SlackChannel {
  readonly id: string;
  readonly name: string;
  readonly isPrivate: boolean;
  readonly isIm: boolean;
  readonly isMpim: boolean;
  readonly isArchived: boolean;
  readonly isMember: boolean;
  readonly numMembers: number;
  readonly topic: string;
  readonly purpose: string;
  readonly userId?: string;
}

export interface SlackMessageMatch {
  readonly id: string;
  readonly ts: string;
  readonly channelId: string;
  readonly channelName: string;
  readonly username: string;
  readonly text: string;
  readonly permalink: string;
}

interface SlackRawEnvelope {
  readonly ok?: boolean;
  readonly error?: string;
  readonly channels?: readonly SlackRawChannel[];
  readonly messages?: {
    readonly matches?: readonly SlackRawMatch[];
  };
}

interface SlackRawChannel {
  readonly id?: string;
  readonly name?: string;
  readonly is_private?: boolean;
  readonly is_im?: boolean;
  readonly is_mpim?: boolean;
  readonly is_archived?: boolean;
  readonly is_member?: boolean;
  readonly num_members?: number;
  readonly user?: string;
  readonly topic?: { readonly value?: string };
  readonly purpose?: { readonly value?: string };
}

interface SlackRawMatch {
  readonly iid?: string;
  readonly ts?: string;
  readonly username?: string;
  readonly user?: string;
  readonly text?: string;
  readonly permalink?: string;
  readonly channel?: {
    readonly id?: string;
    readonly name?: string;
  };
}

export function tokenCacheTag(token: string): string {
  let hash = 2166136261;
  for (let i = 0; i < token.length; i += 1) {
    hash ^= token.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36);
}

function mapSlackApiError(code: string | undefined): HttpError {
  switch (code) {
    case "invalid_auth":
    case "not_authed":
    case "token_revoked":
    case "token_expired":
    case "account_inactive":
      return new HttpError(401, `Slack authentication failed (${code})`);
    case "missing_scope":
    case "not_allowed_token_type":
    case "channel_not_found":
      return new HttpError(403, `Slack permission error (${code})`);
    case "ratelimited":
      return new HttpError(429, "Slack rate limit reached");
    default:
      return new HttpError(400, `Slack API error (${code ?? "unknown"})`);
  }
}

async function slackGet(
  endpoint: string,
  params: Record<string, string | number | boolean | undefined>,
  token: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<SlackRawEnvelope> {
  const url = `${SLACK_API_BASE}/${endpoint}${queryString(params)}`;
  const response = await fetchWithTimeout(
    url,
    {
      method: "GET",
      headers: {
        Authorization: `Bearer ${token}`,
        Accept: "application/json",
      },
    },
    ctx,
  );
  if (!response.ok) {
    throw new HttpError(response.status);
  }
  const body = (await response.json()) as SlackRawEnvelope;
  if (!body || typeof body !== "object") {
    throw new HttpError(502, "Unexpected Slack response");
  }
  if (body.ok !== true) {
    throw mapSlackApiError(body.error);
  }
  return body;
}

export async function listSlackChannels(
  token: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<SlackChannel[]> {
  const body = await slackGet(
    "conversations.list",
    {
      types: "public_channel,private_channel,im,mpim",
      exclude_archived: true,
      limit: 100,
    },
    token,
    ctx,
  );
  const raw = Array.isArray(body.channels) ? body.channels : [];
  const out: SlackChannel[] = [];
  for (const ch of raw) {
    if (!ch || typeof ch.id !== "string" || ch.id.length === 0) {
      continue;
    }
    const isIm = ch.is_im === true;
    const isMpim = ch.is_mpim === true;
    const fallbackName = isIm ? `DM (${ch.user ?? ch.id})` : ch.id;
    out.push({
      id: ch.id,
      name: typeof ch.name === "string" && ch.name.trim().length > 0 ? ch.name.trim() : fallbackName,
      isPrivate: ch.is_private === true,
      isIm,
      isMpim,
      isArchived: ch.is_archived === true,
      isMember: ch.is_member === true,
      numMembers: typeof ch.num_members === "number" ? ch.num_members : 0,
      topic: typeof ch.topic?.value === "string" ? ch.topic.value.trim() : "",
      purpose: typeof ch.purpose?.value === "string" ? ch.purpose.value.trim() : "",
      userId: typeof ch.user === "string" ? ch.user : undefined,
    });
  }
  return out;
}

export async function searchSlackMessages(
  token: string,
  query: string,
  ctx: Pick<QueryContext, "signal">,
): Promise<SlackMessageMatch[]> {
  const body = await slackGet(
    "search.messages",
    {
      query,
      count: 25,
      sort: "timestamp",
      sort_dir: "desc",
    },
    token,
    ctx,
  );
  const matches = Array.isArray(body.messages?.matches) ? body.messages.matches : [];
  const out: SlackMessageMatch[] = [];
  for (let i = 0; i < matches.length; i += 1) {
    const item = matches[i];
    if (!item || typeof item.text !== "string") {
      continue;
    }
    const ts = typeof item.ts === "string" ? item.ts : String(i);
    const channelId = typeof item.channel?.id === "string" ? item.channel.id : "";
    const channelName =
      typeof item.channel?.name === "string" && item.channel.name.length > 0
        ? item.channel.name
        : channelId || "direct-message";
    const permalink =
      typeof item.permalink === "string" && item.permalink.startsWith("https://")
        ? item.permalink
        : channelId
          ? `https://slack.com/app_redirect?channel=${encodeURIComponent(channelId)}`
          : "https://slack.com/";
    out.push({
      id: typeof item.iid === "string" && item.iid.length > 0 ? item.iid : `${channelId}-${ts}-${i}`,
      ts,
      channelId,
      channelName,
      username:
        typeof item.username === "string" && item.username.length > 0
          ? item.username
          : typeof item.user === "string" && item.user.length > 0
            ? item.user
            : "Unknown",
      text: item.text.trim(),
      permalink,
    });
  }
  return out;
}
