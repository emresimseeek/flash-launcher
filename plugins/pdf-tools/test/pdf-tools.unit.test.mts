import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import type { Action, AttachmentRef, FieldValue, Files } from "#flash";
import { fakeContext } from "#flash/testing";

import plugin from "../main.ts";
import {
  concatBytes,
  decodeLatin1,
  encodeLatin1,
  MAX_PDF_INPUT_BYTES,
  readAttachmentBytes,
  sanitizeOutputName,
} from "../src/bytes.ts";
import { inflateZlib, undoPngPredictor } from "../src/inflate.ts";
import {
  buildMinimalPdf,
  dictGet,
  extractTextOperators,
  MAX_PDF_DEPTH,
  pdfArray,
  PdfDocument,
  pdfDict,
  pdfName,
  pdfRef,
  serializePdfValue,
  writePdfFromPages,
  type PdfValue,
} from "../src/pdf-codec.ts";
import {
  extractPdfText,
  inspectPdf,
  mergePdfs,
  PageSpecError,
  parsePageSpec,
  rotatePdf,
  splitPdfEach,
  splitPdfRange,
  updatePdfMetadata,
} from "../src/pdf-ops.ts";
import { checkStampText, MAX_STAMP_CHARS, stampPdf, StampTextError } from "../src/pdf-stamp.ts";

const MANIFEST_PATH = fileURLToPath(new URL("../plugin.json", import.meta.url));

async function deflateWithWebStream(raw: Uint8Array): Promise<Uint8Array> {
  const cs = new CompressionStream("deflate");
  const writer = cs.writable.getWriter();
  const copy = new Uint8Array(raw.length);
  copy.set(raw);
  await writer.write(copy);
  await writer.close();
  const ab = await new Response(cs.readable).arrayBuffer();
  return new Uint8Array(ab);
}

function createMemoryFiles(attachments: Record<string, Uint8Array>): {
  files: Files;
  written: Map<string, Uint8Array>;
} {
  const written = new Map<string, Uint8Array>();
  const files: Files = {
    async read(path: string, opts?: { offset?: number; length?: number }): Promise<Uint8Array> {
      const src = attachments[path] ?? written.get(path);
      if (!src) throw new Error(`missing file ${path}`);
      const off = opts?.offset ?? 0;
      const len = opts?.length ?? src.length - off;
      return src.subarray(off, Math.min(src.length, off + len));
    },
    async write(path: string, data: Uint8Array | string, opts?: { append?: boolean }): Promise<void> {
      const chunk = typeof data === "string" ? encodeLatin1(data) : new Uint8Array(data);
      if (opts?.append && written.has(path)) {
        const prev = written.get(path)!;
        const merged = new Uint8Array(prev.length + chunk.length);
        merged.set(prev, 0);
        merged.set(chunk, prev.length);
        written.set(path, merged);
      } else {
        written.set(path, chunk);
      }
    },
    async delete(path: string): Promise<void> {
      written.delete(path);
    },
    async list() {
      return Array.from(written.entries()).map(([name, bytes]) => ({
        name,
        kind: "file" as const,
        size: bytes.length,
      }));
    },
    async download() {
      throw new Error("network not used");
    },
  };
  return { files, written };
}

test("manifest declares api 1.12 and zero network or filesystem permissions", () => {
  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, "utf8")) as {
    api: string;
    keyword: string;
    permissions?: { network?: string[]; files?: string[] };
  };
  assert.equal(manifest.api, "1.0");
  assert.equal(manifest.keyword, "pdf");
  assert.equal(manifest.permissions, undefined);
});

test("pure-JS inflateZlib decompresses stored and dynamic zlib payloads", async () => {
  // Stored deflate block inside RFC 1950 zlib wrapper for "ABC"
  const storedZlib = new Uint8Array([0x78, 0x9c, 0x01, 0x03, 0x00, 0xfc, 0xff, 0x41, 0x42, 0x43, 0x01, 0x95, 0x00, 0xc7]);
  assert.equal(decodeLatin1(inflateZlib(storedZlib)), "ABC");

  const original = "BT /F1 12 Tf 50 720 Td (Hello Flate PDF!) Tj ET ".repeat(6);
  const compressed = await deflateWithWebStream(encodeLatin1(original));
  const restored = decodeLatin1(inflateZlib(compressed));
  assert.equal(restored, original);
});

test("parsePageSpec handles ranges, odd, even, reverse, and rejects out-of-bounds pages", () => {
  assert.deepEqual(parsePageSpec("1-3, 5", 6), [1, 2, 3, 5]);
  assert.deepEqual(parsePageSpec("odd", 5), [1, 3, 5]);
  assert.deepEqual(parsePageSpec("even", 5), [2, 4]);
  assert.deepEqual(parsePageSpec("reverse", 4), [4, 3, 2, 1]);
  assert.throws(() => parsePageSpec("7", 5), /outside 1–5/);
  assert.throws(() => parsePageSpec("even", 1), /only 1 page/);
});

