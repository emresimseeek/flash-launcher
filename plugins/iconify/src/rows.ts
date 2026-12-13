import type { Action, ListFilter, Row, RowBadge } from "#flash";
import { markdownFromPlainText } from "#flash/helpers";
import type { IconCollectionPrefix, IconResult } from "./api.ts";

export const COPY_SVG_ACTION_ID = "copy-svg";
export const PASTE_SVG_ACTION_ID = "paste-svg";
export const REFRESH_ACTION_ID = "refresh-iconify";

export function collectionFilter(selected: IconCollectionPrefix): ListFilter {
  return {
    placeholder: "Collection",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All" },
      { value: "lucide", title: "Lucide" },
      { value: "heroicons", title: "Heroicons" },
      { value: "tabler", title: "Tabler" },
      { value: "ph", title: "Phosphor" },
      { value: "simple-icons", title: "Simple Icons" },
    ],
  };
}

function collectionLabel(prefix: IconCollectionPrefix): string {
  switch (prefix) {
    case "lucide":
      return "Lucide";
    case "heroicons":
      return "Heroicons";
    case "tabler":
      return "Tabler";
    case "ph":
      return "Phosphor";
    case "simple-icons":
      return "Simple Icons";
    default:
      return "All";
  }
}

const GLYPH_RULES: readonly (readonly [RegExp, string])[] = [
  [/arrow[-_]?left|chevron[-_]?left|back/, "←"],
  [/arrow[-_]?right|chevron[-_]?right|forward/, "→"],
  [/arrow[-_]?up|chevron[-_]?up|upload/, "↑"],
  [/arrow[-_]?down|chevron[-_]?down|download/, "↓"],
  [/arrow|compass|navigation|move/, "↗"],
  [/home|house/, "⌂"],
  [/search|magnify|zoom/, "⌕"],
  [/terminal|command|code|braces|bracket/, "⌘"],
  [/mail|envelope|inbox|send/, "✉"],
  [/lock|shield|key|security/, "⛨"],
  [/play|video|movie/, "▶"],
  [/pause/, "‖"],
  [/music|audio|volume|speaker|headphones/, "♪"],
  [/star|sparkle|award/, "★"],
  [/heart|like|love/, "♥"],
  [/setting|gear|cog|wrench|slider/, "⚙"],
  [/check|done|tick|verify/, "✓"],
  [/plus|add/, "＋"],
  [/minus|remove/, "−"],
  [/close|cross|cancel|x-mark/, "✕"],
  [/cloud|weather/, "☁"],
  [/sun|light|day/, "☀"],
  [/moon|dark|night/, "☾"],
  [/bolt|zap|flash|lightning/, "⚡"],
  [/edit|pen|pencil|write/, "✎"],
  [/clock|time|timer|watch|history/, "◷"],
  [/calendar|date/, "⊞"],
  [/folder|file|document|page/, "▤"],
  [/user|person|profile|account|users/, "◎"],
  [/globe|world|earth|web/, "⊕"],
  [/link|chain|external/, "∞"],
  [/refresh|reload|sync|repeat|rotate/, "↻"],
  [/copy|clipboard|duplicate/, "❐"],
  [/menu|list|bars|align/, "☰"],
  [/grid|layout|dashboard/, "▦"],
  [/camera|image|photo|picture/, "◫"],
  [/git|branch|merge|commit/, "⎇"],
  [/database|server|cpu|hard-drive/, "⛁"],
  [/bell|notification|alert/, "◉"],
  [/trash|delete|bin/, "⌫"],
];

export function glyphForIcon(name: string, prefix: string): string {
  const lower = name.toLowerCase();
  for (const [pattern, glyph] of GLYPH_RULES) {
    if (pattern.test(lower)) {
      return glyph;
    }
  }
  switch (prefix) {
    case "lucide":
      return "◇";
    case "heroicons":
      return "◈";
    case "tabler":
      return "⊞";
    case "ph":
      return "✦";
    case "simple-icons":
      return "⬡";
    default:
      return "◈";
  }
}

const STARTER_TOPICS: readonly {
  readonly query: string;
  readonly title: string;
  readonly subtitle: string;
  readonly icon: string;
  readonly glyph: string;
}[] = [
  { query: "arrow", title: "Arrows", subtitle: "Directional arrows & navigation", icon: "compass", glyph: "→" },
  { query: "home", title: "Interface", subtitle: "Home, dashboards & UI actions", icon: "sparkles", glyph: "⌂" },
  { query: "terminal", title: "Developer", subtitle: "Terminals, code & git icons", icon: "code", glyph: "⌘" },
  { query: "mail", title: "Messaging", subtitle: "Mail, chat & notifications", icon: "message", glyph: "✉" },
  { query: "lock", title: "Security", subtitle: "Locks, shields & keys", icon: "key", glyph: "⛨" },
  { query: "play", title: "Media", subtitle: "Playback, audio & camera", icon: "play", glyph: "▶" },
];

