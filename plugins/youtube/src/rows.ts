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

export function formatViewCount(views: number | undefined): string {
  if (typeof views !== "number" || !Number.isFinite(views) || views < 0) return "";
  if (views >= 1_000_000_000) return `${(views / 1_000_000_000).toFixed(1).replace(/\.0$/, "")}B views`;
  if (views >= 1_000_000) return `${(views / 1_000_000).toFixed(1).replace(/\.0$/, "")}M views`;
  if (views >= 1_000) return `${(views / 1_000).toFixed(1).replace(/\.0$/, "")}K views`;
  return `${Math.round(views)} views`;
}

function buildVideoAccessory(item: YouTubeItem): string | undefined {
  const parts: string[] = [];
  if (item.isLive) {
    parts.push("LIVE");
  } else if (item.duration) {
    parts.push(item.duration);
  }
  const views = formatViewCount(item.viewCount);
  if (views) {
    parts.push(views);
  }
  if (parts.length > 0) {
    return parts.join(" · ");
  }
  return item.publishedAt || undefined;
}

export function buildDirectSearchRow(query: string, hasApiKey: boolean): Row {
  const url = youtubeSearchUrl(query);
  return {
    id: "yt-direct",
    title: `Search YouTube for "${query}"`,
    subtitle: hasApiKey ? "Open full results on youtube.com" : "Instant keyless YouTube search",
    accessory: hasApiKey ? "Web Search" : "Keyless",
    section: "Search",
    icon: "search",
    badges: [{ text: hasApiKey ? "API v3" : "Keyless", tone: hasApiKey ? "accent" : "neutral" }],
    detail: {
      markdown: [
        "### Search YouTube",
        `Query: **${markdownFromPlainText(query)}**`,
        hasApiKey
          ? "Press Enter to open full search results on YouTube."
          : "Using keyless YouTube suggestions. Add an optional YouTube Data API v3 key in Plugin Settings for thumbnails, duration, and view counts.",
      ].join("\n\n"),
      metadata: [
        { label: "Query", text: query },
        { label: "Mode", text: hasApiKey ? "YouTube Data API v3" : "Keyless Suggest" },
        { label: "Watch Search", text: "Open on YouTube", url },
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
      subtitle: "YouTube search suggestion",
      accessory: `#${i + 1}`,
      section: "Suggestions",
      icon: "play",
      detail: {
        markdown: [
          `### ${markdownFromPlainText(term)}`,
          "Live autocomplete suggestion from YouTube. Press Enter to open results or refine the query in Flash.",
        ].join("\n\n"),
        metadata: [
          { label: "Query", text: term },
          { label: "Rank", text: `#${i + 1}` },
          { label: "Watch Search", text: "Open on YouTube", url },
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
    const badges: RowBadge[] = item.isLive
      ? [{ text: "LIVE", tone: "danger" }]
      : [
          {
            text: kindLabel,
            tone: item.kind === "video" ? "danger" : item.kind === "playlist" ? "purple" : "accent",
          },
        ];

    const subtitleParts = [item.channelTitle, item.publishedAt].filter(Boolean);
    const subtitle = subtitleParts.length > 0 ? subtitleParts.join(" · ") : kindLabel;
    const viewsText = formatViewCount(item.viewCount);
    const mdLink = `[${item.title}](${item.url})`;

    const actions: Action[] = [
      ...linkActions(item.url, item.kind === "video" ? "Watch on YouTube" : "Open on YouTube", "Browser"),
      { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
      { kind: "pasteText", title: "Paste URL", text: item.url, icon: "doc" },
      ...(item.channelUrl
        ? [{ kind: "openUrl" as const, title: "Open Channel", url: item.channelUrl, target: "browser" as const, icon: "globe" }]
        : []),
      { kind: "copyText", title: "Copy ID", text: item.id, icon: "copy" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Results", icon: "refresh" },
    ];

    const statsLine = [
      item.channelTitle ? `**${markdownFromPlainText(item.channelTitle)}**` : "",
      item.publishedAt,
      item.isLive ? "**LIVE**" : item.duration ?? "",
      viewsText,
    ]
      .filter(Boolean)
      .join(" · ");

    return {
      id: `yt:${item.kind}:${item.id}`,
      title: item.title,
      subtitle,
      accessory: buildVideoAccessory(item),
      section: `${kindLabel}s`,
      icon: item.kind === "video" ? "play" : item.kind === "playlist" ? "folder" : "globe",
      ...(item.thumbnailUrl ? { image: item.thumbnailUrl } : {}),
      badges,
      detail: {
        markdown: [
          `### ${markdownFromPlainText(item.title)}`,
          statsLine,
          item.description ? markdownFromPlainText(item.description) : "No description provided.",
        ]
          .filter(Boolean)
          .join("\n\n"),
        metadata: [
          { label: "Type", text: item.isLive ? "Live Video" : kindLabel },
          ...(item.channelTitle
            ? [{ label: "Channel", text: item.channelTitle, ...(item.channelUrl ? { url: item.channelUrl } : {}) }]
            : []),
          ...(item.publishedAt ? [{ label: "Published", text: item.publishedAt }] : []),
          ...(item.duration ? [{ label: "Duration", text: item.duration }] : []),
          ...(viewsText ? [{ label: "Views", text: viewsText }] : []),
          { label: "Watch", text: "Open on YouTube", url: item.url },
        ],
      },
      actions,
    };
  });

  rows.push(buildDirectSearchRow(query, true));
  return rows;
}
