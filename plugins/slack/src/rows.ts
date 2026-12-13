import type { Action, ListFilter, QueryAnswer, Row, RowBadge } from "#flash";
import { foldForMatch, markdownFromPlainText } from "#flash/helpers";
import type { SlackChannel, SlackMessageMatch } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-slack";

export type ChannelFilterValue = "all" | "public" | "private" | "dm";
export type SearchScopeValue = "all" | "default";

export function channelFilter(selected: ChannelFilterValue): ListFilter {
  return {
    placeholder: "Filter channels",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All" },
      { value: "public", title: "Public" },
      { value: "private", title: "Private" },
      { value: "dm", title: "DMs" },
    ],
  };
}

export function searchScopeFilter(selected: SearchScopeValue, defaultChannel: string): ListFilter | undefined {
  const clean = defaultChannel.trim().replace(/^#/, "");
  if (!clean) {
    return undefined;
  }
  return {
    placeholder: "Search scope",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All Channels" },
      { value: "default", title: `#${clean}` },
    ],
  };
}

export function missingSlackTokenAnswer(): QueryAnswer {
  return {
    rows: [],
    layout: { kind: "list", splitView: true },
    window: "studio",
    emptyView: {
      title: "Connect Slack in Settings",
      description:
        "Add a Slack User (xoxp-) or Bot (xoxb-) OAuth token in Plugin Settings to browse channels and search workspace messages.",
      icon: "key",
    },
  };
}

function channelKindLabel(ch: SlackChannel): { label: string; typeText: string; tone: RowBadge["tone"]; icon: string } {
  if (ch.isIm || ch.isMpim) {
    return {
      label: ch.isMpim ? "Group DM" : "DM",
      typeText: ch.isMpim ? "Group Direct Message" : "Direct Message",
      tone: "neutral",
      icon: "message",
    };
  }
  if (ch.isPrivate) {
    return { label: "Private", typeText: "Private Channel", tone: "purple", icon: "lock" };
  }
  return { label: "#channel", typeText: "Public Channel", tone: "accent", icon: "globe" };
}

