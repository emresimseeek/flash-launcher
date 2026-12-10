/** Pure-JS PDF serializer, page rewriter, and minimal PDF builder (Box-safe). */

import { concatBytes, encodeLatin1 } from "./bytes.ts";
import type { PdfDocument } from "./pdf-parser.ts";
import {
  dictGet,
  dictWith,
  isDelimiter,
  MAX_PDF_DEPTH,
  pdfArray,
  pdfDict,
  pdfName,
  pdfRef,
  pdfTextString,
  type PageWriteSpec,
  type PdfDict,
  type PdfMetadata,
  type PdfRef,
  type PdfValue,
} from "./pdf-types.ts";

function formatPdfNumber(val: number): string {
  if (!Number.isFinite(val)) {
    return "0";
  }
  if (Object.is(val, -0) || val === 0) {
    return "0";
  }
  const rounded = Number.isInteger(val) ? val : Number(val.toFixed(6));
  if (!Number.isFinite(rounded) || rounded === 0) {
    return "0";
  }
  let str = String(rounded);
  if (!str.includes("e") && !str.includes("E")) {
    return str;
  }
  const neg = str.startsWith("-");
  if (neg) str = str.slice(1);
  const [mantissa, expPart] = str.toLowerCase().split("e");
  const exp = Number.parseInt(expPart!, 10);
  const [intPart, fracPart = ""] = mantissa!.split(".");
  const digits = `${intPart}${fracPart}`;
  const pointPos = intPart!.length + exp;
  let plain: string;
  if (pointPos <= 0) {
    plain = `0.${"0".repeat(-pointPos)}${digits}`;
  } else if (pointPos >= digits.length) {
    plain = `${digits}${"0".repeat(pointPos - digits.length)}`;
  } else {
    plain = `${digits.slice(0, pointPos)}.${digits.slice(pointPos)}`;
  }
  return neg ? `-${plain}` : plain;
}

/** Formats a `PdfValue` into PDF wire bytes. */
export function serializePdfValue(val: PdfValue, chunks: Uint8Array[], depth = 0): void {
  if (depth > MAX_PDF_DEPTH) {
    throw new Error(`PDF serialization nesting depth exceeds limit (${MAX_PDF_DEPTH})`);
  }
  if (val === null) {
    chunks.push(encodeLatin1("null"));
    return;
  }
  if (typeof val === "boolean") {
    chunks.push(encodeLatin1(val ? "true" : "false"));
    return;
  }
  if (typeof val === "number") {
    chunks.push(encodeLatin1(formatPdfNumber(val)));
    return;
  }
  if (val.kind === "name") {
    let out = "/";
    for (let i = 0; i < val.value.length; i += 1) {
      const b = val.value.charCodeAt(i) & 0xff;
      if (b < 0x21 || b > 0x7e || b === 0x23 || isDelimiter(b)) {
        out += `#${b.toString(16).toUpperCase().padStart(2, "0")}`;
      } else {
        out += String.fromCharCode(b);
      }
    }
    chunks.push(encodeLatin1(out));
    return;
  }
  if (val.kind === "string") {
    if (val.hex) {
      let hex = "<";
      for (let i = 0; i < val.bytes.length; i += 1) {
        hex += val.bytes[i]!.toString(16).toUpperCase().padStart(2, "0");
      }
      hex += ">";
      chunks.push(encodeLatin1(hex));
      return;
    }
    const out: number[] = [0x28];
    for (let i = 0; i < val.bytes.length; i += 1) {
      const b = val.bytes[i]!;
      if (b === 0x28 || b === 0x29 || b === 0x5c) {
        out.push(0x5c, b);
      } else if (b === 10) {
        out.push(0x5c, 110); // \n
      } else if (b === 13) {
        out.push(0x5c, 114); // \r
      } else if (b === 9) {
        out.push(0x5c, 116); // \t
      } else if (b === 8) {
        out.push(0x5c, 98); // \b
      } else if (b === 12) {
        out.push(0x5c, 102); // \f
      } else if (b < 0x20 || b >= 0x7f) {
        const oct = b.toString(8).padStart(3, "0");
        out.push(0x5c, oct.charCodeAt(0), oct.charCodeAt(1), oct.charCodeAt(2));
      } else {
        out.push(b);
      }
    }
    out.push(0x29);
    chunks.push(new Uint8Array(out));
    return;
  }
  if (val.kind === "ref") {
    chunks.push(encodeLatin1(`${val.obj} ${val.gen} R`));
    return;
  }
  if (val.kind === "array") {
    chunks.push(encodeLatin1("["));
    for (let i = 0; i < val.items.length; i += 1) {
      if (i > 0) chunks.push(encodeLatin1(" "));
      serializePdfValue(val.items[i]!, chunks, depth + 1);
    }
    chunks.push(encodeLatin1("]"));
    return;
  }
  if (val.kind === "dict") {
    chunks.push(encodeLatin1("<<"));
    for (const [k, v] of val.entries) {
      chunks.push(encodeLatin1(" "));
      serializePdfValue(pdfName(k), chunks, depth + 1);
      chunks.push(encodeLatin1(" "));
      serializePdfValue(v, chunks, depth + 1);
    }
    chunks.push(encodeLatin1(" >>"));
    return;
  }
  // Stream
  const fixedDict = dictWith(val.dict, [["Length", val.data.length]]);
  serializePdfValue(fixedDict, chunks, depth + 1);
  chunks.push(encodeLatin1("\nstream\n"));
  chunks.push(val.data);
  chunks.push(encodeLatin1("\nendstream"));
}