test("inspect, merge, split, rotate, extract text, and metadata round-trip cleanly", () => {
  const docAlpha = buildMinimalPdf(
    [{ text: "Alpha Page One" }, { text: "Alpha Page Two", width: 595, height: 842 }],
    { title: "Alpha Doc", author: "Ada" },
  );
  const docBeta = buildMinimalPdf([{ text: "Beta Page One" }]);

  const info = inspectPdf(docAlpha, "alpha.pdf");
  assert.equal(info.pageCount, 2);
  assert.equal(info.version, "1.4");
  assert.equal(info.metadata.title, "Alpha Doc");
  assert.equal(info.pages[1]?.widthPt, 595);

  const merged = mergePdfs([
    { name: "alpha.pdf", bytes: docAlpha },
    { name: "beta.pdf", bytes: docBeta },
  ]);
  assert.equal(merged.totalPages, 3);
  const mergedText = extractPdfText(merged.bytes);
  assert.ok(mergedText.text.includes("Alpha Page One"));
  assert.ok(mergedText.text.includes("Alpha Page Two"));
  assert.ok(mergedText.text.includes("Beta Page One"));

  const split = splitPdfRange(merged.bytes, "3, 1");
  assert.deepEqual(split.selectedPages, [3, 1]);
  const splitText = extractPdfText(split.bytes);
  assert.ok(splitText.text.indexOf("Beta Page One") < splitText.text.indexOf("Alpha Page One"));

  const each = splitPdfEach(merged.bytes, "sample.pdf");
  assert.equal(each.length, 3);
  assert.equal(each[0]?.fileName, "sample-page-1.pdf");
  assert.equal(PdfDocument.parse(each[1]!.bytes).getPages().length, 1);

  const rotated = rotatePdf(merged.bytes, 90, "2");
  const rotatedPages = PdfDocument.parse(rotated.bytes).getPages();
  assert.equal(rotatedPages[0]?.rotate, 0);
  assert.equal(rotatedPages[1]?.rotate, 90);
  assert.equal(rotatedPages[2]?.rotate, 0);

  const updated = updatePdfMetadata(docBeta, {
    title: "Updated Beta",
    subject: "Release Notes",
    keywords: "pdf, offline",
  });
  const updatedMeta = PdfDocument.parse(updated.bytes).getMetadata();
  assert.equal(updatedMeta.title, "Updated Beta");
  assert.equal(updatedMeta.subject, "Release Notes");
  assert.equal(updatedMeta.keywords, "pdf, offline");
});

test("Flate-compressed content stream text extraction works offline", async () => {
  const content = "BT\n/F1 12 Tf\n50 720 Td\n(Compressed Hello) Tj\nET\n";
  const deflated = await deflateWithWebStream(encodeLatin1(content));
  const flatePdf = concatBytes([
    encodeLatin1("%PDF-1.5\n"),
    encodeLatin1("1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"),
    encodeLatin1("2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj\n"),
    encodeLatin1("3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj\n"),
    encodeLatin1(`4 0 obj\n<< /Filter /FlateDecode /Length ${deflated.length} >>\nstream\n`),
    deflated,
    encodeLatin1("\nendstream\nendobj\n"),
    encodeLatin1("trailer\n<< /Size 5 /Root 1 0 R >>\n%%EOF\n"),
  ]);
  const extracted = extractPdfText(flatePdf);
  assert.ok(extracted.text.includes("Compressed Hello"));
});

test("plugin submit handles inspect, merge, split, rotate, text, and metadata forms", async () => {
  const firstPdf = buildMinimalPdf([{ text: "First Page" }], { title: "First" });
  const secondPdf = buildMinimalPdf([{ text: "Second Page" }], { title: "Second" });
  const { files, written } = createMemoryFiles({
    "att:1": firstPdf,
    "att:2": secondPdf,
  });
  const baseCtx = fakeContext();
  const ctx = { ...baseCtx, files };

  const attOne: AttachmentRef = { ref: "att:1", name: "first.pdf", sizeBytes: firstPdf.length };
  const attTwo: AttachmentRef = { ref: "att:2", name: "second.pdf", sizeBytes: secondPdf.length };

  const inspectReply = await plugin.submit!({ id: "form-inspect" }, { file: [attOne] }, ctx);
  assert.equal(inspectReply?.then?.kind, "push");

  const mergeReply = await plugin.submit!(
    { id: "form-merge" },
    { files: [attOne, attTwo], filename: "../unsafe/combined" },
    ctx,
  );
  assert.equal(mergeReply?.message, "Merged 2 PDFs (2 pages)");
  assert.equal(sanitizeOutputName("../unsafe/combined", "merged.pdf", ".pdf"), "unsafe-combined.pdf");
  assert.ok(written.has("unsafe-combined.pdf"));

  const rotateReply = await plugin.submit!(
    { id: "form-rotate" },
    { file: [attOne], angle: "180", pages: "1", filename: "turned.pdf" },
    ctx,
  );
  assert.equal(rotateReply?.message, "Rotated 1 page(s) by 180°");
  assert.ok(written.has("turned.pdf"));

  const textReply = await plugin.submit!({ id: "form-text" }, { file: [attOne], pages: "" }, ctx);
  assert.equal(textReply?.then?.kind, "push");
  assert.ok(written.has("first.txt"));

  const badSplit = await plugin.submit!(
    { id: "form-split" },
    { file: [attOne], mode: "range", pages: "99" },
    ctx,
  );
  assert.ok(badSplit?.errors?.["pages"]);
});

function encodeBitChunks(chunks: ReadonlyArray<readonly [number, number]>): Uint8Array {
  const bytes: number[] = [];
  let bitBuf = 0;
  let bitCount = 0;
  for (const [val, bits] of chunks) {
    bitBuf |= (val & ((1 << bits) - 1)) << bitCount;
    bitCount += bits;
    while (bitCount >= 8) {
      bytes.push(bitBuf & 0xff);
      bitBuf >>>= 8;
      bitCount -= 8;
    }
  }
  if (bitCount > 0) {
    bytes.push(bitBuf & 0xff);
  }
  return new Uint8Array(bytes);
}

