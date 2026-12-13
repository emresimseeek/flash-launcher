// Row builders for MDN Web Docs, DevDocs hits, and quick-reference landing items.

import type { Action, BadgeTone, MetadataEntry, Row, RowBadge } from "#flash";
import { linkActions } from "#flash/helpers";

import type { DocSearchHit } from "./client.ts";

interface QuickDocRef {
  readonly id: string;
  readonly title: string;
  readonly subtitle: string;
  readonly query: string;
  readonly url: string;
  readonly source: string;
  readonly category: string;
  readonly syntax: string;
}

const QUICK_REFS: readonly QuickDocRef[] = [
  {
    id: "quick:fetch",
    title: "Fetch API",
    subtitle: "HTTP requests, Request/Response, AbortController",
    query: "fetch",
    url: "https://developer.mozilla.org/en-US/docs/Web/API/Fetch_API",
    source: "MDN",
    category: "Web API",
    syntax: 'const res = await fetch(url, { signal });',
  },
  {
    id: "quick:array",
    title: "Array.prototype.map",
    subtitle: "map, filter, flatMap, reduce, toSorted, groupBy",
    query: "Array.prototype.map",
    url: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Array/map",
    source: "MDN",
    category: "JS",
    syntax: "const out = items.map((item, index) => transform(item, index));",
  },
  {
    id: "quick:grid",
    title: "CSS Grid Layout",
    subtitle: "grid-template-columns, subgrid, auto-fit, gap",
    query: "grid",
    url: "https://developer.mozilla.org/en-US/docs/Web/CSS/CSS_grid_layout",
    source: "MDN",
    category: "CSS",
    syntax: "display: grid;\ngrid-template-columns: repeat(auto-fit, minmax(220px, 1fr));\ngap: 16px;",
  },
  {
    id: "quick:promise",
    title: "Promise & Async",
    subtitle: "Promise.allSettled, Promise.withResolvers, async/await",
    query: "Promise",
    url: "https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Promise",
    source: "MDN",
    category: "JS",
    syntax: "const results = await Promise.allSettled([taskA(), taskB()]);",
  },
  {
    id: "quick:ts-utility",
    title: "TypeScript Utility Types",
    subtitle: "Partial, Required, Pick, Omit, Record, Awaited",
    query: "Utility Types",
    url: "https://devdocs.io/typescript/utility-types",
    source: "TypeScript",
    category: "TS",
    syntax: "type Draft<T> = Partial<Omit<T, \"id\">>;",
  },
  {
    id: "quick:rust-result",
    title: "Rust std::result::Result",
    subtitle: "Error handling, map, and_then, unwrap_or_else",
    query: "Result",
    url: "https://devdocs.io/rust/std/result/enum.result",
    source: "Rust",
    category: "Rust",
    syntax: "enum Result<T, E> { Ok(T), Err(E) }",
  },
];

function shortCategoryOf(hit: DocSearchHit): string {
  if (hit.source === "mdn") {
    const cat = (hit.category ?? "").trim().toLowerCase();
    if (cat === "api" || cat === "web api") return "Web API";
    if (cat === "javascript" || cat === "js") return "JS";
    if (cat === "css") return "CSS";
    if (cat === "html") return "HTML";
    if (cat === "http") return "HTTP";
    if (cat === "svg") return "SVG";
    return hit.category?.trim() || "Web";
  }
  const ds = hit.docset.trim().toLowerCase();
  if (ds === "typescript") return "TS";
  if (ds === "css") return "CSS";
  if (ds === "rust") return "Rust";
  return hit.docset;
}

function categoryTone(category: string, docset: string): BadgeTone {
  const norm = category.toLowerCase();
  const ds = docset.toLowerCase();
  if (norm === "css" || norm === "js" || norm === "javascript") return "purple";
  if (norm === "html" || norm === "rust" || norm === "http" || ds === "rust") return "orange";
  return "accent";
}

function syntaxLangFor(category: string): string {
  const norm = category.toLowerCase();
  if (norm === "css") return "css";
  if (norm === "html") return "html";
  if (norm === "rust") return "rust";
  if (norm === "ts" || norm === "typescript") return "ts";
  return "js";
}

export function buildQuickRefRows(): Row[] {
  return QUICK_REFS.map((ref) => {
    const tone = categoryTone(ref.category, ref.source);
    const lang = syntaxLangFor(ref.category);
    return {
      id: ref.id,
      title: ref.title,
      subtitle: ref.subtitle,
      accessory: ref.category,
      section: "Quick References",
      icon: ref.source === "MDN" ? "globe" : "code",
      badges: [{ text: ref.source, tone }],
      detail: {
        markdown: `# ${ref.title}\n\n${ref.subtitle}\n\n\`\`\`${lang}\n${ref.syntax}\n\`\`\`\n\n[Open Reference](${ref.url})`,
        metadata: [
          { label: "Source", text: ref.source },
          { label: "Category", text: ref.category },
          { label: "Example Query", text: ref.query },
          { label: "URL", text: ref.url, url: ref.url },
        ],
      },
      actions: [
        ...linkActions(ref.url, "Open in Flash", "Flash"),
        { kind: "setQuery", title: `Search “${ref.query}”`, text: ref.query, icon: "search" },
      ],
    };
  });
}

export function buildDocHitRow(hit: DocSearchHit): Row {
  const shortCat = shortCategoryOf(hit);
  const tone = categoryTone(shortCat, hit.docset);
  const badges: RowBadge[] = [
    { text: hit.source === "mdn" ? "MDN" : hit.docset, tone },
  ];
  if (
    hit.source === "devdocs" &&
    hit.category &&
    hit.category.toLowerCase() !== hit.docset.toLowerCase() &&
    hit.category.toLowerCase() !== shortCat.toLowerCase()
  ) {
    badges.push({ text: hit.category.slice(0, 24), tone: "neutral" });
  }

  const mdLink = `[${hit.title}](${hit.url})`;
  const metadata: MetadataEntry[] = [
    { label: "Source", text: hit.source === "mdn" ? "MDN Web Docs" : `${hit.docset} (DevDocs)` },
    { label: "Category", text: shortCat },
    ...(hit.category && hit.category !== shortCat ? [{ label: "Section", text: hit.category }] : []),
    { label: "URL", text: hit.url, url: hit.url },
  ];

  const actions: Action[] = [
    ...linkActions(hit.url, "Open in Flash", "Flash"),
    { kind: "copyText", title: "Copy Markdown Link", text: mdLink, icon: "code" },
    { kind: "pasteText", title: "Paste URL", text: hit.url },
  ];

  const summary = hit.summary || "_Open the documentation page to read the full API reference._";
  const lang = syntaxLangFor(shortCat);

  return {
    id: hit.id,
    title: hit.title,
    subtitle: hit.summary || hit.url,
    accessory: shortCat,
    section: hit.source === "mdn" ? "MDN Web Docs" : `${hit.docset} (DevDocs)`,
    icon: hit.source === "mdn" ? "globe" : "code",
    badges: badges.slice(0, 2),
    detail: {
      markdown: `# ${hit.title}\n\n${summary}\n\n\`\`\`${lang}\n${hit.title}\n\`\`\`\n\n${mdLink}`,
      metadata,
    },
    actions,
  };
}
