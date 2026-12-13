// Row builders for MDN Web Docs, DevDocs hits, and quick-reference landing items.

import type { Action, MetadataEntry, Row, RowBadge } from "#flash";
import { linkActions } from "#flash/helpers";

import type { DocSearchHit } from "./client.ts";

interface QuickDocRef {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string;
  readonly query: string;
  readonly url: string;
  readonly tag: string;
}

const QUICK_REFS: readonly QuickDocRef[] = [
  {
    id: "quick:fetch",
    title: "Fetch API",
    subtitle: "HTTP requests, Request/Response, AbortController",
    query: "fetch",
    url: "https://developer.mozilla.org/en-US/docs/Web/API/Fetch_API",
    tag: "Web API",
  },
  {
    id: "quick:array",
    title: "Array Prototype Methods",
    subtitle: "map, filter, flatMap, reduce, toSorted, groupBy",
    query: "Array.prototype",
    url: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Array",
    tag: "JavaScript",
  },
  {
    id: "quick:grid",
    title: "CSS Grid Layout",
    subtitle: "grid-template-columns, subgrid, auto-fit, gap",
    query: "css grid",
    url: "https://developer.mozilla.org/en-US/docs/Web/CSS/CSS_grid_layout",
    tag: "CSS",
  },
  {
    id: "quick:promise",
    title: "Promise & Async",
    subtitle: "Promise.allSettled, Promise.withResolvers, async/await",
    query: "Promise",
    url: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Promise",
    tag: "JavaScript",
  },
  {
    id: "quick:ts-utility",
    title: "TypeScript Utility Types",
    subtitle: "Partial, Required, Pick, Omit, Record, Awaited",
    query: "Utility Types",
    url: "https://devdocs.io/typescript/utility-types",
    tag: "TypeScript",
  },
  {
    id: "quick:rust-result",
    title: "Rust std::result::Result",
    subtitle: "Error handling, map, and_then, unwrap_or_else",
    query: "Result",
    url: "https://devdocs.io/rust/std/result/enum.result",
    tag: "Rust",
  },
];

export function buildQuickRefRows(): Row[] {
  return QUICK_REFS.map((ref) => ({
    id: ref.id,
    title: ref.title,
    subtitle: ref.subtitle,
    section: "Quick References",
    icon: "doc",
    badges: [{ text: ref.tag, tone: "accent" }],
    detail: {
      markdown: `# ${ref.title}\n\n${ref.subtitle}\n\n[Open Reference](${ref.url})`,
      metadata: [
        { label: "Category", text: ref.tag },
        { label: "URL", text: ref.url, url: ref.url },
      ],
    },
    actions: [
      ...linkActions(ref.url, "Open in Flash", "Flash"),
      { kind: "setQuery", title: `Search “${ref.query}”`, text: ref.query, icon: "search" },
    ],
  }));
}

export function buildDocHitRow(hit: DocSearchHit): Row {
  const badges: RowBadge[] = [
    { text: hit.docset, tone: hit.source === "mdn" ? "accent" : "purple" },
    ...(hit.category && hit.category !== hit.docset
      ? [{ text: hit.category.slice(0, 24), tone: "neutral" as const }]
      : []),
  ];

  const mdLink = `[${hit.title}](${hit.url})`;
  const metadata: MetadataEntry[] = [
    { label: "Source", text: hit.docset },
    ...(hit.category ? [{ label: "Section", text: hit.category }] : []),
    { label: "URL", text: hit.url, url: hit.url },
  ];

  const actions: Action[] = [
    ...linkActions(hit.url, "Open in Flash", "Flash"),
    { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
    { kind: "pasteText", title: "Paste URL", text: hit.url },
  ];

  return {
    id: hit.id,
    title: hit.title,
    subtitle: hit.summary || hit.url,
    section: hit.source === "mdn" ? "MDN Web Docs" : `${hit.docset} (DevDocs)`,
    icon: hit.source === "mdn" ? "globe" : "code",
    badges: badges.slice(0, 4),
    detail: {
      markdown: `# ${hit.title}\n\n${hit.summary || "_Open the documentation page to read the full API reference._"}\n\n${mdLink}`,
      metadata,
    },
    actions,
  };
}