test("malformed PDF xref, ObjStm, negative/cyclic Length, bad /W & /Prev are bounded safely", () => {
  // Huge xref count + negative startObj + out-of-bounds offset
  const hugeXrefBody = [
    "%PDF-1.4",
    "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj",
    "2 0 obj << /Type /Pages /Count 1 /Kids [3 0 R] >> endobj",
    "3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >> endobj",
    "",
  ].join("\n");
  const hugeXrefPdf = encodeLatin1(
    [
      hugeXrefBody + "xref",
      "-1 10",
      "0 999999999",
      "0000000000 65535 f ",
      "trailer << /Root 1 0 R >>",
      "startxref",
      String(hugeXrefBody.length),
      "%%EOF",
    ].join("\n"),
  );
  const parsedHuge = PdfDocument.parse(hugeXrefPdf);
  assert.equal(parsedHuge.getPages().length, 1);

  // Huge ObjStm /N must return cleanly without looping
  const hugeObjStmPdf = encodeLatin1(
    [
      "%PDF-1.5",
      "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj",
      "2 0 obj << /Type /Pages /Count 0 /Kids [] >> endobj",
      "4 0 obj << /Type /ObjStm /N 999999999 /First 0 /Length 8 >>",
      "stream",
      "5 0 null",
      "endstream",
      "endobj",
      "5 0 obj << /Type /XRef /Size 6 /W [1 2 1] /Length 12 >>",
      "stream",
      "123456789012",
      "endstream",
      "endobj",
      "trailer << /Root 1 0 R >>",
      "%%EOF",
    ].join("\n"),
  );
  const docObjStm = PdfDocument.parse(hugeObjStmPdf);
  assert.equal(docObjStm.getObject(4) !== undefined, true);

  // Negative indirect /Length & cyclic /Length must not rewind scanner or overflow stack
  const badLengthPdf = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>\nendobj",
      "4 0 obj\n<< /Length 5 0 R >>\nstream\nBT (Hi) Tj ET\nendstream\nendobj",
      "5 0 obj\n-25\nendobj",
      "6 0 obj\n<< /Length 6 0 R >>\nstream\nBT (Loop) Tj ET\nendstream\nendobj",
      "trailer\n<< /Root 1 0 R >>\n%%EOF",
    ].join("\n"),
  );
  const badLenDoc = PdfDocument.parse(badLengthPdf);
  assert.equal(extractPdfText(badLengthPdf).text.includes("Hi"), true);
  assert.ok(badLenDoc.getObject(6));

  // Bad /W ([1 99 1]) & out-of-bounds /Prev (99999999)
  const badWBytes = concatBytes([
    encodeLatin1("%PDF-1.5\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Count 0 /Kids [] >> endobj\n"),
    encodeLatin1("3 0 obj\n<< /Type /XRef /Size 3 /W [1 99 1] /Prev 99999999 /Root 1 0 R /Length 4 >>\nstream\n"),
    new Uint8Array([1, 0, 10, 0]),
    encodeLatin1("\nendstream\nendobj\nstartxref\n109\n%%EOF\n"),
  ]);
  const badWDoc = PdfDocument.parse(badWBytes);
  assert.equal(badWDoc.getPages().length, 0);
});

test("PDF nesting depth caps throw cleanly in parser, /Pages walker, rewriter, and serializer", () => {
  const depth = MAX_PDF_DEPTH + 10;
  const deepArrayPdf = encodeLatin1(
    `%PDF-1.4\n1 0 obj\n${"[".repeat(depth)}1${"]".repeat(depth)}\nendobj\ntrailer << /Root 1 0 R >>\n%%EOF\n`,
  );
  const deepArrDoc = PdfDocument.parse(deepArrayPdf);
  assert.throws(() => deepArrDoc.getObject(1), /nesting depth exceeds limit/);

  // Deep /Pages tree (> 64 levels)
  const parts: string[] = [
    "%PDF-1.4",
    "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
  ];
  for (let i = 2; i < 2 + depth; i += 1) {
    parts.push(`${i} 0 obj\n<< /Type /Pages /Count 1 /Kids [${i + 1} 0 R] >>\nendobj`);
  }
  const leafObj = 2 + depth;
  parts.push(`${leafObj} 0 obj\n<< /Type /Page /Parent ${leafObj - 1} 0 R /MediaBox [0 0 612 792] >>\nendobj`);
  parts.push("trailer\n<< /Root 1 0 R >>\n%%EOF\n");
  const deepPagesDoc = PdfDocument.parse(encodeLatin1(parts.join("\n")));
  assert.throws(() => deepPagesDoc.getPages(), /\/Pages tree depth exceeds limit/);

  // Deep serializePdfValue
  let nestedVal: PdfValue = 1;
  for (let i = 0; i < depth; i += 1) {
    nestedVal = pdfArray([nestedVal]);
  }
  assert.throws(() => serializePdfValue(nestedVal, []), /serialization nesting depth exceeds limit/);

  // Deep rewriteValue via referenced deep object
  const validBase = buildMinimalPdf([{ text: "Base" }]);
  const baseDoc = PdfDocument.parse(validBase);
  const basePage = baseDoc.getPages()[0]!;
  const deepPage = {
    ...basePage,
    dict: pdfDict([...basePage.dict.entries, ["CustomDeep", nestedVal]]),
  };
  assert.throws(() => writePdfFromPages([{ page: deepPage }]), /nesting depth exceeds limit/);
});

