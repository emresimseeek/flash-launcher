import assert from "node:assert/strict";
import { test } from "node:test";

import { encodeLatin1 } from "../src/bytes.ts";
import { MAX_CMAP_BYTES, MAX_CMAP_ENTRIES, parseToUnicodeCMap } from "../src/pdf-cmap.ts";
import { extractPdfText } from "../src/pdf-ops.ts";
import { assemblePdf, streamBody } from "./pdf-fixtures.mts";

function cmap(codespace: string, mappings: string): string {
  return [
    "/CIDInit /ProcSet findresource begin",
    "12 dict begin",
    "begincmap",
    "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def",
    "/CMapName /Adobe-Identity-UCS def",
    "/CMapType 2 def",
    "1 begincodespacerange",
    codespace,
    "endcodespacerange",
    mappings,
    "endcmap",
    "CMapName currentdict /CMap defineresource pop",
    "end",
    "end",
  ].join("\n");
}

// Identity-H codes as a Type0 font shows them: two bytes per glyph.
const TYPE0_CMAP = cmap(
  "<0000> <FFFF>",
  [
    "2 beginbfchar",
    "<0005> <0048>",
    "<0010> <D83DDE00>",
    "endbfchar",
    "2 beginbfrange",
    "<0020> <0022> <0041>",
    "<0030> <0032> [<0066> <00660069> <0078>]",
    "endbfrange",
  ].join("\n"),
);

const TYPE0_FONT =
  "<< /Type /Font /Subtype /Type0 /BaseFont /Test /Encoding /Identity-H /DescendantFonts [<< /Type /Font " +
  "/Subtype /CIDFontType2 /BaseFont /Test /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> " +
  "/CIDToGIDMap /Identity >>] /ToUnicode 6 0 R >>";

/** A one-page PDF whose page shows `content` with font /T0 = `font`, where object 6 holds `toUnicode`. */
function pdfWithFont(font: string, toUnicode: string | Uint8Array, content: string, inherited = false): Uint8Array {
  const resources = "/Resources << /Font << /T0 4 0 R >> >>";
  return assemblePdf(
    [
      "<< /Type /Catalog /Pages 2 0 R >>",
      `<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792]${inherited ? ` ${resources}` : ""} >>`,
      `<< /Type /Page /Parent 2 0 R /Contents 5 0 R${inherited ? "" : ` ${resources}`} >>`,
      font,
      streamBody(content),
      streamBody(toUnicode),
    ],
    "/Root 1 0 R",
  );
}

function pageText(bytes: Uint8Array): string {
  return extractPdfText(bytes).text.replace(/^--- Page 1 ---\n/, "");
}

test("a ToUnicode bfchar maps a two-byte code", () => {
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "BT /T0 12 Tf 72 700 Td <0005> Tj ET")), "H");
});

test("a ToUnicode bfrange with a start string increments the last byte", () => {
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "BT /T0 12 Tf 72 700 Td <002000210022> Tj ET")), "ABC");
});

test("a ToUnicode bfrange with an array maps each code to its own string", () => {
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "BT /T0 12 Tf 72 700 Td <003000310032> Tj ET")), "ffix");
});

test("a ToUnicode surrogate pair destination decodes to one character", () => {
  const text = pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "BT /T0 12 Tf 72 700 Td <0010> Tj ET"));
  assert.equal(text, "\u{1F600}");
  assert.equal([...text].length, 1);
});

test("ToUnicode text inside a TJ array keeps its word gaps", () => {
  const content = "BT /T0 12 Tf 72 700 Td [<00050020> -250 <00210022>] TJ ET";
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, content)), "HA BC");
});

test("a font set before BT applies to the text object", () => {
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "/T0 12 Tf BT 72 700 Td <0005> Tj ET")), "H");
});

test("a font inherited from the page tree is resolved", () => {
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, TYPE0_CMAP, "BT /T0 12 Tf 72 700 Td <0005> Tj ET", true)), "H");
});

test("a one-byte codespace decodes simple-font codes", () => {
  const font = "<< /Type /Font /Subtype /TrueType /BaseFont /Subset /ToUnicode 6 0 R >>";
  const toUnicode = cmap("<00> <FF>", "1 beginbfrange\n<01> <03> <0063>\nendbfrange");
  assert.equal(pageText(pdfWithFont(font, toUnicode, "BT /T0 12 Tf 72 700 Td <010203> Tj ET")), "cde");
});

test("a font without ToUnicode still extracts literal text", () => {
  const font = "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>";
  assert.equal(pageText(pdfWithFont(font, "unused", "BT /T0 12 Tf 72 700 Td (Plain words) Tj ET")), "Plain words");
});

test("an oversized ToUnicode CMap is ignored", () => {
  const padded = `${TYPE0_CMAP}\n%${"x".repeat(MAX_CMAP_BYTES)}\n`;
  assert.equal(parseToUnicodeCMap(encodeLatin1(padded)), undefined);
  // The font then reads like one without a map: the raw code bytes, not the mapped letter.
  assert.equal(pageText(pdfWithFont(TYPE0_FONT, padded, "BT /T0 12 Tf 72 700 Td <4142> Tj ET")), "AB");
});

test("a CMap with more entries than the cap is refused", () => {
  const lines: string[] = ["beginbfchar"];
  for (let code = 0; code <= MAX_CMAP_ENTRIES; code += 1) {
    lines.push(`<${(code & 0xffff).toString(16).padStart(4, "0")}> <41>`);
  }
  lines.push("endbfchar");
  const text = cmap("<0000> <FFFF>", lines.join("\n"));
  assert.ok(text.length <= MAX_CMAP_BYTES);
  assert.equal(parseToUnicodeCMap(encodeLatin1(text)), undefined);
});

test("a bfrange wider than the span cap is skipped", () => {
  const text = cmap(
    "<00000000> <FFFFFFFF>",
    "2 beginbfrange\n<00000000> <FFFFFFFF> <0041>\n<00000001> <00000002> <0061>\nendbfrange",
  );
  const map = parseToUnicodeCMap(encodeLatin1(text));
  assert.ok(map !== undefined);
  assert.equal(map.decode(Uint8Array.from([0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 9])), "ab");
});
