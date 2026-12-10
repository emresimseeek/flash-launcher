import assert from "node:assert/strict";
import { test } from "node:test";

import { decodeLatin1, encodeLatin1 } from "../src/bytes.ts";
import {
  buildMinimalPdf,
  dictGet,
  extractTextOperators,
  PdfDocument,
  type PdfDict,
  type PdfValue,
} from "../src/pdf-codec.ts";
import { mergePdfs, rotatePdf, splitPdfRange, updatePdfMetadata } from "../src/pdf-ops.ts";
import { checkStampText, stampPdf, StampTextError } from "../src/pdf-stamp.ts";
import { buildStructuredPdf, lastStartxref } from "./pdf-fixtures.mts";

function asDict(val: PdfValue | undefined): PdfDict {
  assert.ok(val !== undefined && val !== null && typeof val === "object" && val.kind === "dict", "expected a dictionary");
  return val;
}

function refNumber(val: PdfValue | undefined): number {
  assert.ok(val !== undefined && val !== null && typeof val === "object" && val.kind === "ref", "expected a reference");
  return val.obj;
}

function catalogOf(doc: PdfDocument): PdfDict {
  return asDict(doc.resolve(dictGet(doc.trailer, "Root")));
}

function startsWith(bytes: Uint8Array, prefix: Uint8Array): boolean {
  if (bytes.length < prefix.length) return false;
  for (let i = 0; i < prefix.length; i += 1) if (bytes[i] !== prefix[i]) return false;
  return true;
}

function countObjectsOfType(doc: PdfDocument, type: string): number {
  const size = dictGet(doc.trailer, "Size");
  assert.equal(typeof size, "number");
  let count = 0;
  for (let objNum = 1; objNum < (size as number); objNum += 1) {
    const val = doc.getObject(objNum);
    if (val === undefined || val === null || typeof val !== "object" || val.kind !== "dict") continue;
    const typeVal = dictGet(val, "Type");
    if (typeVal !== undefined && typeVal !== null && typeof typeVal === "object" && typeVal.kind === "name" && typeVal.value === type) {
      count += 1;
    }
  }
  return count;
}

function assertCatalogKept(bytes: Uint8Array): void {
  const catalog = catalogOf(PdfDocument.parse(bytes));
  for (const key of ["Outlines", "AcroForm", "PageLabels", "PageMode"]) {
    assert.notEqual(dictGet(catalog, key), undefined, `catalog keeps /${key}`);
  }
}

/** A copy of `bytes` whose startxref keyword is broken, so the parser has to repair it by scanning. */
function breakStartxref(bytes: Uint8Array): Uint8Array {
  return encodeLatin1(decodeLatin1(bytes).replace(/startxref/g, "startxrex"));
}

const EDITS: ReadonlyArray<readonly [string, (bytes: Uint8Array) => Uint8Array]> = [
  ["rotate", (bytes) => rotatePdf(bytes, 90, "2").bytes],
  ["stamp", (bytes) => stampPdf(bytes, "DRAFT").bytes],
  ["metadata", (bytes) => updatePdfMetadata(bytes, { title: "Renamed" }).bytes],
];

for (const [name, edit] of EDITS) {
  test(`${name} output starts with the original bytes unchanged`, () => {
    const source = buildStructuredPdf();
    const edited = edit(source);
    assert.ok(edited.length > source.length);
    assert.ok(startsWith(edited, source));
  });

  test(`${name} output chains its cross-references to the original startxref`, () => {
    const source = buildStructuredPdf();
    const doc = PdfDocument.parse(edit(source));
    assert.equal(dictGet(doc.trailer, "Prev"), lastStartxref(source));
    assert.equal(doc.getPages().length, 3);
  });

  test(`${name} output keeps every catalog entry`, () => {
    assertCatalogKept(edit(buildStructuredPdf()));
  });

  test(`${name} of an xref-stream file appends a cross-reference stream`, () => {
    const source = buildStructuredPdf({ xrefStream: true });
    const edited = edit(source);
    assert.ok(startsWith(edited, source));
    const doc = PdfDocument.parse(edited);
    assert.equal(doc.lastXrefIsStream, true);
    assert.equal(doc.xrefReliable, true);
    assert.equal(dictGet(doc.trailer, "Prev"), lastStartxref(source));
    assert.equal(doc.getPages().length, 3);
    assertCatalogKept(edited);
  });
}

