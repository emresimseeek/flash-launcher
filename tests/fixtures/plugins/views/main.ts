import type { AttachmentRef, FieldValue, Page, Plugin, QueryAnswer, Row } from "#flash";

// Minimal 1x1 PNG bytes written into the plugin's own data folder at start.
const PIXEL_PNG = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
  0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
  0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
  0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
  0x44, 0xae, 0x42, 0x60, 0x82,
]);

const CONTACTS = [
  { title: "Ada Lovelace", value: { name: "Ada Lovelace", address: "ada@example.com" } },
  { title: "Grace Hopper", value: { name: "Grace Hopper", address: "grace@example.com" } },
  { title: "Alan Turing", value: { name: "Alan Turing", address: "alan@example.com" } },
];

function detailPage(name: string): Page {
  return {
    kind: "detail",
    id: `detail-${name}`,
    title: name,
    metadata: [
      { label: "Kind", text: "Example" },
      { label: "Docs", text: "flash.app", url: "https://example.com" },
    ],
    markdown: `# ${name}\n\nThis is a **Markdown** detail page with \`inline code\` and a [link](https://example.com).\n\n- [x] Ready\n- [ ] Next\n`,
  };
}

function itemFormPage(): Page {
  return {
    kind: "form",
    id: "new-item",
    title: "New Item",
    submitTitle: "Save",
    fields: [
      { kind: "text", id: "title", title: "Title", required: true, placeholder: "Item title" },
      { kind: "textArea", id: "notes", title: "Notes", placeholder: "Multi-line description" },
      { kind: "number", id: "count", title: "Count", default: 1 },
      { kind: "toggle", id: "pinned", title: "Pinned", label: "Keep on top", default: false },
      {
        kind: "choice",
        id: "priority",
        title: "Priority",
        required: true,
        choices: [
          { value: "low", title: "Low" },
          { value: "high", title: "High" },
        ],
        default: "low",
      },
      {
        kind: "tags",
        id: "labels",
        title: "Labels",
        choices: [
          { value: "bug", title: "Bug" },
          { value: "docs", title: "Docs" },
        ],
      },
      { kind: "date", id: "due", title: "Due" },
      { kind: "password", id: "token", title: "Secret Token", placeholder: "Optional secret" },
      {
        kind: "filePicker",
        id: "source",
        title: "Reference File",
        canChooseFiles: true,
        canChooseDirectories: false,
      },
      { kind: "description", id: "hint", text: "Press Cmd+Enter to save." },
    ],
  };
}

function composeFormPage(): Page {
  return {
    kind: "form",
    id: "compose",
    title: "Compose Mail",
    submitTitle: "Send",
    fields: [
      { kind: "recipients", id: "to", title: "To", required: true, suggest: true },
      { kind: "text", id: "subject", title: "Subject", required: true },
      { kind: "textArea", id: "body", title: "Message" },
      { kind: "attachments", id: "files", title: "Attachments" },
    ],
  };
}

function readingPage(): Page {
  return {
    kind: "reading",
    id: "mail-1",
    title: "Quarterly Update",
    headers: [
      { label: "From", text: "Ada Lovelace <ada@example.com>" },
      { label: "To", text: "Grace Hopper <grace@example.com>" },
      { label: "Subject", text: "Quarterly Update" },
    ],
    images: { badge: "tile-1.png" },
    attachments: [{ name: "notes.txt", path: "notes.txt", sizeBytes: 18 }],
    html: `<p>Hello team, see the <a href="https://example.com">summary</a>.</p><img src="https://tracker.example/pixel.gif" alt="logo"><img src="cid:badge" alt="badge">`,
  };
}

