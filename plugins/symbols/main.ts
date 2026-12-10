import type { Action, ListFilter, Plugin, QueryAnswer, QueryContext, Row } from "#flash";

import {
  formatCodePoint,
  formatHtmlEntity,
  formatJsEscape,
  searchSymbols,
  type SymbolEntry,
} from "./src/catalog.ts";

function buildSymbolActions(entry: SymbolEntry, editable: boolean | undefined): Action[] {
  const pasteAction: Action = { kind: "pasteText", title: "Paste Symbol", text: entry.char };
  const copyAction: Action = { kind: "copyText", title: "Copy Symbol", text: entry.char, icon: "copy" };
  const primary = editable === false ? [copyAction, pasteAction] : [pasteAction, copyAction];
  const cpLabel = formatCodePoint(entry.codePoint);

  return [
    ...primary,
    { kind: "copyText", title: `Copy ${cpLabel}`, text: cpLabel, section: "Developer Formats" },
    { kind: "copyText", title: "Copy HTML Entity", text: formatHtmlEntity(entry), section: "Developer Formats" },
    { kind: "copyText", title: "Copy Escape", text: formatJsEscape(entry.codePoint), section: "Developer Formats" },
  ];
}

function symbolToRow(entry: SymbolEntry, editable: boolean | undefined): Row {
  const cpLabel = formatCodePoint(entry.codePoint);
  const htmlEntity = formatHtmlEntity(entry);
  const jsEscape = formatJsEscape(entry.codePoint);
  const subtitle = `${cpLabel} · ${htmlEntity} · ${jsEscape}`;

  return {
    id: entry.id,
    title: entry.name,
    subtitle,
    accessory: cpLabel,
    section: entry.category,
    icon: "star",
    glyph: entry.char,
    badges: [{ text: entry.category, tone: "accent" }],
    detail: {
      markdown: `# ${entry.char}\n\n**${entry.name}**\n\n- **Unicode:** \`${cpLabel}\`\n- **HTML:** \`${htmlEntity}\`\n- **JS/CSS:** \`${jsEscape}\`${
        entry.aliases.length > 0 ? `\n- **Aliases:** ${entry.aliases.join(", ")}` : ""
      }`,
      metadata: [
        { label: "Code Point", text: cpLabel },
        { label: "Category", text: entry.category },
        { label: "HTML", text: htmlEntity },
      ],
    },
    actions: buildSymbolActions(entry, editable),
  };
}

function buildCategoryFilter(selected: string): ListFilter {
  const categories = Array.from(new Set(searchSymbols("").map((e) => e.category)));
  return {
    placeholder: "Category",
    style: "tabs",
    selected: selected || "all",
    options: [
      { value: "all", title: "All" },
      ...categories.map((cat) => ({ value: cat, title: cat })),
    ],
  };
}

export default {
  query(text, ctx: QueryContext): QueryAnswer {
    const selected = ctx.filter ?? "all";
    const matches = searchSymbols(text).filter(
      (entry) => selected === "all" || selected === "" || entry.category === selected,
    );
    const filter = buildCategoryFilter(selected);
    if (matches.length === 0) {
      return {
        rows: [
          {
            id: "sym-empty",
            title: `No symbol found for "${text.trim()}"`,
            subtitle: "Try a name (em dash, lambda), shortcut (->, !=, cmd), category, or U+XXXX",
            icon: "search",
          },
        ],
        layout: { kind: "list", splitView: true },
        filter,
        emptyView: {
          title: "No matching symbol",
          description: "Try a name, shortcut (->, !=, cmd), category, or U+XXXX.",
          icon: "star",
        },
      };
    }
    return {
      rows: matches.map((entry) => symbolToRow(entry, ctx.input?.editable)),
      layout: ctx.views.includes("grid")
        ? { kind: "grid", columns: 8, aspect: "1", cellStyle: "glyph" }
        : { kind: "list", splitView: true },
      filter,
    };
  },
} satisfies Plugin;
