import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { fakeContext } from "#flash/testing";

import plugin from "../main.ts";
import {
  formatCodePoint,
  formatHtmlEntity,
  formatJsEscape,
  parseCodePointQuery,
  searchSymbols,
  SYMBOLS,
} from "../src/catalog.ts";

const MANIFEST_PATH = fileURLToPath(new URL("../plugin.json", import.meta.url));

test("manifest declares selection input and zero network permissions", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, "utf8")) as {
    api: string;
    keyword: string;
    permissions?: { input?: string[]; network?: string[] };
  };
  assert.equal(manifest.api, "1.0");
  assert.equal(manifest.keyword, "sym");
  assert.deepEqual(manifest.permissions?.input, ["selection"]);
  assert.equal(manifest.permissions?.network, undefined);
});

test("symbol catalogue covers 150+ unique symbols across categories", () => {
  assert.ok(SYMBOLS.length >= 150, `expected >= 150 symbols, got ${SYMBOLS.length}`);
  const ids = new Set(SYMBOLS.map((s) => s.id));
  assert.equal(ids.size, SYMBOLS.length, "symbol IDs must be unique");
});

test("searchSymbols matches shortcuts, names, categories, literal chars, and U+XXXX", () => {
  const arrow = searchSymbols("->");
  assert.equal(arrow[0]?.char, "\u2192");

  const cmd = searchSymbols("cmd");
  assert.equal(cmd[0]?.char, "\u2318");

  const math = searchSymbols("math");
  assert.ok(math.length >= 10);
  assert.ok(math.every((s) => s.category === "Math"));

  const byCode = searchSymbols("U+20AC");
  assert.equal(byCode[0]?.char, "\u20AC");

  const customCp = parseCodePointQuery("U+1F680");
  assert.equal(customCp, 0x1f680);
  const rocket = searchSymbols("U+1F680");
  assert.equal(rocket[0]?.char, "\u{1F680}");
  assert.equal(formatCodePoint(0x1f680), "U+1F680");
  assert.equal(formatJsEscape(0x1f680), "\\u{1F680}");
  assert.equal(formatJsEscape(0x2192), "\\u2192");
  assert.equal(formatHtmlEntity(arrow[0]!), "&rarr;");
});

test("plugin adapts Enter action to editable vs read-only selection", async () => {
  const editableAns = await plugin.query("em dash", fakeContext());
  const editableRows = Array.isArray(editableAns) ? editableAns : editableAns.rows;
  assert.equal(editableRows[0]?.id, "punc-mdash");
  assert.equal(editableRows[0]?.actions?.[0]?.kind, "pasteText");
  assert.equal(editableRows[0]?.actions?.[1]?.kind, "copyText");
  assert.equal(editableRows[0]?.actions?.[2]?.kind, "copyText");
  assert.equal(editableRows[0]?.actions?.[3]?.kind, "copyText");

  const readOnlyAns = await plugin.query(
    "em dash",
    fakeContext({ input: { source: "selection", text: "ignored", editable: false } }),
  );
  const readOnlyRows = Array.isArray(readOnlyAns) ? readOnlyAns : readOnlyAns.rows;
  assert.equal(readOnlyRows[0]?.actions?.[0]?.kind, "copyText");
  assert.equal(readOnlyRows[0]?.actions?.[1]?.kind, "pasteText");
});

test("prefixed 2-hex codepoints match catalog and plain hex words do not synthesize scalars", () => {
  assert.equal(parseCodePointQuery("U+A9"), 0x00a9);
  assert.equal(parseCodePointQuery("0xA9"), 0x00a9);
  assert.equal(parseCodePointQuery("U+B0"), 0x00b0);
  assert.equal(searchSymbols("U+A9")[0]?.char, "\u00A9");
  assert.equal(searchSymbols("0xA9")[0]?.char, "\u00A9");
  assert.equal(searchSymbols("U+B0")[0]?.char, "\u00B0");
  assert.equal(searchSymbols("U+41")[0]?.char, "A");

  for (const word of ["face", "cafe", "fade", "bead"]) {
    assert.deepEqual(searchSymbols(word), [], `expected no synthetic scalar for "${word}"`);
  }
});