export interface OverlayWriter {
  /** Copies a value of the source document into the output numbering. */
  readonly rewrite: (val: PdfValue) => PdfValue;
  /** Writes a new indirect object and returns its reference. */
  readonly allocate: (val: PdfValue) => PdfRef;
  /**
   * References already written for overlay resources, keyed by the resource dictionary instance, so a caller
   * that hands every page the same dictionary gets one shared object instead of one copy per page.
   */
  readonly sharedResources: Map<PdfDict, PdfRef>;
}

function isKind<K extends string>(val: PdfValue | undefined, kind: K): val is Extract<PdfValue, { kind: K }> {
  return val !== null && val !== undefined && typeof val === "object" && val.kind === kind;
}

/**
 * Appends `spec.overlay` after the page's own content. The original content runs inside `q`/`Q` so a
 * graphics state it leaves behind (a clip, a transform, a colour) cannot move or hide the overlay, and the
 * resources are copied rather than edited because a resource dictionary may be shared by other pages.
 */
export function withOverlay(rewritten: PdfDict, spec: PageWriteSpec, out: OverlayWriter): PdfDict {
  const overlay = spec.overlay!;
  const doc = spec.page.doc;
  const sourceContents = dictGet(spec.page.dict, "Contents");
  const resolvedContents = doc.resolve(sourceContents);
  const original: PdfValue[] = [];
  if (isKind(resolvedContents, "array")) {
    for (const item of resolvedContents.items) original.push(out.rewrite(item));
  } else if (sourceContents !== undefined && isKind(resolvedContents, "stream")) {
    original.push(out.rewrite(sourceContents));
  }

  const contents: PdfValue[] = [];
  let overlayBody = overlay.content;
  if (original.length > 0) {
    contents.push(out.allocate(streamOf(encodeLatin1("q\n"))));
    contents.push(...original);
    overlayBody = concatBytes([encodeLatin1("\nQ\n"), overlay.content]);
  }
  contents.push(out.allocate(streamOf(overlayBody)));

  const sourceResources = doc.resolve(dictGet(spec.page.dict, "Resources") ?? spec.page.inheritedResources);
  const resourceEntries = new Map<string, PdfValue>();
  if (isKind(sourceResources, "dict")) {
    for (const [key, val] of sourceResources.entries) resourceEntries.set(key, val);
  }
  const added = new Map<string, Array<[string, PdfValue]>>();
  for (const res of overlay.resources) {
    const list = added.get(res.category) ?? [];
    let ref = out.sharedResources.get(res.value);
    if (ref === undefined) {
      ref = out.allocate(res.value);
      out.sharedResources.set(res.value, ref);
    }
    list.push([res.name, ref]);
    added.set(res.category, list);
  }
  const resources: Array<[string, PdfValue]> = [];
  for (const [key, val] of resourceEntries) {
    const extra = added.get(key);
    if (extra === undefined) {
      resources.push([key, out.rewrite(val)]);
      continue;
    }
    const category = doc.resolve(val);
    const copied = isKind(category, "dict") ? (out.rewrite(category) as PdfDict).entries : [];
    resources.push([key, pdfDict([...copied, ...extra])]);
    added.delete(key);
  }
  for (const [key, extra] of added) resources.push([key, pdfDict(extra)]);

  return dictWith(rewritten, [
    ["Contents", pdfArray(contents)],
    ["Resources", pdfDict(resources)],
  ]);
}