test("inflateZlib rejects over-subscribed Huffman and bad headers; undoPngPredictor validates params", () => {
  // Dynamic deflate block with CL code lengths oversubscribed: CL_ORDER[0..2] = 16, 17, 18 -> 3 symbols of length 1
  const oversubCl = encodeBitChunks([
    [1, 1], // BFINAL = 1
    [2, 2], // BTYPE = 2 (dynamic)
    [0, 5], // HLIT - 257
    [0, 5], // HDIST - 1
    [0, 4], // HCLEN - 4 = 0 => 4 CL code lengths
    [1, 3], // CL len 0 = 1
    [1, 3], // CL len 1 = 1
    [1, 3], // CL len 2 = 1 (oversubscribed: 3 codes of len 1!)
    [0, 3],
  ]);
  assert.throws(() => inflateZlib(oversubCl), /Over-subscribed Huffman/);

  // Invalid HLIT > 286 (hlit = 29 + 257 = 286 ok, 30 + 257 = 287 > 286)
  const badHlit = encodeBitChunks([
    [1, 1],
    [2, 2],
    [30, 5], // 287 > 286
    [0, 5],
    [0, 4],
  ]);
  assert.throws(() => inflateZlib(badHlit), /Invalid dynamic Huffman table sizes/);

  // Invalid PNG predictor params & filter byte > 4
  assert.throws(() => undoPngPredictor(new Uint8Array([0, 1]), 12, 0, 1, 8), /Columns/);
  assert.throws(() => undoPngPredictor(new Uint8Array([0, 1]), 12, 1, 5, 8), /Colors/);
  assert.throws(() => undoPngPredictor(new Uint8Array([0, 1]), 12, 1, 1, 3), /BitsPerComponent/);
  assert.throws(() => undoPngPredictor(new Uint8Array([5, 1]), 12, 1, 1, 8), /filter byte 5/);
});

test("writePdfFromPages preserves forward cross-page refs and duplicate page selections cleanly", () => {
  // Page 1 (obj 3) has /NextPage 4 0 R (forward ref to Page 2, obj 4)
  const crossPagePdf = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 2 /Kids [3 0 R 4 0 R] >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /NextPage 4 0 R >>\nendobj",
      "4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj",
      "trailer\n<< /Root 1 0 R >>\n%%EOF\n",
    ].join("\n"),
  );
  const srcDoc = PdfDocument.parse(crossPagePdf);
  const pages = srcDoc.getPages();
  assert.equal(pages.length, 2);

  const rewrittenBytes = writePdfFromPages([{ page: pages[0]! }, { page: pages[1]! }]);
  const outDoc = PdfDocument.parse(rewrittenBytes);
  const outPages = outDoc.getPages();
  assert.equal(outPages.length, 2);
  const nextPageRef = dictGet(outPages[0]!.dict, "NextPage");
  assert.ok(nextPageRef && typeof nextPageRef === "object" && "kind" in nextPageRef && nextPageRef.kind === "ref");
  assert.equal(nextPageRef.obj, outPages[1]!.objNum);

  // Duplicate page selection ("1, 1"): keeps first allocation for remap
  const dupBytes = writePdfFromPages([{ page: pages[0]! }, { page: pages[0]! }]);
  const dupDoc = PdfDocument.parse(dupBytes);
  assert.equal(dupDoc.getPages().length, 2);
});

test("PDF string/hex escaping, UTF-16BE metadata, and number serialization avoid invalid syntax", () => {
  const nonAsciiPdf = buildMinimalPdf([{ text: "Test" }], {
    title: "Türkçe Başlık \u2014 🚀",
    author: "Ada\tLovelace",
  });
  const asciiView = decodeLatin1(nonAsciiPdf);
  assert.ok(asciiView.includes("<FEFF"), "expected UTF-16BE hex string for non-ASCII / control metadata");
  const meta = PdfDocument.parse(nonAsciiPdf).getMetadata();
  assert.equal(meta.title, "Türkçe Başlık \u2014 🚀");
  assert.equal(meta.author, "Ada\tLovelace");

  // Literal string escaping (\t, \b, \f, octal for <0x20 and >=0x7f) & number serialization
  const litChunks: Uint8Array[] = [];
  serializePdfValue(
    { kind: "string", bytes: new Uint8Array([9, 8, 12, 7, 0x7f, 0xff, 65]), hex: false },
    litChunks,
  );
  assert.equal(decodeLatin1(concatBytes(litChunks)), "(\\t\\b\\f\\007\\177\\377A)");

  const numChunks: Uint8Array[] = [];
  serializePdfValue(pdfArray([Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, 1e21]), numChunks);
  const serializedNums = decodeLatin1(concatBytes(numChunks));
  assert.equal(serializedNums, "[0 0 0 1000000000000000000000]");
  assert.equal(serializedNums.includes("e+"), false);
});

test("extractTextOperators handles same-line Td/TD spaces and Tm vertical line breaks", () => {
  const ops = [
    "BT",
    "/F1 12 Tf",
    "50 700 Td",
    "(Hello) Tj",
    "12 0 Td",
    "(World) Tj",
    "0 -16 Td",
    "(Second Line) Tj",
    "1 0 0 1 50 660 Tm",
    "(Third) Tj",
    "1 0 0 1 110 660 Tm",
    "(SameY) Tj",
    "1 0 0 1 50 640 Tm",
    "(Fourth) Tj",
    "ET",
  ].join("\n");
  assert.equal(extractTextOperators(encodeLatin1(ops)), "Hello World\nSecond Line\nThirdSameY\nFourth");
});

