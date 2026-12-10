import type { MenuBarResult, Plugin } from "#flash";

let count = 1;

export default {
  query() {
    return [
      {
        id: "status",
        title: `Status count: ${count}`,
        subtitle: "Enable Show in Menu Bar from Cmd+K to see it in the menu bar",
        actions: [{ kind: "copyText", title: "Copy Count", text: String(count) }],
      },
    ];
  },

  menuBar(): MenuBarResult {
    return {
      title: String(count),
      tooltip: `{{name}}: ${count}`,
      items: [
        { kind: "section", title: "Status" },
        {
          kind: "item",
          title: `Current count: ${count}`,
          action: { kind: "copyText", text: String(count) },
        },
        {
          kind: "item",
          title: "Increment Count",
          action: { kind: "run", id: "increment" },
        },
      ],
    };
  },

  menuAction(act) {
    if (act.id === "increment") {
      count += 1;
      return { refresh: true };
    }
  },
} satisfies Plugin;
