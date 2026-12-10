import type { Plugin, QueryAnswer, Row } from "#flash";

const ITEMS: readonly { id: string; title: string; subtitle: string; value: string }[] = [
  { id: "sunrise", title: "Sunrise", subtitle: "#F97316", value: "#F97316" },
  { id: "ocean", title: "Ocean", subtitle: "#0EA5E9", value: "#0EA5E9" },
  { id: "forest", title: "Forest", subtitle: "#22C55E", value: "#22C55E" },
  { id: "plum", title: "Plum", subtitle: "#A855F7", value: "#A855F7" },
];

export default {
  query(text): QueryAnswer {
    const q = text.trim().toLowerCase();
    const rows: Row[] = [];
    for (const item of ITEMS) {
      if (q && !item.title.toLowerCase().includes(q) && !item.value.toLowerCase().includes(q)) {
        continue;
      }
      rows.push({
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        actions: [{ kind: "copyText", title: "Copy Value", text: item.value }],
      });
    }
    return {
      rows,
      layout: { kind: "grid", columns: 4 },
    };
  },
} satisfies Plugin;
