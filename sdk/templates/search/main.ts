import type { Plugin, Row } from "#flash";
import { errorRow, fetchJson } from "#flash/helpers";

interface SearchResponse {
  items?: Array<{ full_name: string; description?: string | null; html_url: string }>;
}

export default {
  async query(text, ctx) {
    const q = text.trim();
    if (!q) {
      return [
        {
          id: "prompt",
          title: "Type to search repositories",
          subtitle: "Queries api.github.com as you type",
          actions: [],
        },
      ];
    }
    try {
      const url = `https://api.github.com/search/repositories?q=${encodeURIComponent(q)}&per_page=10`;
      const data = await fetchJson<SearchResponse>(url, { signal: ctx.signal });
      const rows: Row[] = (data.items ?? []).map((repo) => ({
        id: repo.full_name,
        title: repo.full_name,
        subtitle: repo.description ?? "",
        actions: [
          { kind: "openUrl", title: "Open in Browser", url: repo.html_url },
          { kind: "copyText", title: "Copy URL", text: repo.html_url },
        ],
      }));
      return rows;
    } catch (err) {
      return [errorRow(err, "Search failed")];
    }
  },
} satisfies Plugin;