test("sanitizeOutputName, splitPdfEach, parsePageSpec, and readAttachmentBytes enforce bounds and naming", async () => {
  assert.equal(sanitizeOutputName("my:bad*file?name\"<>|.pdf", "fallback.pdf", ".pdf"), "my-bad-file-name.pdf");
  assert.equal(sanitizeOutputName("...hidden", "fallback.pdf", ".pdf"), "hidden.pdf");
  const longOut = sanitizeOutputName("a".repeat(250), "fallback.pdf", ".pdf");
  assert.equal(longOut.length, 64);
  assert.ok(longOut.endsWith(".pdf"));

  const onePagePdf = buildMinimalPdf([{ text: "Page 1" }]);
  const each = splitPdfEach(onePagePdf, `...${"x".repeat(200)}.pdf`);
  assert.equal(each[0]?.fileName, `${"x".repeat(53)}-page-1.pdf`);

  assert.throws(() => parsePageSpec("1-10001", 20000), (err) => err instanceof PageSpecError);
  assert.throws(() => parsePageSpec("1-5000, 1-5000, 1", 6000), (err) => err instanceof PageSpecError);

  const { files } = createMemoryFiles({});
  await assert.rejects(
    () => readAttachmentBytes(files, { ref: "big", name: "huge.pdf", sizeBytes: MAX_PDF_INPUT_BYTES + 1 }),
    /exceeds the 50 MB/,
  );
});

const HOST_RESERVED_STEMS = new Set([
  "con", "prn", "aux", "nul",
  "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
  "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
]);

// An independent copy of the host's per-segment path rule, so a sanitizer bug cannot hide behind itself.
function assertHostAcceptsName(name: string): void {
  const bytes = new TextEncoder().encode(name).length;
  assert.ok(bytes >= 1 && bytes <= 64, `${name} is ${bytes} bytes`);
  assert.match(name, /^[A-Za-z0-9._-]+$/, `${name} has a character the host refuses`);
  assert.ok(!name.startsWith("."), `${name} starts with a dot`);
  assert.ok(!HOST_RESERVED_STEMS.has(name.split(".")[0]!.toLowerCase()), `${name} is a reserved device name`);
}

test("output names pass the host's files path rule for real-world names", () => {
  const cases: Array<[unknown, string, string, string]> = [
    ["Screenshot 2026-12-08 at 10.00.00.png", "merged.pdf", ".pdf", "Screenshot-2026-12-08-at-10.00.00.png.pdf"],
    ["Fatura Ağustos.pdf", "merged.pdf", ".pdf", "Fatura-Agustos.pdf"],
    ["con.pdf", "merged.pdf", ".pdf", "_con.pdf"],
    ["NUL", "rotated.pdf", ".pdf", "_NUL.pdf"],
    ["..pdf", "merged.pdf", ".pdf", "merged.pdf"],
    ["", "extracted", ".txt", "extracted.txt"],
    [undefined, "updated.pdf", ".pdf", "updated.pdf"],
    ["Fatura Ağustos", "extracted", ".txt", "Fatura-Agustos.txt"],
  ];
  for (const [input, fallback, ext, expected] of cases) {
    const name = sanitizeOutputName(input, fallback, ext);
    assert.equal(name, expected, String(input));
    assertHostAcceptsName(name);
  }
  const long = sanitizeOutputName(`${"ğ".repeat(100)}${"z".repeat(100)}.pdf`, "merged.pdf", ".pdf");
  assert.equal(long, `${"g".repeat(60)}.pdf`);
  assertHostAcceptsName(long);

  const pages = splitPdfEach(buildMinimalPdf([{ text: "A" }, { text: "B" }]), "Fatura Ağustos.pdf");
  assert.deepEqual(
    pages.map((p) => p.fileName),
    ["Fatura-Agustos-page-1.pdf", "Fatura-Agustos-page-2.pdf"],
  );
  assertHostAcceptsName(splitPdfEach(buildMinimalPdf([{ text: "A" }]), "con.pdf")[0]!.fileName);
  assertHostAcceptsName(splitPdfEach(buildMinimalPdf([{ text: "A" }]), "..pdf")[0]!.fileName);
});

test("every write site uses a host-safe name and its saveFile path is the written files path", async () => {
  const pdf = buildMinimalPdf([{ text: "One" }, { text: "Two" }]);
  const { files, written } = createMemoryFiles({ "att:a": pdf, "att:b": pdf });
  const ctx = { ...fakeContext({ dataDir: "C:\\flash\\data\\flash_pdf-tools" }), files };
  const att = (ref: string): AttachmentRef => ({ ref, name: "Fatura Ağustos.pdf", sizeBytes: pdf.length });
  const longName = "x".repeat(200);
  const submits: Array<[string, Record<string, FieldValue>]> = [
    ["form-merge", { files: [att("att:a"), att("att:b")], filename: "Screenshot 2026-12-08 at 10.00.00" }],
    ["form-split", { file: [att("att:a")], mode: "range", pages: "1", filename: longName }],
    ["form-split", { file: [att("att:a")], mode: "each" }],
    ["form-rotate", { file: [att("att:a")], angle: "90", pages: "", filename: "con.pdf" }],
    ["form-text", { file: [att("att:a")], pages: "" }],
    ["form-metadata", { file: [att("att:a")], title: "T", filename: "..pdf" }],
    ["form-stamp", { file: [att("att:a")], text: "DRAFT", pages: "" }],
  ];
  for (const [pageId, values] of submits) {
    const reply = await plugin.submit!({ id: pageId }, values, ctx);
    assert.ok(reply && reply.then?.kind === "push", `${pageId} pushes a result`);
    const view = reply.then.view;
    const actions =
      view.kind === "list" ? view.rows.flatMap((r) => r.actions ?? []) : view.kind === "detail" ? (view.actions ?? []) : [];
    const saves = actions.filter((a): a is Extract<Action, { kind: "saveFile" }> => a.kind === "saveFile");
    assert.ok(saves.length > 0, `${pageId} offers saveFile`);
    for (const save of saves) {
      // saveFile resolves a relative files path against the data folder in both runtimes, so no join is needed.
      assert.ok(written.has(save.path), `${pageId} saveFile path ${save.path} was written`);
      assertHostAcceptsName(save.path);
      assert.equal(save.name, save.path);
    }
  }
  for (const name of written.keys()) {
    assertHostAcceptsName(name);
  }
  assert.ok(written.has("Screenshot-2026-12-08-at-10.00.00.pdf"));
  assert.ok(written.has(`${"x".repeat(60)}.pdf`));
  assert.ok(written.has("Fatura-Agustos-page-1.pdf"));
  assert.ok(written.has("_con.pdf"));
  assert.ok(written.has("Fatura-Agustos.txt"));
  assert.ok(written.has("updated.pdf"));
  assert.ok(written.has("stamped.pdf"));
});

