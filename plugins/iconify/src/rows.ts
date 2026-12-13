import type { Action, ListFilter, Row, RowBadge } from "#flash";
import { markdownFromPlainText } from "#flash/helpers";
import type { IconCollectionPrefix, IconResult } from "./api.ts";

export const COPY_SVG_ACTION_ID = "copy-svg";
export const PASTE_SVG_ACTION_ID = "paste-svg";
export const REFRESH_ACTION_ID = "refresh-iconify";

export function collectionFilter(selected: IconCollectionPrefix): ListFilter {
  return {
    placeholder: "Icon Set",
    style: "tabs",
    selected,
    options: [
      { value: "all", title: "All Sets" },
      { value: "lucide", title: "Lucide" },
      { value: "mdi", title: "Material" },
      { value: "heroicons", title: "Heroicons" },
      { value: "tabler", title: "Tabler" },
      { value: "ph", title: "Phosphor" },
    ],
  };
}

const STARTER_TOPICS: readonly { readonly query: string; readonly title: string; readonly subtitle: string; readonly icon: string }[] = [
  { query: "arrow", title: "Arrows & Navigation", subtitle: "Directional arrows, chevrons, and navigation icons", icon: "compass" },
  { query: "home", title: "Interface & Home", subtitle: "Core UI actions, home, dashboards, and layout icons", icon: "sparkles" },
  { query: "terminal", title: "Developer & Code", subtitle: "Terminals, brackets, git branches, and cloud icons", icon: "code" },
  { query: "mail", title: "Communication", subtitle: "Mail, chat bubbles, bells, and notification badges", icon: "message" },
  { query: "lock", title: "Security & Keys", subtitle: "Locks, shields, keys, and authentication glyphs", icon: "key" },
  { query: "play", title: "Media & Audio", subtitle: "Playback controls, speakers, cameras, and playlists", icon: "play" },
];

export function buildStarterRows(prefix: IconCollectionPrefix): Row[] {
  const scope = prefix === "all" ? "200,000+ icons" : `${prefix} icon set`;
  return STARTER_TOPICS.map((topic): Row => ({
    id: `starter:${topic.query}`,
    title: topic.title,
    subtitle: topic.subtitle,
    accessory: `Search "${topic.query}"`,
    section: `Browse ${scope}`,
    icon: topic.icon,
    badges: [{ text: prefix === "all" ? "All Sets" : prefix, tone: "accent" }],
    detail: {
      markdown: `### ${topic.title}\n\nPress Enter to search **${topic.query}** across **${scope}**, then copy raw SVG markup, icon IDs, or JSX tags.`,
      metadata: [
        { label: "Query", text: topic.query },
        { label: "Filter", text: prefix === "all" ? "All Icon Sets" : prefix },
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
    if (icon.collection.height) {
      badges.push({ text: `${icon.collection.height}px`, tone: "purple" });
    }

    const actions: Action[] = [
      {
        kind: "run",
        id: COPY_SVG_ACTION_ID,
        title: "Copy Raw SVG",
        data: { id: icon.id, prefix: icon.prefix, name: icon.name },
        icon: "copy",
      },
      { kind: "copyText", title: "Copy Icon Name", text: icon.id, icon: "code" },
      { kind: "pasteText", title: "Paste Icon Name", text: icon.id, icon: "doc" },
      {
        kind: "run",
        id: PASTE_SVG_ACTION_ID,
        title: "Paste Raw SVG",
        data: { id: icon.id, prefix: icon.prefix, name: icon.name },
        icon: "doc",
      },
      { kind: "copyText", title: "Copy Iconify JSX", text: jsxSnippet, icon: "code" },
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
      subtitle: `${icon.collection.name} (${icon.id})`,
      accessory: icon.collection.height ? `${icon.collection.height}px` : icon.prefix,
      section: `Icons (${total} matches)`,
      icon: "sparkles",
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
