import type { Action, ListFilter, QueryAnswer, Row, RowBadge } from "#flash";
import { markdownFromPlainText } from "#flash/helpers";
import type { MusicItem, MusicProvider } from "./api.ts";

export const REFRESH_ACTION_ID = "refresh-music";

export function providerFilter(selected: MusicProvider): ListFilter {
  return {
    placeholder: "Music Catalog",
    style: "tabs",
    selected,
    options: [
      { value: "apple", title: "Apple Music" },
      { value: "spotify", title: "Spotify" },
    ],
  };
}

export function formatDuration(ms: number | undefined): string {
  if (typeof ms !== "number" || !Number.isFinite(ms) || ms <= 0) {
    return "";
  }
  const totalSec = Math.round(ms / 1000);
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${secs < 10 ? "0" : ""}${secs}`;
}

export function missingSpotifyTokenAnswer(): QueryAnswer {
  return {
    rows: [],
    layout: { kind: "list", splitView: true },
    window: "studio",
    filter: providerFilter("spotify"),
    emptyView: {
      title: "Connect Spotify in Settings",
      description:
        "Add a Spotify Web API bearer token in Plugin Settings to search Spotify, or switch to the Apple Music tab for keyless search.",
      icon: "key",
    },
  };
}

function sectionForKind(kind: MusicItem["kind"]): string {
  if (kind === "track") return "Tracks";
  if (kind === "album") return "Albums";
  return "Artists";
}

function iconForKind(kind: MusicItem["kind"]): string {
  if (kind === "track") return "music";
  if (kind === "album") return "disc";
  return "sparkles";
}

export function buildMusicRows(items: readonly MusicItem[]): Row[] {
  return items.map((item): Row => {
    const providerLabel = item.provider === "spotify" ? "Spotify" : "Apple Music";
    const duration = formatDuration(item.durationMs);
    const shareText = item.kind === "artist" ? item.artist : `${item.artist} - ${item.title}`;

    const badges: RowBadge[] = [
      { text: providerLabel, tone: item.provider === "spotify" ? "success" : "danger" },
    ];
    if (item.explicit) {
      badges.push({ text: "Explicit", tone: "warning" });
    }

    const subtitleLine = [
      item.kind !== "artist" ? `**${markdownFromPlainText(item.artist)}**` : "",
      item.album && item.kind === "track" ? markdownFromPlainText(item.album) : "",
      duration,
    ]
      .filter(Boolean)
      .join(" · ");

    const mdLines = [
      `### ${markdownFromPlainText(item.title)}`,
      subtitleLine,
      [
        item.genre ? `**Genre:** ${markdownFromPlainText(item.genre)}` : "",
        item.releaseDate ? `**Released:** ${item.releaseDate}` : "",
        item.explicit ? "**Content:** Explicit" : "",
      ]
        .filter(Boolean)
        .join(" · "),
    ].filter(Boolean);

    const actions: Action[] = [
      { kind: "openUrl", title: `Open in ${providerLabel}`, url: item.url, target: "browser", icon: "link" },
      ...(item.previewUrl
        ? [{ kind: "openUrl" as const, title: "Open Audio Preview", url: item.previewUrl, target: "browser" as const, icon: "play" }]
        : []),
      { kind: "copyText", title: "Copy Share Link", text: item.url, icon: "copy" },
      { kind: "copyText", title: "Copy Artist & Title", text: shareText, icon: "doc" },
      { kind: "pasteText", title: "Paste Artist & Title", text: shareText, icon: "doc" },
    ];
    if (item.uri) {
      actions.push({ kind: "copyText", title: "Copy Spotify URI", text: item.uri, icon: "code" });
    }
    if (item.previewUrl) {
      actions.push({ kind: "copyText", title: "Copy Preview URL", text: item.previewUrl, icon: "copy" });
    }
    actions.push({ kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Search", icon: "refresh" });

    return {
      id: item.id,
      title: item.title,
      subtitle:
        item.kind === "track" && item.album
          ? `${item.artist} · ${item.album}`
          : item.kind === "artist"
            ? item.genre || "Artist"
            : item.artist,
      accessory: duration || item.releaseDate?.slice(0, 4) || undefined,
      section: sectionForKind(item.kind),
      icon: iconForKind(item.kind),
      ...(item.artworkUrl ? { image: item.artworkUrl } : {}),
      badges,
      detail: {
        markdown: mdLines.join("\n\n"),
        metadata: [
          { label: "Catalog", text: providerLabel },
          { label: "Artist", text: item.artist },
          ...(item.album ? [{ label: "Album", text: item.album }] : []),
          ...(duration ? [{ label: "Duration", text: duration }] : []),
          ...(item.genre ? [{ label: "Genre", text: item.genre }] : []),
          ...(item.releaseDate ? [{ label: "Release Date", text: item.releaseDate }] : []),
          ...(item.uri ? [{ label: "URI", text: item.uri }] : []),
          ...(item.previewUrl ? [{ label: "Preview", text: "Listen to Sample", url: item.previewUrl }] : []),
          { label: "Link", text: `Open in ${providerLabel}`, url: item.url },
        ],
      },
      actions,
    };
  });
}