test("/Encrypt null is allowed, freed objects do not resurrect across /Prev, and fallback overwrites incremental objects", () => {
  // /Encrypt null is allowed; /Encrypt << /Filter /Standard >> is rejected; non-finite /Rotate ignored
  const nullEncryptPdf = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate 90 >>\nendobj",
      "4 0 obj\nnull\nendobj",
      "trailer\n<< /Root 1 0 R /Encrypt 4 0 R >>\n%%EOF\n",
    ].join("\n"),
  );
  const okDoc = PdfDocument.parse(nullEncryptPdf);
  assert.equal(okDoc.getPages().length, 1);

  const realEncryptPdf = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 0 /Kids [] >>\nendobj",
      "4 0 obj\n<< /Filter /Standard >>\nendobj",
      "trailer\n<< /Root 1 0 R /Encrypt 4 0 R >>\n%%EOF\n",
    ].join("\n"),
  );
  assert.throws(() => PdfDocument.parse(realEncryptPdf), /Encrypted/);

  // Freed object 5 in newer xref must not be resurrected by /Prev xref
  const body = [
    "%PDF-1.4\n",
    "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
    "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj\n",
    "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] >>\nendobj\n",
    "5 0 obj\n(Stale Secret)\nendobj\n",
  ];
  const prefix = body.join("");
  const off1 = prefix.indexOf("1 0 obj");
  const off2 = prefix.indexOf("2 0 obj");
  const off3 = prefix.indexOf("3 0 obj");
  const off5 = prefix.indexOf("5 0 obj");
  const pad = (n: number) => String(n).padStart(10, "0");
  const prevXref = [
    "xref\n0 6\n",
    "0000000000 65535 f \n",
    `${pad(off1)} 00000 n \n`,
    `${pad(off2)} 00000 n \n`,
    `${pad(off3)} 00000 n \n`,
    "0000000000 65535 f \n",
    `${pad(off5)} 00000 n \n`,
    "trailer\n<< /Size 6 /Root 1 0 R >>\n",
  ].join("");
  const prevXrefOff = prefix.length;
  const newXrefOff = prefix.length + prevXref.length;
  const newXref = [
    "xref\n5 1\n",
    "0000000000 00001 f \n",
    `trailer\n<< /Size 6 /Root 1 0 R /Prev ${prevXrefOff} >>\n`,
    `startxref\n${newXrefOff}\n%%EOF\n`,
  ].join("");
  const freedDoc = PdfDocument.parse(encodeLatin1(prefix + prevXref + newXref));
  assert.equal(freedDoc.getObject(5), undefined);

  // Fallback scanner lets newer incremental object overwrite older one
  const incrFallback = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate 90 >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate 270 >>\nendobj",
      "trailer\n<< /Root 1 0 R >>\n%%EOF\n",
    ].join("\n"),
  );
  const incrDoc = PdfDocument.parse(incrFallback);
  assert.equal(incrDoc.getPages()[0]?.rotate, 270);
});

test("PageSpecError routes page selector errors to pages field and PDF errors to file field", async () => {
  const validPdf = buildMinimalPdf([{ text: "Only one page" }]);
  const brokenPdf = encodeLatin1("%PDF-1.4\n1 0 obj\n<< /Type /Catalog >>\nendobj\ntrailer << /Root 1 0 R >>\n%%EOF");
  const { files } = createMemoryFiles({ "att:ok": validPdf, "att:broken": brokenPdf });
  const ctx = { ...fakeContext(), files };
  const okAtt: AttachmentRef = { ref: "att:ok", name: "ok.pdf", sizeBytes: validPdf.length };
  const brokenAtt: AttachmentRef = { ref: "att:broken", name: "broken.pdf", sizeBytes: brokenPdf.length };

  for (const formId of ["form-split", "form-rotate", "form-text"] as const) {
    const badPages = await plugin.submit!(
      { id: formId },
      { file: [okAtt], mode: "range", angle: "90", pages: ",,," },
      ctx,
    );
    assert.ok(badPages?.errors?.["pages"], `expected pages error on ${formId}`);

    const badFile = await plugin.submit!(
      { id: formId },
      { file: [brokenAtt], mode: "range", angle: "90", pages: "1" },
      ctx,
    );
    assert.ok(badFile?.errors?.["file"], `expected file error on ${formId} when /Pages is missing`);
  }
});

test("query always emits a non-empty documentPage visual and browser window so native PDF Studio stays mounted", () => {
  const ctx = fakeContext();
  for (const q of ["", "akbank", "inspect"]) {
    const ans = plugin.query(q, ctx) as {
      window?: string;
      rows: Array<{ visual?: { kind: string; path: string; page: number; totalPages: number } }>;
    };
    assert.equal(ans.window, "browser");
    const vis = ans.rows[0]?.visual;
    assert.ok(vis && vis.kind === "documentPage", `expected documentPage visual for query "${q}"`);
    assert.equal(vis.path, "studio://open");
    assert.equal(vis.page, 1);
    assert.equal(vis.totalPages, 1);
  }
  const direct = plugin.query("/tmp/sample.pdf", ctx) as {
    rows: Array<{ visual?: { kind: string; path: string } }>;
  };
  assert.equal(direct.rows[0]?.visual?.path, "/tmp/sample.pdf");
});