function hexOf(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export default {
  async start(_settings, ctx) {
    for (let i = 1; i <= 12; i++) {
      await ctx.files.write(`tile-${i}.png`, PIXEL_PNG);
    }
    await ctx.files.write("notes.txt", "Flash reading view");
  },

  query(text, ctx): QueryAnswer {
    const q = text.trim().toLowerCase();
    if (ctx.command === "agenda" || q.startsWith("agenda")) {
      const now = new Date();
      const today = now.toISOString().slice(0, 10);
      const tmrw = new Date(now.getTime() + 86_400_000).toISOString().slice(0, 10);
      const rows: Row[] = [
        {
          id: "ev-all-day",
          title: "Release Day",
          start: today,
          allDay: true,
          badges: [{ text: "All Day", tone: "accent" }],
          actions: [{ kind: "push", title: "Show Details", view: detailPage("Release Day") }],
        },
        {
          id: "ev-standup",
          title: "Morning Standup",
          start: `${today}T09:00:00Z`,
          end: `${today}T09:30:00Z`,
          badges: [{ text: "Team", tone: "success" }],
          actions: [{ kind: "push", title: "Show Details", view: detailPage("Morning Standup") }],
        },
        {
          id: "ev-review",
          title: "Design Review",
          start: `${tmrw}T14:00:00Z`,
          end: `${tmrw}T15:00:00Z`,
          badges: [{ text: "Design", tone: "purple" }],
          actions: [{ kind: "push", title: "Show Details", view: detailPage("Design Review") }],
        },
      ];
      return { rows, layout: { kind: "agenda" } };
    }

    if (ctx.command === "grid" || q.startsWith("grid")) {
      const rows: Row[] = [];
      for (let i = 1; i <= 12; i++) {
        rows.push({
          id: `tile-${i}`,
          title: `Tile ${i}`,
          image: `tile-${i}.png`,
          actions: [{ kind: "push", title: "Show Details", view: detailPage(`Tile ${i}`) }],
        });
      }
      return { rows, layout: { kind: "grid", columns: 5, aspect: "1", fit: "contain" } };
    }

    const demoRows: Row[] = [
      {
        id: "open-detail",
        title: "Show Details",
        subtitle: "Open Markdown detail page",
        section: "Pages",
        icon: "doc",
        badges: [{ text: "Markdown", tone: "accent" }],
        detail: {
          markdown: "# Overview\n\nLive split-view preview for **Detail** pages.",
          metadata: [{ label: "Surface", text: "Page::Detail" }],
        },
        actions: [{ kind: "push", title: "Open Detail", view: detailPage("Overview") }],
      },
      {
        id: "open-form",
        title: "New Item",
        subtitle: "Open form with all field kinds",
        section: "Pages",
        icon: "edit",
        badges: [{ text: "Form", tone: "success" }],
        detail: {
          markdown: "# Form Fields\n\nIncludes text, toggle, choice, tags, date, password, and file picker.",
          metadata: [{ label: "Surface", text: "Page::Form" }],
        },
        actions: [{ kind: "push", title: "Open Form", view: itemFormPage() }],
      },
      {
        id: "open-compose",
        title: "Compose Mail",
        subtitle: "Open compose form with recipients and attachments",
        section: "Pages",
        icon: "mail",
        badges: [{ text: "Compose", tone: "purple" }],
        actions: [{ kind: "push", title: "Compose", view: composeFormPage() }],
      },
      {
        id: "open-reading",
        title: "Read Mail",
        subtitle: "Open safe HTML reading page",
        section: "Pages",
        icon: "file",
        badges: [{ text: "Reading", tone: "neutral" }],
        actions: [{ kind: "push", title: "Read", view: readingPage() }],
      },
    ];

    return {
      rows: demoRows,
      layout: { kind: "list", splitView: true },
      emptyView: {
        title: "No demo view found",
        description: "Type grid or agenda, or clear the query to see all pages.",
        icon: "search",
      },
    };
  },

  async submit(page, values: Record<string, FieldValue>, ctx) {
    if (page.id === "compose") {
      const files = (values.files as AttachmentRef[] | undefined) ?? [];
      if (files.length > 0) {
        const first = files[0]!;
        const head = await ctx.files.read(first.ref, {
          offset: 0,
          length: Math.min(16, first.sizeBytes),
        });
        const tailOff = Math.max(0, first.sizeBytes - 16);
        const tail = await ctx.files.read(first.ref, {
          offset: tailOff,
          length: first.sizeBytes - tailOff,
        });
        return {
          then: { kind: "pop" },
          message: `Sent ${first.sizeBytes} ${hexOf(head)} ${hexOf(tail)}`,
        };
      }
      return { then: { kind: "pop" }, message: "Sent" };
    }
    return { then: { kind: "pop" }, message: "Saved" };
  },

  suggest(_page, _field, text) {
    const q = text.trim().toLowerCase();
    return CONTACTS.filter(
      (c) => c.title.toLowerCase().includes(q) || c.value.address.toLowerCase().includes(q),
    );
  },
} satisfies Plugin;
