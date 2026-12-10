// The example plugin: new UUIDs and ULID-style ids, offline and without dependencies. It shows a
// query, split-view detail, semantic badges, `commands[]` (`noView` + HUD), and a refresh action.
import type { BadgeTone, Plugin, QueryAnswer, Row } from "#flash";

// Crockford's base32, the ULID alphabet.
const ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";

// A ULID-style id: 48 bits of milliseconds, then 80 random bits, 26 characters.
function ulidLike(now: number = Date.now()): string {
  let time = "";
  let ms = now;
  for (let i = 0; i < 10; i++) {
    time = ALPHABET[ms % 32] + time;
    ms = Math.floor(ms / 32);
  }
  const random = crypto.getRandomValues(new Uint8Array(16));
  let rest = "";
  for (const byte of random) {
    rest += ALPHABET[byte % 32];
  }
  return time + rest;
}

// The values stay until "Generate another", so a row's actions copy what the row shows.
let current = { uuid: crypto.randomUUID(), ulid: ulidLike() };

function row(
  id: string,
  title: string,
  value: string,
  badge: { text: string; tone: BadgeTone },
  spec: string,
): Row {
  return {
    id,
    title,
    subtitle: value,
    section: "Identifiers",
    icon: "key",
    badges: [badge],
    detail: {
      markdown: `## ${title}\n\n\`\`\`text\n${value}\n\`\`\`\n\n${spec}`,
      metadata: [
        { label: "Format", text: badge.text },
        { label: "Length", text: `${value.length} chars` },
      ],
    },
    actions: [
      { kind: "copyText", title: "Copy", text: value, icon: "copy" },
      { kind: "pasteText", title: "Paste", text: value },
      {
        kind: "run",
        title: "Generate another",
        id: "regenerate",
        icon: "refresh",
        shortcut: "cmd+r",
      },
    ],
  };
}

export default {
  query(text): QueryAnswer {
    const all = [
      row(
        "uuid",
        "New UUID",
        current.uuid,
        { text: "UUID v4", tone: "accent" },
        "RFC 9562 random 128-bit universally unique identifier.",
      ),
      row(
        "ulid",
        "New ULID-style id",
        current.ulid,
        { text: "ULID", tone: "purple" },
        "Lexicographically sortable 26-character Crockford Base32 identifier.",
      ),
    ];
    const wanted = text.trim().toLowerCase();
    const rows = wanted === "" ? all : all.filter((r) => r.title.toLowerCase().includes(wanted));
    return {
      rows,
      layout: { kind: "list", splitView: true },
      emptyView: {
        title: "No matching identifier",
        description: "Type uuid or ulid, or clear the query to generate both.",
        icon: "key",
      },
    };
  },
  action(_row, act, ctx) {
    if (act.id === "regenerate") {
      current = { uuid: crypto.randomUUID(), ulid: ulidLike() };
      ctx.toast?.({ id: "uuid-regen", style: "success", title: "Generated fresh IDs" });
      return { refresh: true };
    }
  },
  commands: {
    "copy-uuid"(_args, ctx) {
      const value = crypto.randomUUID();
      current = { ...current, uuid: value };
      ctx.hud?.("UUID Copied", "check");
      return { then: { kind: "copyText", text: value }, hud: "UUID Copied" };
    },
    "copy-ulid"(_args, ctx) {
      const value = ulidLike();
      current = { ...current, ulid: value };
      ctx.hud?.("ULID Copied", "check");
      return { then: { kind: "copyText", text: value }, hud: "ULID Copied" };
    },
  },
} satisfies Plugin;