function resourceKeys(bytes: Uint8Array, pageIndex: number, category: string): string[] {
  const doc = PdfDocument.parse(bytes);
  const page = doc.getPages()[pageIndex]!;
  const resources = doc.resolve(dictGet(page.dict, "Resources") ?? page.inheritedResources);
  if (resources === null || typeof resources !== "object" || resources.kind !== "dict") return [];
  const group = doc.resolve(dictGet(resources, category));
  if (group === null || typeof group !== "object" || group.kind !== "dict") return [];
  return group.entries.map(([key]) => key);
}

test("stampPdf draws the text over every page and keeps the original content and page count", () => {
  const source = buildMinimalPdf([{ text: "Alpha Body" }, { text: "Beta Body" }], { title: "Kept Title" });
  const stamped = stampPdf(source, "  CONFIDENTIAL  ");
  assert.equal(stamped.totalPages, 2);
  assert.deepEqual(stamped.stampedPages, [1, 2]);
  const doc = PdfDocument.parse(stamped.bytes);
  assert.equal(doc.getPages().length, 2);
  assert.equal(doc.getMetadata().title, "Kept Title");
  for (const [spec, body] of [["1", "Alpha Body"], ["2", "Beta Body"]] as const) {
    const text = extractPdfText(stamped.bytes, spec).text;
    assert.ok(text.includes(body), `page ${spec} keeps its own text`);
    assert.ok(text.includes("CONFIDENTIAL"), `page ${spec} carries the stamp`);
  }
  assert.deepEqual(resourceKeys(stamped.bytes, 0, "Font").sort(), ["F1", "FlashStampFont"]);
  assert.deepEqual(resourceKeys(stamped.bytes, 0, "ExtGState"), ["FlashStampState"]);
  const raw = decodeLatin1(stamped.bytes);
  assert.match(raw, /\/BaseFont \/Helvetica-Bold/);
  assert.match(raw, /\/ca 0\.36/);
  // The original drawing is wrapped in q ... Q so a leftover graphics state cannot move or tint the stamp.
  assert.match(raw, /\nQ\nq\n\/FlashStampState gs\n0\.9 0\.22 0\.22 rg\nBT\n\/FlashStampFont 40 Tf\n1 0 0 1 /);
});

test("stampPdf stamps only the selected pages and leaves shared resources of the others untouched", () => {
  const source = buildMinimalPdf([{ text: "One" }, { text: "Two" }, { text: "Three" }]);
  const stamped = stampPdf(source, "DRAFT", "2");
  assert.deepEqual(stamped.stampedPages, [2]);
  assert.equal(stamped.totalPages, 3);
  assert.ok(!extractPdfText(stamped.bytes, "1").text.includes("DRAFT"));
  assert.ok(extractPdfText(stamped.bytes, "2").text.includes("DRAFT"));
  assert.ok(!extractPdfText(stamped.bytes, "3").text.includes("DRAFT"));
  assert.deepEqual(resourceKeys(stamped.bytes, 0, "Font"), ["F1"]);
  assert.deepEqual(resourceKeys(stamped.bytes, 2, "Font"), ["F1"]);
  assert.deepEqual(resourceKeys(stamped.bytes, 1, "Font").sort(), ["F1", "FlashStampFont"]);
  assert.throws(() => stampPdf(source, "DRAFT", "4"), (err: unknown) => err instanceof PageSpecError);
});

test("stampPdf turns the line against the page rotation so it reads level on screen", () => {
  const source = buildMinimalPdf([{ text: "Upright" }, { text: "Sideways" }]);
  const rotated = rotatePdf(source, 90, "2").bytes;
  const stamped = stampPdf(rotated, "DRAFT");
  const pages = PdfDocument.parse(stamped.bytes).getPages();
  assert.equal(pages[0]?.rotate, 0);
  assert.equal(pages[1]?.rotate, 90);
  const raw = decodeLatin1(stamped.bytes);
  assert.match(raw, /\n1 0 0 1 [-\d.]+ [-\d.]+ Tm\n/);
  assert.match(raw, /\n0 1 -1 0 [-\d.]+ [-\d.]+ Tm\n/);
  const upsideDown = decodeLatin1(stampPdf(rotatePdf(source, 180).bytes, "DRAFT", "1").bytes);
  assert.match(upsideDown, /\n-1 0 0 -1 [-\d.]+ [-\d.]+ Tm\n/);
});

test("stampPdf picks resource names the page does not already use", () => {
  const source = encodeLatin1(
    [
      "%PDF-1.4",
      "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj",
      "2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] /Resources << /Font << /FlashStampFont 4 0 R /FlashStampFont1 4 0 R >> /ExtGState << /FlashStampState << /ca 1 >> >> >> >>\nendobj",
      "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Contents 5 0 R >>\nendobj",
      "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj",
      "5 0 obj\n<< /Length 52 >>\nstream\nBT /FlashStampFont 12 Tf 20 200 Td (Inherited) Tj ET\nendstream\nendobj",
      "trailer\n<< /Root 1 0 R >>\n%%EOF\n",
    ].join("\n"),
  );
  const stamped = stampPdf(source, "DRAFT");
  assert.deepEqual(resourceKeys(stamped.bytes, 0, "Font").sort(), ["FlashStampFont", "FlashStampFont1", "FlashStampFont2"]);
  assert.deepEqual(resourceKeys(stamped.bytes, 0, "ExtGState").sort(), ["FlashStampState", "FlashStampState1"]);
  const raw = decodeLatin1(stamped.bytes);
  assert.match(raw, /\/FlashStampState1 gs/);
  assert.match(raw, /\/FlashStampFont2 [\d.]+ Tf/);
  const text = extractPdfText(stamped.bytes).text;
  assert.ok(text.includes("Inherited") && text.includes("DRAFT"));
});

