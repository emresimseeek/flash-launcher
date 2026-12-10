import type { Row } from "#flash";
import { linkActions } from "#flash/helpers";
import type { EngineSpec } from "./engines.ts";

export type OpenPreference = "Flash" | "Browser";

/** Builds the prompt or search + suggestion rows for a query. */
export function buildWebSearchRows(
  query: string,
  engine: EngineSpec,
  opensIn: OpenPreference,
  suggestions: readonly string[] = [],
): Row[] {
  if (!query) {
    return [
      {
        id: "web-empty",
        title: `Search ${engine.name}`,
        subtitle: "Type a query to search the web or pick a live suggestion",
        section: "Search",
        icon: "search",
        badges: [{ text: engine.name, tone: "accent" }],
        detail: {
          markdown: `### ${engine.name} Web Search\n\nType any query to fetch live suggestions and open results in **${opensIn}**.`,
          metadata: [
            { label: "Engine", text: engine.name },
            { label: "Opens In", text: opensIn },
          ],
        },
      },
    ];
  }

  const directUrl = engine.searchUrl(query);
  const rows: Row[] = [
    {
      id: "web-direct",
      title: query,
      subtitle: `Search ${engine.name}`,
      section: "Search",
      icon: "search",
      badges: [{ text: engine.name, tone: "accent" }],
      detail: {
        markdown: `### Search ${engine.name}\n\nQuery: **${query}**\n\nOpens in **${opensIn}**.`,
        metadata: [
          { label: "Engine", text: engine.name },
          { label: "Query", text: query },
          { label: "Opens In", text: opensIn },
        ],
      },
      actions: linkActions(directUrl, undefined, opensIn),
    },
  ];

  for (let i = 0; i < suggestions.length; i += 1) {
    const suggestion = suggestions[i]!;
    const sugUrl = engine.searchUrl(suggestion);
    rows.push({
      id: `web-sug-${i}`,
      title: suggestion,
      subtitle: `${engine.name} suggestion`,
      section: "Suggestions",
      icon: "globe",
      detail: {
        markdown: `### ${suggestion}\n\nLive suggestion from **${engine.name}**.`,
        metadata: [
          { label: "Engine", text: engine.name },
          { label: "Suggestion", text: `#${i + 1}` },
          { label: "Opens In", text: opensIn },
        ],
      },
      actions: linkActions(sugUrl, undefined, opensIn),
    });
  }

  return rows;
}