function streamOf(data: Uint8Array): PdfValue {
  return { kind: "stream", dict: pdfDict([["Length", data.length]]), data };
}

/** Serializes a new PDF containing `pages` and optional `/Info` metadata updates. */
export function writePdfFromPages(
  pageSpecs: readonly PageWriteSpec[],
  info?: PdfMetadata,
): Uint8Array {
  // Object 1 = Catalog, Object 2 = Pages root, Object 3 = optional Info
  const objects = new Map<number, PdfValue>();
  let nextObjNum = 3;
  const hasInfo =
    info !== undefined &&
    Boolean(info.title || info.author || info.subject || info.keywords || info.creator || info.producer);
  const infoObjNum = hasInfo ? nextObjNum++ : undefined;

  const docRemaps = new WeakMap<PdfDocument, Map<number, number>>();
  const queue: Array<{ doc: PdfDocument; oldObj: number; newObj: number }> = [];
  // The output keeps the first document's catalog entries, and with them its structure tree, whose
  // /StructParents keys only that document's pages can use.
  const firstDoc = pageSpecs[0]?.page.doc;

  // Returns undefined for a page-tree node that is not part of the output: the tree is rebuilt, and following
  // an outline or link target into an unselected page would copy it as an orphan.
  const mapRef = (doc: PdfDocument, oldObj: number): number | undefined => {
    let remap = docRemaps.get(doc);
    if (!remap) {
      remap = new Map();
      docRemaps.set(doc, remap);
    }
    const existing = remap.get(oldObj);
    if (existing !== undefined) return existing;
    if (doc.pageTreeObjectNumbers().has(oldObj)) return undefined;
    const allocated = nextObjNum++;
    remap.set(oldObj, allocated);
    queue.push({ doc, oldObj, newObj: allocated });
    return allocated;
  };

  const rewriteValue = (doc: PdfDocument, val: PdfValue, depth = 0): PdfValue => {
    if (depth > MAX_PDF_DEPTH) {
      throw new Error(`PDF object nesting depth exceeds limit (${MAX_PDF_DEPTH})`);
    }
    if (val === null || typeof val !== "object") return val;
    if (val.kind === "ref") {
      const mapped = mapRef(doc, val.obj);
      return mapped === undefined ? null : pdfRef(mapped, 0);
    }
    if (val.kind === "array") {
      return pdfArray(val.items.map((item) => rewriteValue(doc, item, depth + 1)));
    }
    if (val.kind === "dict") {
      // Outline items, form fields and annotations need their /Parent; only page-tree nodes get a new one.
      const typeVal = dictGet(val, "Type");
      const isPageNode = isKind(typeVal, "name") && (typeVal.value === "Page" || typeVal.value === "Pages");
      const entries: Array<[string, PdfValue]> = [];
      for (const [k, v] of val.entries) {
        if (k === "Parent" && isPageNode) continue;
        if (doc !== firstDoc && (k === "StructParents" || k === "StructParent")) continue;
        entries.push([k, rewriteValue(doc, v, depth + 1)]);
      }
      return pdfDict(entries);
    }
    if (val.kind === "stream") {
      const entries: Array<[string, PdfValue]> = [];
      for (const [k, v] of val.dict.entries) {
        if (k === "Length") continue;
        if (doc !== firstDoc && (k === "StructParents" || k === "StructParent")) continue;
        entries.push([k, rewriteValue(doc, v, depth + 1)]);
      }
      entries.push(["Length", val.data.length]);
      return { kind: "stream", dict: pdfDict(entries), data: val.data };
    }
    return val;
  };

  // A reference back to the first document's catalog or page-tree root lands on the rebuilt ones.
  const firstRoot = firstDoc === undefined ? undefined : dictGet(firstDoc.trailer, "Root");
  const firstCatalog = firstDoc === undefined ? undefined : firstDoc.resolve(firstRoot);
  if (firstDoc !== undefined && isKind(firstCatalog, "dict")) {
    const firstRemap = new Map<number, number>();
    docRemaps.set(firstDoc, firstRemap);
    if (isKind(firstRoot, "ref")) firstRemap.set(firstRoot.obj, 1);
    const pagesRoot = dictGet(firstCatalog, "Pages");
    if (isKind(pagesRoot, "ref")) firstRemap.set(pagesRoot.obj, 2);
  }

  // Pass 1: pre-allocate object numbers for every selected page so forward cross-page refs resolve cleanly.
  const allocatedPages: Array<{ spec: PageWriteSpec; newPageObj: number }> = [];
  const pageRefs: PdfRef[] = [];
  for (const spec of pageSpecs) {
    const p = spec.page;
    const newPageObj = nextObjNum++;
    let remap = docRemaps.get(p.doc);
    if (!remap) {
      remap = new Map();
      docRemaps.set(p.doc, remap);
    }
    if (!remap.has(p.objNum)) {
      remap.set(p.objNum, newPageObj);
    }
    pageRefs.push(pdfRef(newPageObj, 0));
    allocatedPages.push({ spec, newPageObj });
  }

  // Pass 2: rewrite each page dictionary and enqueue referenced indirect objects.
  const sharedResources = new Map<PdfDict, PdfRef>();
  for (const { spec, newPageObj } of allocatedPages) {
    const p = spec.page;
    let pageDict = p.dict;
    const updates: Array<[string, PdfValue | undefined]> = [
      ["Type", pdfName("Page")],
      ["Parent", undefined],
    ];
    if (dictGet(pageDict, "MediaBox") === undefined && p.mediaBox !== undefined) {
      updates.push(["MediaBox", pdfArray(p.mediaBox.map((n) => n))]);
    }
    if (dictGet(pageDict, "CropBox") === undefined && p.cropBox !== undefined) {
      updates.push(["CropBox", pdfArray(p.cropBox.map((n) => n))]);
    }
    if (dictGet(pageDict, "Resources") === undefined && p.inheritedResources !== undefined) {
      updates.push(["Resources", p.inheritedResources]);
    }
    const targetRotate = spec.overrideRotate ?? p.rotate;
    if (targetRotate !== 0 || dictGet(pageDict, "Rotate") !== undefined) {
      updates.push(["Rotate", ((targetRotate % 360) + 360) % 360]);
    }
    pageDict = dictWith(pageDict, updates);

    let rewritten = rewriteValue(p.doc, pageDict, 0) as PdfDict;
    if (spec.overlay !== undefined) {
      rewritten = withOverlay(rewritten, spec, {
        rewrite: (val) => rewriteValue(p.doc, val, 0),
        allocate: (val) => {
          const objNum = nextObjNum++;
          objects.set(objNum, val);
          return pdfRef(objNum, 0);
        },
        sharedResources,
      });
    }
    const withParent = dictWith(rewritten, [["Parent", pdfRef(2, 0)]]);
    objects.set(newPageObj, withParent);
  }

  const catalogEntries: Array<[string, PdfValue]> = [
    ["Type", pdfName("Catalog")],
    ["Pages", pdfRef(2, 0)],
  ];
  if (firstDoc !== undefined && isKind(firstCatalog, "dict")) {
    for (const [key, val] of firstCatalog.entries) {
      if (key === "Type" || key === "Pages") continue;
      catalogEntries.push([key, rewriteValue(firstDoc, val, 0)]);
    }
  }

  for (let qi = 0; qi < queue.length; qi += 1) {
    const item = queue[qi]!;
    const rawVal = item.doc.getObject(item.oldObj);
    objects.set(item.newObj, rawVal === undefined ? null : rewriteValue(item.doc, rawVal, 0));
  }

  objects.set(1, pdfDict(catalogEntries));
  objects.set(
    2,
    pdfDict([
      ["Type", pdfName("Pages")],
      ["Count", pageRefs.length],
      ["Kids", pdfArray(pageRefs)],
    ]),
  );

  if (infoObjNum !== undefined && info !== undefined) {
    const entries: Array<[string, PdfValue]> = [];
    const addField = (k: string, v: string | undefined): void => {
      if (v !== undefined && v.length > 0) {
        entries.push([k, pdfTextString(v)]);
      }
    };
    addField("Title", info.title);
    addField("Author", info.author);
    addField("Subject", info.subject);
    addField("Keywords", info.keywords);
    addField("Creator", info.creator);
    addField("Producer", info.producer ?? "Flash PDF Tools");
    objects.set(infoObjNum, pdfDict(entries));
  }

  return encodePdfDocument(objects, nextObjNum, infoObjNum);
}