test("incremental rotate sets /Rotate on the selected page only", () => {
  const pages = PdfDocument.parse(rotatePdf(buildStructuredPdf(), 90, "2").bytes).getPages();
  assert.deepEqual(
    pages.map((p) => p.rotate),
    [0, 90, 0],
  );
});

test("incremental rotate keeps the page objects' numbers", () => {
  const source = PdfDocument.parse(buildStructuredPdf());
  const rotated = PdfDocument.parse(rotatePdf(buildStructuredPdf(), 90).bytes);
  assert.deepEqual(
    rotated.getPages().map((p) => p.objNum),
    source.getPages().map((p) => p.objNum),
  );
});

test("incremental update carries the trailer /ID", () => {
  const doc = PdfDocument.parse(rotatePdf(buildStructuredPdf(), 90).bytes);
  const id = dictGet(doc.trailer, "ID");
  assert.ok(id !== undefined && id !== null && typeof id === "object" && id.kind === "array");
  assert.equal(id.items.length, 2);
});

test("metadata update keeps Info keys it does not manage", () => {
  const edited = updatePdfMetadata(buildStructuredPdf(), { author: "Grace" }).bytes;
  const doc = PdfDocument.parse(edited);
  const info = asDict(doc.resolve(dictGet(doc.trailer, "Info")));
  assert.notEqual(dictGet(info, "CreationDate"), undefined);
  assert.notEqual(dictGet(info, "Flavor"), undefined);
  assert.equal(doc.getMetadata().title, "Structured");
  assert.equal(doc.getMetadata().author, "Grace");
  assert.equal(doc.getMetadata().producer, "Flash PDF Tools");
});

test("metadata update replaces the existing Info object in place", () => {
  const source = PdfDocument.parse(buildStructuredPdf());
  const edited = PdfDocument.parse(updatePdfMetadata(buildStructuredPdf(), { title: "New" }).bytes);
  assert.equal(refNumber(dictGet(edited.trailer, "Info")), refNumber(dictGet(source.trailer, "Info")));
});

test("metadata update creates an Info dictionary when the file has none", () => {
  const source = buildStructuredPdf({ withInfo: false });
  const edited = updatePdfMetadata(source, { title: "Fresh" }).bytes;
  assert.ok(startsWith(edited, source));
  assert.equal(PdfDocument.parse(edited).getMetadata().title, "Fresh");
});

test("an edit of a repaired file falls back to a full rewrite", () => {
  const repaired = breakStartxref(buildStructuredPdf());
  assert.equal(PdfDocument.parse(repaired).xrefReliable, false);
  const rotated = rotatePdf(repaired, 90, "1").bytes;
  assert.ok(!startsWith(rotated, repaired));
  const doc = PdfDocument.parse(rotated);
  assert.equal(doc.xrefReliable, true);
  assert.equal(doc.getPages()[0]?.rotate, 90);
  assertCatalogKept(rotated);
});

