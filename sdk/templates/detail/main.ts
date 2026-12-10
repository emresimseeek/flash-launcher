import type { Page, Plugin, Row } from "#flash";

const NOTES: readonly { id: string; title: string; summary: string; body: string }[] = [
  {
    id: "welcome",
    title: "Welcome to {{name}}",
    summary: "Press Enter to open the detail view",
    body: "# Welcome\n\nEdit `main.ts` and save to see **hot reload** update this view.\n",
  },
];

function detailPage(item: (typeof NOTES)[number]): Page {
  return {
    kind: "detail",
    id: `detail-${item.id}`,
    title: item.title,
    metadata: [{ label: "Template", text: "Detail" }],
    markdown: item.body,
  };
}

export default {
  query(text) {
    const q = text.trim().toLowerCase();
    const rows: Row[] = [];
    for (const item of NOTES) {
      if (q && !item.title.toLowerCase().includes(q)) {
        continue;
      }
      rows.push({
        id: item.id,
        title: item.title,
        subtitle: item.summary,
        actions: [
          { kind: "push", title: "Open Detail", view: detailPage(item) },
          { kind: "copyText", title: "Copy Markdown", text: item.body },
        ],
      });
    }
    return rows;
  },
} satisfies Plugin;
