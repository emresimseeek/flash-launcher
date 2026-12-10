import type { Page, Plugin } from "#flash";

function noteForm(): Page {
  return {
    kind: "form",
    id: "create-note",
    title: "New Note",
    submitTitle: "Save Note",
    fields: [
      { kind: "text", id: "title", title: "Title", required: true, placeholder: "Note title" },
      { kind: "textArea", id: "body", title: "Body", placeholder: "Write your note..." },
    ],
  };
}

export default {
  query() {
    return [
      {
        id: "open-form",
        title: "Create a Note",
        subtitle: "Open the form and submit to copy the formatted note",
        actions: [{ kind: "push", title: "Open Form", view: noteForm() }],
      },
    ];
  },

  submit(_page, values) {
    const title = typeof values["title"] === "string" ? values["title"].trim() : "";
    const body = typeof values["body"] === "string" ? values["body"].trim() : "";
    if (!title) {
      return { errors: { title: "Title is required." } };
    }
    const text = body ? `${title}\n\n${body}` : title;
    return {
      then: { kind: "copyText", text },
      message: "Copied note to clipboard",
    };
  },
} satisfies Plugin;