test("a hybrid file's compressed objects are found through /XRefStm", () => {
  // Object 3 lives in an object stream that only the /XRefStm cross-reference stream lists; the classic
  // table marks it free, as pre-1.5 readers must see it.
  const head = "%PDF-1.5\n";
  const obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Lang 3 0 R >>\nendobj\n";
  const obj2 = "2 0 obj\n<< /Type /Pages /Count 0 /Kids [] >>\nendobj\n";
  const packed = "3 0 (en-GB)";
  const obj4 = `4 0 obj\n<< /Type /ObjStm /N 1 /First 4 /Length ${packed.length} >>\nstream\n${packed}\nendstream\nendobj\n`;
  const off1 = head.length;
  const off2 = off1 + obj1.length;
  const off4 = off2 + obj2.length;
  const xrefStmOff = off4 + obj4.length;
  const entries = [2, 4, 0];
  const data = String.fromCharCode(...entries);
  const obj5 = `5 0 obj\n<< /Type /XRef /Size 6 /Index [3 1] /W [1 1 1] /Length ${data.length} >>\nstream\n${data}\nendstream\nendobj\n`;
  const xrefOff = xrefStmOff + obj5.length;
  const pad = (n: number): string => String(n).padStart(10, "0");
  const table =
    `xref\n0 6\n0000000000 65535 f \n${pad(off1)} 00000 n \n${pad(off2)} 00000 n \n0000000000 65535 f \n` +
    `${pad(off4)} 00000 n \n${pad(xrefStmOff)} 00000 n \n` +
    `trailer\n<< /Size 6 /Root 1 0 R /XRefStm ${xrefStmOff} >>\nstartxref\n${xrefOff}\n%%EOF\n`;
  const doc = PdfDocument.parse(encodeLatin1(head + obj1 + obj2 + obj4 + obj5 + table));
  const lang = doc.resolve(dictGet(catalogOf(doc), "Lang"));
  assert.ok(lang !== undefined && lang !== null && typeof lang === "object" && lang.kind === "string");
  assert.equal(decodeLatin1(lang.bytes), "en-GB");
});

test("split of all pages keeps the catalog entries", () => {
  assertCatalogKept(splitPdfRange(buildStructuredPdf(), "all").bytes);
});

test("reorder keeps outline items pointing at their parent", () => {
  const doc = PdfDocument.parse(splitPdfRange(buildStructuredPdf(), "3, 2, 1").bytes);
  const outlinesNum = refNumber(dictGet(catalogOf(doc), "Outlines"));
  const outlines = asDict(doc.getObject(outlinesNum));
  for (const key of ["First", "Last"]) {
    const item = asDict(doc.resolve(dictGet(outlines, key)));
    assert.equal(refNumber(dictGet(item, "Parent")), outlinesNum);
  }
});

test("reorder keeps the form field hierarchy", () => {
  const doc = PdfDocument.parse(splitPdfRange(buildStructuredPdf(), "3, 2, 1").bytes);
  const acroForm = asDict(doc.resolve(dictGet(catalogOf(doc), "AcroForm")));
  const fields = doc.resolve(dictGet(acroForm, "Fields"));
  assert.ok(fields !== undefined && fields !== null && typeof fields === "object" && fields.kind === "array");
  const parentNum = refNumber(fields.items[0]);
  const parent = asDict(doc.getObject(parentNum));
  const kids = dictGet(parent, "Kids");
  assert.ok(kids !== undefined && kids !== null && typeof kids === "object" && kids.kind === "array");
  const widget = asDict(doc.resolve(kids.items[0]));
  assert.equal(refNumber(dictGet(widget, "Parent")), parentNum);
  // The widget's page is now the third page of the output.
  assert.equal(refNumber(dictGet(widget, "P")), doc.getPages()[2]!.objNum);
});

test("deleting a page turns references to it into null", () => {
  const doc = PdfDocument.parse(splitPdfRange(buildStructuredPdf(), "1, 3").bytes);
  const outlines = asDict(doc.resolve(dictGet(catalogOf(doc), "Outlines")));
  const second = asDict(doc.resolve(dictGet(outlines, "Last")));
  const dest = dictGet(second, "Dest");
  assert.ok(dest !== undefined && dest !== null && typeof dest === "object" && dest.kind === "array");
  assert.equal(dest.items[0], null);
  const first = asDict(doc.resolve(dictGet(outlines, "First")));
  const firstDest = dictGet(first, "Dest");
  assert.ok(firstDest !== undefined && firstDest !== null && typeof firstDest === "object" && firstDest.kind === "array");
  assert.equal(refNumber(firstDest.items[0]), doc.getPages()[0]!.objNum);
});

