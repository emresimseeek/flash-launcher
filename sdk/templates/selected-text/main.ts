import type { Plugin, Row } from "#flash";

export default {
  query(text, ctx) {
    const source = text.trim() || ctx.input?.text || "";
    if (!source) {
      return [
        {
          id: "empty",
          title: "Select text or type to transform",
          subtitle: "Uses selected text or newest clipboard text when opened empty",
          actions: [],
        },
      ];
    }
    const upper = source.toUpperCase();
    const lower = source.toLowerCase();
    const rows: Row[] = [
      {
        id: "upper",
        title: upper,
        subtitle: "UPPERCASE",
        actions:
          ctx.input?.editable === false
            ? [{ kind: "copyText", title: "Copy Result", text: upper }]
            : [
                { kind: "pasteText", title: "Paste Result", text: upper },
                { kind: "copyText", title: "Copy Result", text: upper },
              ],
      },
      {
        id: "lower",
        title: lower,
        subtitle: "lowercase",
        actions:
          ctx.input?.editable === false
            ? [{ kind: "copyText", title: "Copy Result", text: lower }]
            : [
                { kind: "pasteText", title: "Paste Result", text: lower },
                { kind: "copyText", title: "Copy Result", text: lower },
              ],
      },
    ];
    return rows;
  },
} satisfies Plugin;
