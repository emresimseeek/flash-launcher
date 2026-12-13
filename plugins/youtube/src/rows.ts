import type { Action, ListFilter, Row, RowBadge } from "#flash";
import { linkActions, markdownFromPlainText } from "#flash/helpers";
import { youtubeSearchUrl, type YouTubeFilterValue, type YouTubeItem } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-youtube";

export function typeFilter(selected: YouTubeFilterValue): ListFilter {
  return {
    placeholder: "Type",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All" },
      { value: "video", title: "Videos" },
      { value: "channel", title: "Channels" },
      { value: "playlist", title: "Playlists" },
    ],
  };
}

export function buildDirectSearchRow(query: string, hasApiKey: boolean): Row {
  const url = youtubeSearchUrl(query);
  return {
    id: "yt-direct",
    title: `Search YouTube for "${query}"`,
    subtitle: hasApiKey ? "Open full YouTube search results" : "Instant keyless YouTube search",
    section: "Search",
    icon: "search",
    badges: [{ text: hasApiKey ? "API v3" : "Keyless", tone: hasApiKey ? "accent" : "neutral" }],
    detail: {
      markdown: `### Search YouTube\n\nQuery: **${markdownFromPlainText(query)}**\n\n${
        hasApiKey
          ? "Press Enter to open full search results on YouTube."
          : "Using keyless YouTube suggestions. Add an optional YouTube Data API v3 key in Plugin Settings for rich video metadata."
      }`,
      metadata: [
        { label: "Query", text: query },
        { label: "Mode", text: hasApiKey ? "YouTube Data API v3" : "Keyless Suggest" },
        { label: "URL", text: "Open YouTube Search", url },
      ],
    },
    actions: [
      ...linkActions(url, "Search on YouTube", "Browser"),
      { kind: "pasteText", title: "Paste Search URL", text: url, icon: "doc" },
      { kind: "openSettings", title: "Configure API Key", icon: "settings" },
    ],
  };
}

export function buildSuggestionRows(query: string, suggestions: readonly string[]): Row[] {
  const rows: Row[] = [buildDirectSearchRow(query, false)];
  for (let i = 0; i < suggestions.length; i += 1) {
    const term = suggestions[i]!;
    const url = youtubeSearchUrl(term);
    rows.push({
      id: `yt-sug-${i}`,
      title: term,
      subtitle: "YouTube suggestion",
      section: "Suggestions",
      icon: "play",
      detail: {
        markdown: `### ${markdownFromPlainText(term)}\n\nLive autocomplete suggestion from YouTube.`,
        metadata: [
          { label: "Suggestion", text: `#${i + 1}` },
          { label: "Search Link", text: "Open on YouTube", url },
        ],
      },
      actions: [
        ...linkActions(url, "Open on YouTube", "Browser"),
        { kind: "setQuery", title: "Refine Query", text: term, icon: "search" },
        { kind: "pasteText", title: "Paste URL", text: url, icon: "doc" },
      ],
    });
  }
  return rows;
}

export function buildYouTubeApiRows(query: string, items: readonly YouTubeItem[]): Row[] {
  const rows: Row[] = items.map((item): Row => {
    const kindLabel = item.kind === "video" ? "Video" : item.kind === "channel" ? "Channel" : "Playlist";
    const badges: RowBadge[] = [{ text: kindLabel, tone: item.kind === "video" ? "danger" : "accent" }];
    if (item.isLive) {
      badges.push({ text: "LIVE", tone: "danger" });
    }
    const mdLink = `[${item.title}](${item.url})`;
    const actions: Action[] = [
      ...linkActions(item.url, item.kind === "video" ? "Watch on YouTube" : "Open on YouTube", "Browser"),
      { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
      { kind: "copyText", title: "Copy ID", text: item.id, icon: "copy" },
      { kind: "pasteText", title: "Paste URL", text: item.url, icon: "doc" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Results", icon: "refresh" },
    ];

    return {
      id: `yt:${item.kind}:${item.id}`,
      title: item.title,
      subtitle: item.channelTitle || kindLabel,
      accessory: item.publishedAt || undefined,
      section: `${kindLabel}s`,
      icon: item.kind === "video" ? "play" : item.kind === "playlist" ? "folder" : "globe",
      badges,
      detail: {
        markdown: [
          `### ${markdownFromPlainText(item.title)}`,
          item.channelTitle ? `**Channel:** ${markdownFromPlainText(item.channelTitle)}` : "",
          item.description ? markdownFromPlainText(item.description) : "No description provided.",
        ]
          .filter(Boolean)
          .join("\n\n"),
        metadata: [
          { label: "Type", text: kindLabel },
          ...(item.channelTitle ? [{ label: "Channel", text: item.channelTitle }] : []),
          ...(item.publishedAt ? [{ label: "Published", text: item.publishedAt }] : []),
          { label: "ID", text: item.id },
          { label: "Link", text: "Open on YouTube", url: item.url },
        ],
      },
      actions,
    };
  });

  rows.push(buildDirectSearchRow(query, true));
  return rows;
}