test("deleting a page leaves exactly one page object per output page", () => {
  const doc = PdfDocument.parse(splitPdfRange(buildStructuredPdf(), "1, 3").bytes);
  assert.equal(doc.getPages().length, 2);
  assert.equal(countObjectsOfType(doc, "Page"), 2);
  assert.equal(countObjectsOfType(doc, "Pages"), 1);
});

test("merge keeps /StructParents only on pages of the first document", () => {
  const merged = mergePdfs([
    { name: "a.pdf", bytes: buildStructuredPdf() },
    { name: "b.pdf", bytes: buildStructuredPdf() },
  ]).bytes;
  const pages = PdfDocument.parse(merged).getPages();
  assert.equal(pages.length, 6);
  assert.equal(dictGet(pages[0]!.dict, "StructParents"), 0);
  assert.equal(dictGet(pages[3]!.dict, "StructParents"), undefined);
});

function stampFontRefs(bytes: Uint8Array): number[] {
  const doc = PdfDocument.parse(bytes);
  return doc.getPages().map((page) => {
    const resources = asDict(doc.resolve(dictGet(page.dict, "Resources") ?? page.inheritedResources));
    return refNumber(dictGet(asDict(doc.resolve(dictGet(resources, "Font"))), "FlashStampFont"));
  });
}

function stampStateRefs(bytes: Uint8Array): number[] {
  const doc = PdfDocument.parse(bytes);
  return doc.getPages().map((page) => {
    const resources = asDict(doc.resolve(dictGet(page.dict, "Resources") ?? page.inheritedResources));
    return refNumber(dictGet(asDict(doc.resolve(dictGet(resources, "ExtGState"))), "FlashStampState"));
  });
}

test("stamp shares one font object across all stamped pages", () => {
  const stamped = stampPdf(buildStructuredPdf(), "DRAFT").bytes;
  assert.equal(new Set(stampFontRefs(stamped)).size, 1);
  assert.equal(decodeLatin1(stamped).split("/BaseFont /Helvetica-Bold").length - 1, 1);
});

test("stamp shares one ExtGState object across all stamped pages", () => {
  const stamped = stampPdf(buildStructuredPdf(), "DRAFT").bytes;
  assert.equal(new Set(stampStateRefs(stamped)).size, 1);
  assert.equal(decodeLatin1(stamped).split("/ca 0.36").length - 1, 1);
});

test("stamp of a repaired file shares its resource objects across all pages", () => {
  const stamped = stampPdf(breakStartxref(buildStructuredPdf()), "DRAFT").bytes;
  assert.equal(new Set(stampFontRefs(stamped)).size, 1);
  assert.equal(new Set(stampStateRefs(stamped)).size, 1);
});

test("stamp keeps the page's structure keys", () => {
  const doc = PdfDocument.parse(stampPdf(buildStructuredPdf(), "DRAFT").bytes);
  const first = doc.getPages()[0]!;
  assert.notEqual(dictGet(first.dict, "Parent"), undefined);
  assert.equal(dictGet(first.dict, "StructParents"), 0);
});

test("stamp writes € as WinAnsi byte 0x80", () => {
  const doc = PdfDocument.parse(stampPdf(buildMinimalPdf([{ text: "Body" }]), "€100").bytes);
  const contents = doc.resolve(dictGet(doc.getPages()[0]!.dict, "Contents"));
  assert.ok(contents !== undefined && contents !== null && typeof contents === "object" && contents.kind === "array");
  const overlay = doc.resolve(contents.items[contents.items.length - 1]);
  assert.ok(overlay !== undefined && overlay !== null && typeof overlay === "object" && overlay.kind === "stream");
  assert.equal(extractTextOperators(overlay.data), "\u0080100");
});

function stampOffsetX(text: string): number {
  const raw = decodeLatin1(stampPdf(buildMinimalPdf([{ text: "Body" }]), text).bytes);
  const match = /\n1 0 0 1 ([-\d.]+) [-\d.]+ Tm\n/.exec(raw);
  assert.ok(match !== null);
  return Number(match[1]);
}