function isDefaultChannel(ch: SlackChannel, defaultChannel: string): boolean {
  const norm = defaultChannel.trim().replace(/^#/, "").toLowerCase();
  if (!norm) {
    return false;
  }
  return ch.id.toLowerCase() === norm || ch.name.toLowerCase() === norm;
}

function matchesChannelFilter(ch: SlackChannel, filter: ChannelFilterValue): boolean {
  if (filter === "all") return true;
  if (filter === "dm") return ch.isIm || ch.isMpim;
  if (filter === "private") return ch.isPrivate && !ch.isIm && !ch.isMpim;
  return !ch.isPrivate && !ch.isIm && !ch.isMpim;
}

function formatMemberCount(ch: SlackChannel): string {
  if (ch.numMembers > 0) {
    return ch.numMembers === 1 ? "1 member" : `${ch.numMembers} members`;
  }
  return ch.isIm || ch.isMpim ? "Direct" : ch.id;
}

function quoteLines(text: string): string {
  return markdownFromPlainText(text)
    .split("\n")
    .map((line) => `> ${line}`)
    .join("\n");
}

export function buildChannelRows(
  channels: readonly SlackChannel[],
  query: string,
  filter: ChannelFilterValue,
  defaultChannel: string,
): Row[] {
  const folded = foldForMatch(query.trim());
  const filtered = channels.filter((ch) => {
    if (!matchesChannelFilter(ch, filter)) {
      return false;
    }
    if (!folded) {
      return true;
    }
    const haystack = foldForMatch(`${ch.name} ${ch.id} ${ch.topic} ${ch.purpose}`);
    return haystack.includes(folded);
  });

  const sorted = [...filtered].sort((a, b) => {
    const aDef = isDefaultChannel(a, defaultChannel) ? 1 : 0;
    const bDef = isDefaultChannel(b, defaultChannel) ? 1 : 0;
    if (aDef !== bDef) return bDef - aDef;
    return a.name.localeCompare(b.name);
  });

  return sorted.map((ch): Row => {
    const meta = channelKindLabel(ch);
    const pinned = isDefaultChannel(ch, defaultChannel);
    const displayName = ch.isIm || ch.isMpim ? ch.name : `#${ch.name}`;
    const url = `https://slack.com/app_redirect?channel=${encodeURIComponent(ch.id)}`;
    const memberSummary = formatMemberCount(ch);

    const badges: RowBadge[] = [];
    if (pinned) {
      badges.push({ text: "Default", tone: "success" });
    }
    badges.push({ text: meta.label, tone: meta.tone });

    const mdParts = [
      `### ${markdownFromPlainText(displayName)}`,
      `**${meta.typeText}** · ${memberSummary} · ${ch.isMember ? "Joined" : "Not joined"}`,
    ];
    if (ch.topic) {
      mdParts.push(`**Topic**\n\n${quoteLines(ch.topic)}`);
    }
    if (ch.purpose) {
      mdParts.push(`**Purpose**\n\n${markdownFromPlainText(ch.purpose)}`);
    }
    if (!ch.topic && !ch.purpose) {
      mdParts.push("No topic or description set for this conversation.");
    }

    const actions: Action[] = [
      { kind: "openUrl", title: "Open in Slack", url, target: "browser", icon: "link" },
      { kind: "copyText", title: "Copy Channel Name", text: displayName, icon: "copy" },
      { kind: "copyText", title: "Copy Channel ID", text: ch.id, icon: "code" },
      { kind: "pasteText", title: "Paste Channel Mention", text: displayName, icon: "doc" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Channels", icon: "refresh" },
    ];

    return {
      id: `channel:${ch.id}`,
      title: displayName,
      subtitle: ch.topic || ch.purpose || meta.typeText,
      accessory: memberSummary,
      section: pinned ? "Default Channel" : ch.isIm || ch.isMpim ? "Direct Messages" : "Channels",
      icon: meta.icon,
      badges,
      detail: {
        markdown: mdParts.join("\n\n"),
        metadata: [
          { label: "Channel", text: displayName },
          { label: "Channel ID", text: ch.id },
          { label: "Type", text: meta.typeText },
          { label: "Members", text: ch.numMembers > 0 ? String(ch.numMembers) : "Direct" },
          { label: "Membership", text: ch.isMember ? "Joined" : "Not joined" },
          { label: "Link", text: "Open in Slack", url },
        ],
      },
      actions,
    };
  });
}

function formatSlackTs(ts: string): string {
  const seconds = Number.parseFloat(ts);
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return ts;
  }
  return new Date(seconds * 1000).toISOString().slice(0, 16).replace("T", " ") + " UTC";
}

function snippetTitle(text: string): string {
  const single = text.replace(/\s+/g, " ").trim();
  if (single.length <= 96) {
    return single || "(Empty message)";
  }
  return `${single.slice(0, 93)}...`;
}

export function buildMessageRows(matches: readonly SlackMessageMatch[], query: string): Row[] {
  return matches.map((msg): Row => {
    const formattedDate = formatSlackTs(msg.ts);
    const channelTag = msg.channelName.startsWith("#") ? msg.channelName : `#${msg.channelName}`;
    const actions: Action[] = [
      { kind: "openUrl", title: "Open in Slack", url: msg.permalink, target: "browser", icon: "link" },
      { kind: "copyText", title: "Copy Message Text", text: msg.text, icon: "copy" },
      { kind: "pasteText", title: "Paste Message Text", text: msg.text, icon: "doc" },
      { kind: "copyText", title: "Copy Permalink", text: msg.permalink, icon: "link" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Results", icon: "refresh" },
    ];

    const mdParts = [
      `### ${markdownFromPlainText(channelTag)}`,
      `**@${markdownFromPlainText(msg.username)}** · ${formattedDate}`,
      quoteLines(msg.text),
    ];

    return {
      id: `msg:${msg.id}`,
      title: snippetTitle(msg.text),
      subtitle: `${msg.username} in ${channelTag}`,
      accessory: formattedDate.slice(0, 10),
      section: `Matches for "${query}"`,
      icon: "message",
      badges: [{ text: channelTag, tone: "accent" }],
      detail: {
        markdown: mdParts.join("\n\n"),
        metadata: [
          { label: "Channel", text: channelTag },
          { label: "Author", text: msg.username },
          { label: "Timestamp", text: formattedDate },
          ...(msg.channelId ? [{ label: "Channel ID", text: msg.channelId }] : []),
          { label: "Permalink", text: "Open in Slack", url: msg.permalink },
        ],
      },
      actions,
    };
  });
}