export function encodePdfDocument(
  objects: ReadonlyMap<number, PdfValue>,
  size: number,
  infoObjNum: number | undefined,
): Uint8Array {
  const chunks: Uint8Array[] = [];
  let cursor = 0;
  const pushBytes = (b: Uint8Array): void => {
    chunks.push(b);
    cursor += b.length;
  };
  const pushStr = (s: string): void => {
    pushBytes(encodeLatin1(s));
  };

  pushBytes(new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d, 0x31, 0x2e, 0x34, 0x0a, 0x25, 0xe2, 0xe3, 0xcf, 0xd3, 0x0a]));

  const offsets = new Map<number, number>();
  for (let objNum = 1; objNum < size; objNum += 1) {
    const val = objects.get(objNum);
    offsets.set(objNum, cursor);
    pushStr(`${objNum} 0 obj\n`);
    const bodyChunks: Uint8Array[] = [];
    serializePdfValue(val === undefined ? null : val, bodyChunks, 0);
    for (const c of bodyChunks) pushBytes(c);
    pushStr("\nendobj\n");
  }

  const xrefOffset = cursor;
  pushStr(`xref\n0 ${size}\n`);
  pushStr("0000000000 65535 f \n");
  for (let objNum = 1; objNum < size; objNum += 1) {
    const off = offsets.get(objNum) ?? 0;
    pushStr(`${String(off).padStart(10, "0")} 00000 n \n`);
  }

  const trailerEntries: Array<[string, PdfValue]> = [
    ["Size", size],
    ["Root", pdfRef(1, 0)],
  ];
  if (infoObjNum !== undefined) {
    trailerEntries.push(["Info", pdfRef(infoObjNum, 0)]);
  }
  pushStr("trailer\n");
  const trChunks: Uint8Array[] = [];
  serializePdfValue(pdfDict(trailerEntries), trChunks, 0);
  for (const c of trChunks) pushBytes(c);
  pushStr(`\nstartxref\n${xrefOffset}\n%%EOF\n`);

  return concatBytes(chunks);
}

