import type { Plugin, Row } from "#flash";

const ITEMS: readonly { id: string; title: string; subtitle: string; url: string }[] = [
  {
    id: "docs",
    title: "Flash Plugin Docs",
    subtitle: "Learn how to build Flash plugins",
    url: "https://example.com/flash-docs",
  },
  {
    id: "hello",
    title: "Hello from {{name}}",
    subtitle: "Press Enter to copy this greeting",
    url: "https://example.com",
  },
];

export default {
  query(text) {
    const q = text.trim().toLowerCase();
    const rows: Row[] = [];
    for (const item of ITEMS) {
      if (q && !item.title.toLowerCase().includes(q) && !item.subtitle.toLowerCase().includes(q)) {
        continue;
      }
      rows.push({
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        actions: [
          { kind: "copyText", title: "Copy Title", text: item.title },
          { kind: "openUrl", title: "Open Link", url: item.url },
        ],
      });
    }
    return rows;
  },
} satisfies Plugin;