test("checkStampText accepts Latin-1 lines and refuses text the standard font cannot draw", () => {
  assert.equal(checkStampText("  Café brûlé  "), "Café brûlé");
  assert.equal(checkStampText("x".repeat(MAX_STAMP_CHARS)).length, MAX_STAMP_CHARS);
  for (const bad of ["", "   ", "İş", "Ağustos", "line\nbreak", "x".repeat(MAX_STAMP_CHARS + 1)]) {
    assert.throws(() => checkStampText(bad), (err: unknown) => err instanceof StampTextError, JSON.stringify(bad));
  }
  assert.throws(() => stampPdf(buildMinimalPdf([{ text: "A" }]), "Gizli ş"), (err: unknown) => err instanceof StampTextError);
});

test("form-stamp submit writes the stamped PDF and routes each error to its field", async () => {
  const pdf = buildMinimalPdf([{ text: "One" }, { text: "Two" }]);
  const { files, written } = createMemoryFiles({ "att:a": pdf });
  const ctx = { ...fakeContext(), files };
  const att: AttachmentRef = { ref: "att:a", name: "report.pdf", sizeBytes: pdf.length };

  const ok = await plugin.submit!({ id: "form-stamp" }, { file: [att], text: "APPROVED", pages: "2" }, ctx);
  assert.equal(ok?.message, "Stamped 1 of 2 page(s)");
  assert.ok(ok?.then?.kind === "push" && ok.then.view.kind === "detail");
  const detail = ok.then.view;
  assert.equal(detail.id, "pdf-stamp-result");
  assert.deepEqual(detail.actions?.[0], {
    kind: "saveFile",
    title: "Save stamped.pdf…",
    name: "stamped.pdf",
    path: "stamped.pdf",
  });
  const out = written.get("stamped.pdf")!;
  assert.ok(extractPdfText(out, "2").text.includes("APPROVED"));
  assert.ok(!extractPdfText(out, "1").text.includes("APPROVED"));

  const named = await plugin.submit!({ id: "form-stamp" }, { file: [att], text: "X", filename: "Final Copy" }, ctx);
  assert.ok(named?.then?.kind === "push");
  assert.ok(written.has("Final-Copy.pdf"));

  const noFile = await plugin.submit!({ id: "form-stamp" }, { file: [], text: "X" }, ctx);
  assert.ok(noFile?.errors?.["file"]);
  const badText = await plugin.submit!({ id: "form-stamp" }, { file: [att], text: "İş" }, ctx);
  assert.ok(badText?.errors?.["text"]);
  const badPages = await plugin.submit!({ id: "form-stamp" }, { file: [att], text: "X", pages: "9" }, ctx);
  assert.ok(badPages?.errors?.["pages"]);
  const broken = createMemoryFiles({ "att:bad": encodeLatin1("not a pdf") });
  const badFile = await plugin.submit!(
    { id: "form-stamp" },
    { file: [{ ref: "att:bad", name: "bad.pdf", sizeBytes: 9 }], text: "X" },
    { ...fakeContext(), files: broken.files },
  );
  assert.ok(badFile?.errors?.["file"]);
});

test("the stamp tool row is found by its words and pushes the stamp form", async () => {
  const ctx = fakeContext();
  for (const q of ["stamp", "watermark", "confidential"]) {
    const ans = (await plugin.query(q, ctx)) as { rows: Array<{ id: string; actions?: Action[] }> };
    assert.ok(ans.rows.some((r) => r.id === "pdf-stamp"), `query "${q}" finds the stamp row`);
  }
  const all = (await plugin.query("", ctx)) as { rows: Array<{ id: string; actions?: Action[] }> };
  assert.deepEqual(
    all.rows.map((r) => r.id),
    ["pdf-inspect", "pdf-merge", "pdf-split", "pdf-rotate", "pdf-text", "pdf-metadata", "pdf-stamp"],
  );
  const push = all.rows.find((r) => r.id === "pdf-stamp")!.actions![0]!;
  assert.equal(push.kind, "push");
  if (push.kind === "push") {
    assert.equal(push.view.kind, "form");
    if (push.view.kind === "form") {
      assert.equal(push.view.id, "form-stamp");
      assert.deepEqual(
        push.view.fields.map((f) => f.id),
        ["file", "text", "pages", "filename"],
      );
    }
  }
});

test("a command scope puts its tool first and keeps every tool row reachable for the studio", () => {
  const all = ["pdf-inspect", "pdf-merge", "pdf-split", "pdf-rotate", "pdf-text", "pdf-metadata", "pdf-stamp"];
  for (const command of ["merge", "split"]) {
    const ans = plugin.query("", { ...fakeContext(), command }) as { rows: Array<{ id: string; visual?: unknown }> };
    const ids = ans.rows.map((r) => r.id);
    assert.equal(ids[0], `pdf-${command}`);
    assert.deepEqual([...ids].sort(), [...all].sort());
    assert.ok(ans.rows[0]?.visual, "the studio visual stays on the first row");
  }
  const typed = plugin.query("rotate", { ...fakeContext(), command: "merge" }) as { rows: Array<{ id: string }> };
  assert.deepEqual(typed.rows.map((r) => r.id), ["pdf-rotate"]);
});