export function buildStarterRows(prefix: IconCollectionPrefix): Row[] {
  const label = collectionLabel(prefix);
  const scope = prefix === "all" ? "200,000+ icons" : `${label} icons`;
  return STARTER_TOPICS.map((topic): Row => ({
    id: `starter:${topic.query}`,
    title: topic.title,
    subtitle: topic.subtitle,
    accessory: `Search "${topic.query}"`,
    section: `Browse ${scope}`,
    icon: topic.icon,
    glyph: topic.glyph,
    badges: [{ text: label, tone: "accent" }],
    detail: {
      markdown: `### ${topic.title}\n\nPress Enter to search **${topic.query}** across **${scope}**, then copy raw SVG markup, icon names, or JSX snippets.`,
      metadata: [
        { label: "Query", text: topic.query },
        { label: "Collection", text: label },
      ],
    },
    actions: [{ kind: "setQuery", title: `Search "${topic.query}"`, text: topic.query, icon: "search" }],
  }));
}

export function buildIconRows(icons: readonly IconResult[], total: number): Row[] {
  return icons.map((icon): Row => {
    const jsxSnippet = `<Icon icon="${icon.id}" />`;
    const imgSnippet = `<img src="${icon.svgUrl}" alt="${icon.name}" width="24" height="24" />`;
    const badges: RowBadge[] = [
      { text: icon.prefix, tone: "accent" },
      { text: icon.collection.license, tone: "neutral" },
    ];

    const actions: Action[] = [
      {
        kind: "run",
        id: COPY_SVG_ACTION_ID,
        title: "Copy SVG",
        data: { id: icon.id, prefix: icon.prefix, name: icon.name },
        icon: "copy",
      },
      { kind: "copyText", title: "Copy Icon Name", text: icon.id, icon: "code" },
      {
        kind: "run",
        id: PASTE_SVG_ACTION_ID,
        title: "Paste SVG",
        data: { id: icon.id, prefix: icon.prefix, name: icon.name },
        icon: "doc",
      },
      { kind: "copyText", title: "Copy React/JSX", text: jsxSnippet, icon: "code" },
      { kind: "pasteText", title: "Paste Icon Name", text: icon.id, icon: "doc" },
      { kind: "copyText", title: "Copy SVG CDN URL", text: icon.svgUrl, icon: "link" },
      { kind: "openUrl", title: "Open on Iconify", url: icon.pageUrl, target: "browser", icon: "globe" },
      { kind: "run", id: REFRESH_ACTION_ID, title: "Refresh Search", icon: "refresh" },
    ];

    const md = [
      `### \`${markdownFromPlainText(icon.id)}\``,
      `**Collection:** ${markdownFromPlainText(icon.collection.name)}`,
      `**JSX Usage:**\n\`\`\`tsx\n${jsxSnippet}\n\`\`\``,
      `**HTML Image:**\n\`\`\`html\n${imgSnippet}\n\`\`\``,
    ].join("\n\n");

    return {
      id: `icon:${icon.id}`,
      title: icon.name,
      subtitle: icon.collection.name,
      accessory: icon.collection.height ? `${icon.collection.height}px` : icon.prefix,
      section: `Icons (${total} matches)`,
      icon: "sparkles",
      glyph: glyphForIcon(icon.name, icon.prefix),
      ...(icon.inlineSvg
        ? {
            visual: {
              kind: "image" as const,
              src: icon.inlineSvg,
              checkerboard: true,
              caption: icon.id,
            },
          }
        : {}),
      badges,
      detail: {
        markdown: md,
        metadata: [
          { label: "Icon ID", text: icon.id },
          { label: "Collection", text: icon.collection.name },
          { label: "License", text: icon.collection.license },
          ...(icon.collection.author ? [{ label: "Author", text: icon.collection.author }] : []),
          ...(icon.collection.height ? [{ label: "Grid", text: `${icon.collection.height}x${icon.collection.height}` }] : []),
          { label: "SVG URL", text: icon.svgUrl, url: icon.svgUrl },
          { label: "Catalog", text: "Open on Iconify", url: icon.pageUrl },
        ],
      },
      actions,
    };
  });
}