test("stamp centring uses the Helvetica-Bold glyph widths", () => {
  // W is 944/1000 em and i is 278/1000 em wide; at 40 pt each line starts half its width left of
  // the page centre, x = 306: 306 - 3 * 0.944 * 40 / 2 and 306 - 3 * 0.278 * 40 / 2.
  assert.equal(stampOffsetX("WWW"), 249.36);
  assert.equal(stampOffsetX("iii"), 289.32);
});

test("checkStampText accepts the WinAnsi characters from 0x80 to 0x9F", () => {
  assert.equal(checkStampText("€ „Draft“ – ‰ ™ Š Ÿ"), "€ „Draft“ – ‰ ™ Š Ÿ");
});

test("checkStampText refuses code points WinAnsi leaves unassigned", () => {
  for (const bad of ["\u0081", "\u008d", "\u007f", "Ā"]) {
    assert.throws(() => checkStampText(`A${bad}`), (err: unknown) => err instanceof StampTextError, JSON.stringify(bad));
  }
});

/**
 * A one-page PDF 1.5 file whose page (object 3) and Info dictionary (object 6) live in object stream 5, listed
 * by a cross-reference stream.
 */
function buildObjectStreamPdf(): Uint8Array {
  const head = "%PDF-1.5\n";
  const obj1 = "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
  const obj2 = "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] /MediaBox [0 0 612 792] >>\nendobj\n";
  const content = "BT /F1 12 Tf 72 700 Td (Packed) Tj ET";
  const obj4 = `4 0 obj\n<< /Length ${content.length} >>\nstream\n${content}\nendstream\nendobj\n`;
  const page = "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>";
  const info = "<< /Title (Packed) /Flavor (Mint) >>";
  const header = `3 0 6 ${page.length + 1} `;
  const packed = `${header}${page} ${info}`;
  const obj5 = `5 0 obj\n<< /Type /ObjStm /N 2 /First ${header.length} /Length ${packed.length} >>\nstream\n${packed}\nendstream\nendobj\n`;
  const off1 = head.length;
  const off2 = off1 + obj1.length;
  const off4 = off2 + obj2.length;
  const off5 = off4 + obj4.length;
  const off7 = off5 + obj5.length;
  const entry = (type: number, field: number, index: number): number[] => [type, (field >> 8) & 0xff, field & 0xff, index];
  const rows = [
    entry(0, 0, 0),
    entry(1, off1, 0),
    entry(1, off2, 0),
    entry(2, 5, 0),
    entry(1, off4, 0),
    entry(1, off5, 0),
    entry(2, 5, 1),
    entry(1, off7, 0),
  ].flat();
  const data = String.fromCharCode(...rows);
  const obj7 =
    `7 0 obj\n<< /Type /XRef /Size 8 /W [1 2 1] /Root 1 0 R /Info 6 0 R /Length ${data.length} >>\n` +
    `stream\n${data}\nendstream\nendobj\nstartxref\n${off7}\n%%EOF\n`;
  return encodeLatin1(head + obj1 + obj2 + obj4 + obj5 + obj7);
}

test("incremental rotate writes a page from an object stream as a direct object", () => {
  const source = buildObjectStreamPdf();
  assert.equal(PdfDocument.parse(source).getPages()[0]?.rotate, 0);
  const rotated = rotatePdf(source, 90).bytes;
  assert.ok(startsWith(rotated, source));
  assert.match(decodeLatin1(rotated.subarray(source.length)), /^3 0 obj\n<< \/Type \/Page .*\/Rotate 90 >>/m);
  assert.equal(PdfDocument.parse(rotated).getPages()[0]?.rotate, 90);
});

test("metadata update writes an Info dictionary from an object stream as a direct object", () => {
  const source = buildObjectStreamPdf();
  const edited = updatePdfMetadata(source, { title: "Unpacked" }).bytes;
  assert.match(decodeLatin1(edited.subarray(source.length)), /^6 0 obj\n<< \/Title \(Unpacked\) \/Flavor \(Mint\)/m);
  const doc = PdfDocument.parse(edited);
  assert.equal(doc.getMetadata().title, "Unpacked");
  assert.equal(refNumber(dictGet(doc.trailer, "Info")), 6);
});