/** Builds a valid PDF document from plain text pages (used in tests and pure-TS generation). */
export function buildMinimalPdf(
  pages: ReadonlyArray<{ readonly text: string; readonly width?: number; readonly height?: number }>,
  info?: PdfMetadata,
): Uint8Array {
  const objects = new Map<number, PdfValue>();
  const fontObj = 3;
  let nextObj = 4;
  const infoObj = info ? nextObj++ : undefined;
  const pageRefs: PdfRef[] = [];

  objects.set(
    fontObj,
    pdfDict([
      ["Type", pdfName("Font")],
      ["Subtype", pdfName("Type1")],
      ["BaseFont", pdfName("Helvetica")],
    ]),
  );

  for (const page of pages) {
    const width = page.width ?? 612;
    const height = page.height ?? 792;
    const contentObj = nextObj++;
    const pageObj = nextObj++;

    const escaped = page.text
      .replace(/\\/g, "\\\\")
      .replace(/\(/g, "\\(")
      .replace(/\)/g, "\\)")
      .split(/\r?\n/);
    const ops: string[] = ["BT", "/F1 12 Tf", `50 ${height - 72} Td`];
    for (let i = 0; i < escaped.length; i += 1) {
      if (i > 0) ops.push("0 -16 Td");
      ops.push(`(${escaped[i]!}) Tj`);
    }
    ops.push("ET");
    const streamBytes = encodeLatin1(ops.join("\n"));

    objects.set(contentObj, {
      kind: "stream",
      dict: pdfDict([["Length", streamBytes.length]]),
      data: streamBytes,
    });
    objects.set(
      pageObj,
      pdfDict([
        ["Type", pdfName("Page")],
        ["Parent", pdfRef(2, 0)],
        ["MediaBox", pdfArray([0, 0, width, height])],
        ["Resources", pdfDict([["Font", pdfDict([["F1", pdfRef(fontObj, 0)]])]])],
        ["Contents", pdfRef(contentObj, 0)],
      ]),
    );
    pageRefs.push(pdfRef(pageObj, 0));
  }

  objects.set(1, pdfDict([["Type", pdfName("Catalog")], ["Pages", pdfRef(2, 0)]]));
  objects.set(
    2,
    pdfDict([
      ["Type", pdfName("Pages")],
      ["Count", pageRefs.length],
      ["Kids", pdfArray(pageRefs)],
    ]),
  );

  if (infoObj !== undefined && info !== undefined) {
    const entries: Array<[string, PdfValue]> = [];
    if (info.title) entries.push(["Title", pdfTextString(info.title)]);
    if (info.author) entries.push(["Author", pdfTextString(info.author)]);
    if (info.subject) entries.push(["Subject", pdfTextString(info.subject)]);
    if (info.keywords) entries.push(["Keywords", pdfTextString(info.keywords)]);
    objects.set(infoObj, pdfDict(entries));
  }

  return encodePdfDocument(objects, nextObj, infoObj);
}
