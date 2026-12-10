/** Pure-JS high-level PDF operations (inspect, merge, split, rotate, text, metadata). */

import { formatByteSize, hostSafeFileName } from "./bytes.ts";
import {
  canUpdateIncrementally,
  dictGet,
  dictWith,
  extractPageText,
  IncrementalUpdate,
  PdfDocument,
  pdfDict,
  pdfTextString,
  writePdfFromPages,
  type PageWriteSpec,
  type PdfMetadata,
  type PdfValue,
} from "./pdf-codec.ts";

const MAX_SPLIT_INDIVIDUAL_PAGES = 50;
const MAX_SELECTED_PAGES = 10_000;

/** Error thrown when a user-supplied page selector or range is invalid. */
export class PageSpecError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "PageSpecError";
  }
}

export interface PdfPageInfo {
  readonly pageNumber: number;
  readonly widthPt: number;
  readonly heightPt: number;
  readonly rotate: number;
  readonly sizeLabel: string;
}

export interface PdfInspection {
  readonly fileName: string;
  readonly version: string;
  readonly byteSize: number;
  readonly byteSizeLabel: string;
  readonly pageCount: number;
  readonly metadata: PdfMetadata;
  readonly pages: readonly PdfPageInfo[];
  readonly markdown: string;
  readonly summaryText: string;
}

export interface SplitEachPage {
  readonly pageNumber: number;
  readonly fileName: string;
  readonly bytes: Uint8Array;
}

export interface ExtractedTextResult {
  readonly pageCount: number;
  readonly selectedPages: readonly number[];
  readonly text: string;
  readonly markdown: string;
}

function formatDimensionsPt(widthPt: number, heightPt: number): string {
  const wIn = (widthPt / 72).toFixed(2);
  const hIn = (heightPt / 72).toFixed(2);
  const wMm = Math.round((widthPt / 72) * 25.4);
  const hMm = Math.round((heightPt / 72) * 25.4);
  return `${Math.round(widthPt)} × ${Math.round(heightPt)} pt (${wIn} × ${hIn} in / ${wMm} × ${hMm} mm)`;
}

/** Parses a 1-based page specification (`1-3, 5`, `odd`, `even`, `reverse`, `all`, or blank for all). */
export function parsePageSpec(rawSpec: string, totalPages: number): number[] {
  if (totalPages <= 0) {
    throw new Error("PDF contains no pages");
  }
  const trimmed = rawSpec.trim().toLowerCase();
  if (trimmed.length === 0 || trimmed === "all") {
    if (totalPages > MAX_SELECTED_PAGES) {
      throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
    }
    return Array.from({ length: totalPages }, (_, i) => i + 1);
  }
  if (trimmed === "odd") {
    if (Math.ceil(totalPages / 2) > MAX_SELECTED_PAGES) {
      throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
    }
    const out: number[] = [];
    for (let i = 1; i <= totalPages; i += 2) out.push(i);
    return out;
  }
  if (trimmed === "even") {
    if (Math.floor(totalPages / 2) > MAX_SELECTED_PAGES) {
      throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
    }
    const out: number[] = [];
    for (let i = 2; i <= totalPages; i += 2) out.push(i);
    if (out.length === 0) throw new PageSpecError("This PDF has only 1 page (no even pages)");
    return out;
  }
  if (trimmed === "reverse") {
    if (totalPages > MAX_SELECTED_PAGES) {
      throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
    }
    const out: number[] = [];
    for (let i = totalPages; i >= 1; i -= 1) out.push(i);
    return out;
  }

  const out: number[] = [];
  const parts = trimmed.split(",");
  for (const rawPart of parts) {
    const part = rawPart.trim();
    if (part.length === 0) continue;
    const rangeMatch = /^(\d+)\s*-\s*(\d+)$/.exec(part);
    if (rangeMatch) {
      const start = Number(rangeMatch[1]);
      const end = Number(rangeMatch[2]);
      if (start < 1 || end < 1 || start > totalPages || end > totalPages) {
        throw new PageSpecError(`Page range "${part}" is outside 1–${totalPages}`);
      }
      const span = Math.abs(end - start) + 1;
      if (out.length + span > MAX_SELECTED_PAGES) {
        throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
      }
      if (start <= end) {
        for (let p = start; p <= end; p += 1) out.push(p);
      } else {
        for (let p = start; p >= end; p -= 1) out.push(p);
      }
      continue;
    }
    if (/^\d+$/.test(part)) {
      const single = Number(part);
      if (single < 1 || single > totalPages) {
        throw new PageSpecError(`Page ${single} is outside 1–${totalPages}`);
      }
      if (out.length >= MAX_SELECTED_PAGES) {
        throw new PageSpecError(`Selected pages exceed maximum limit (${MAX_SELECTED_PAGES})`);
      }
      out.push(single);
      continue;
    }
    throw new PageSpecError(`Invalid page selector "${part}": use e.g. 1-3, 5, odd, even, or reverse`);
  }

  if (out.length === 0) {
    throw new PageSpecError("Enter at least one page number or range");
  }
  return out;
}

/** Inspects a PDF file and produces structured page info and Markdown summary. */
export function inspectPdf(bytes: Uint8Array, fileName: string): PdfInspection {
  const doc = PdfDocument.parse(bytes);
  const resolved = doc.getPages();
  const metadata = doc.getMetadata();

  const pages: PdfPageInfo[] = resolved.map((p, idx) => {
    const box = p.cropBox ?? p.mediaBox ?? [0, 0, 612, 792];
    const widthPt = Math.abs(box[2] - box[0]);
    const heightPt = Math.abs(box[3] - box[1]);
    return {
      pageNumber: idx + 1,
      widthPt,
      heightPt,
      rotate: p.rotate,
      sizeLabel: formatDimensionsPt(widthPt, heightPt),
    };
  });

  const md: string[] = [
    `# ${fileName}`,
    "",
    `- **PDF Version:** ${doc.version}`,
    `- **Pages:** ${pages.length}`,
    `- **Size:** ${formatByteSize(bytes.length)}`,
  ];

  const metaLines: string[] = [];
  if (metadata.title) metaLines.push(`- **Title:** ${metadata.title}`);
  if (metadata.author) metaLines.push(`- **Author:** ${metadata.author}`);
  if (metadata.subject) metaLines.push(`- **Subject:** ${metadata.subject}`);
  if (metadata.keywords) metaLines.push(`- **Keywords:** ${metadata.keywords}`);
  if (metadata.creator) metaLines.push(`- **Creator:** ${metadata.creator}`);
  if (metadata.producer) metaLines.push(`- **Producer:** ${metadata.producer}`);
  if (metaLines.length > 0) {
    md.push("", "## Metadata", "", ...metaLines);
  }

  if (pages.length > 0) {
    md.push("", "## Pages", "", "| Page | Dimensions | Rotation |", "| --- | --- | --- |");
    for (const pg of pages.slice(0, 100)) {
      md.push(`| ${pg.pageNumber} | ${pg.sizeLabel} | ${pg.rotate}° |`);
    }
    if (pages.length > 100) {
      md.push("", `_Showing first 100 of ${pages.length} pages._`);
    }
  }

  const summaryText = [
    `${fileName}: PDF ${doc.version}, ${pages.length} pages, ${formatByteSize(bytes.length)}`,
    ...metaLines.map((l) => l.replace(/\*\*/g, "").replace(/^- /, "")),
  ].join("\n");

  return {
    fileName,
    version: doc.version,
    byteSize: bytes.length,
    byteSizeLabel: formatByteSize(bytes.length),
    pageCount: pages.length,
    metadata,
    pages,
    markdown: md.join("\n"),
    summaryText,
  };
}

/** Merges 2 or more PDF byte buffers in order into a single PDF. */
export function mergePdfs(inputs: ReadonlyArray<{ readonly name: string; readonly bytes: Uint8Array }>): {
  readonly bytes: Uint8Array;
  readonly totalPages: number;
} {
  if (inputs.length < 2) {
    throw new Error("Attach at least 2 PDF files to merge");
  }
  const pageSpecs: PageWriteSpec[] = [];
  let firstMeta: PdfMetadata | undefined;
  for (const item of inputs) {
    const doc = PdfDocument.parse(item.bytes);
    if (!firstMeta) firstMeta = doc.getMetadata();
    const pages = doc.getPages();
    if (pages.length === 0) {
      throw new Error(`"${item.name}" contains 0 pages`);
    }
    for (const p of pages) {
      pageSpecs.push({ page: p });
    }
  }
  return {
    bytes: writePdfFromPages(pageSpecs, firstMeta),
    totalPages: pageSpecs.length,
  };
}

/** Extracts selected 1-based pages from a PDF into a new PDF. */
export function splitPdfRange(
  bytes: Uint8Array,
  pageSpec: string,
): { readonly bytes: Uint8Array; readonly selectedPages: readonly number[]; readonly totalPages: number } {
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  const selected = parsePageSpec(pageSpec, allPages.length);
  const specs: PageWriteSpec[] = selected.map((pageNum) => ({ page: allPages[pageNum - 1]! }));
  return {
    bytes: writePdfFromPages(specs, doc.getMetadata()),
    selectedPages: selected,
    totalPages: allPages.length,
  };
}

/** Splits a PDF into individual 1-page PDFs (bounded to 50 pages). */
export function splitPdfEach(bytes: Uint8Array, baseStem = "page"): SplitEachPage[] {
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  if (allPages.length === 0) {
    throw new Error("PDF contains no pages");
  }
  if (allPages.length > MAX_SPLIT_INDIVIDUAL_PAGES) {
    throw new Error(
      `Individual split supports up to ${MAX_SPLIT_INDIVIDUAL_PAGES} pages (use Page Range for larger PDFs)`,
    );
  }
  const meta = doc.getMetadata();
  const stem = baseStem.trim().replace(/\.pdf$/i, "");
  return allPages.map((p, idx) => {
    const num = idx + 1;
    const pad = String(num).padStart(String(allPages.length).length, "0");
    return {
      pageNumber: num,
      fileName: hostSafeFileName(stem, `-page-${pad}.pdf`, "page"),
      bytes: writePdfFromPages([{ page: p }], meta),
    };
  });
}

/** Rotates all or selected pages clockwise by `angleDeg` (90, 180, or 270). */
export function rotatePdf(
  bytes: Uint8Array,
  angleDeg: number,
  pageSpec = "",
): { readonly bytes: Uint8Array; readonly rotatedPages: readonly number[]; readonly totalPages: number } {
  const normalizedAngle = ((Math.trunc(angleDeg) % 360) + 360) % 360;
  if (normalizedAngle !== 90 && normalizedAngle !== 180 && normalizedAngle !== 270) {
    throw new Error("Rotation angle must be 90, 180, or 270 degrees");
  }
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  const selected = parsePageSpec(pageSpec, allPages.length);
  const targetSet = new Set(selected);

  if (canUpdateIncrementally(doc)) {
    const update = new IncrementalUpdate(doc);
    for (const pageNum of targetSet) {
      const page = allPages[pageNum - 1]!;
      update.replace(page.objNum, dictWith(page.dict, [["Rotate", (page.rotate + normalizedAngle) % 360]]));
    }
    return { bytes: update.toBytes(), rotatedPages: selected, totalPages: allPages.length };
  }

  const specs: PageWriteSpec[] = allPages.map((p, idx) => {
    const pageNum = idx + 1;
    if (targetSet.has(pageNum)) {
      return { page: p, overrideRotate: (p.rotate + normalizedAngle) % 360 };
    }
    return { page: p };
  });

  return {
    bytes: writePdfFromPages(specs, doc.getMetadata()),
    rotatedPages: selected,
    totalPages: allPages.length,
  };
}

/** Extracts text from all or selected pages of a PDF. */
export function extractPdfText(bytes: Uint8Array, pageSpec = ""): ExtractedTextResult {
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  const selected = parsePageSpec(pageSpec, allPages.length);

  const plainParts: string[] = [];
  const mdParts: string[] = [];
  for (const pageNum of selected) {
    const page = allPages[pageNum - 1]!;
    const text = extractPageText(page);
    plainParts.push(`--- Page ${pageNum} ---\n${text}`);
    mdParts.push(`## Page ${pageNum}\n\n${text.length > 0 ? text : "_No extractable text on this page._"}`);
  }

  return {
    pageCount: allPages.length,
    selectedPages: selected,
    text: plainParts.join("\n\n").trim(),
    markdown: mdParts.join("\n\n"),
  };
}

/** Updates `/Info` metadata fields while preserving existing pages and untouched Info keys. */
export function updatePdfMetadata(
  bytes: Uint8Array,
  updates: {
    readonly title?: string;
    readonly author?: string;
    readonly subject?: string;
    readonly keywords?: string;
  },
): { readonly bytes: Uint8Array; readonly metadata: PdfMetadata; readonly pageCount: number } {
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  const existing = doc.getMetadata();

  const pick = (next: string | undefined, prev: string | undefined): string | undefined => {
    if (next === undefined) return prev;
    const trimmed = next.trim();
    return trimmed.length > 0 ? trimmed : prev;
  };

  const mergedMeta: PdfMetadata = {
    title: pick(updates.title, existing.title),
    author: pick(updates.author, existing.author),
    subject: pick(updates.subject, existing.subject),
    keywords: pick(updates.keywords, existing.keywords),
    creator: existing.creator,
    producer: "Flash PDF Tools",
  };

  if (canUpdateIncrementally(doc)) {
    const changed: PdfMetadata = {
      title: pick(updates.title, undefined),
      author: pick(updates.author, undefined),
      subject: pick(updates.subject, undefined),
      keywords: pick(updates.keywords, undefined),
      producer: mergedMeta.producer,
    };
    return { bytes: updateInfoIncrementally(doc, changed), metadata: mergedMeta, pageCount: allPages.length };
  }

  const specs: PageWriteSpec[] = allPages.map((p) => ({ page: p }));
  return {
    bytes: writePdfFromPages(specs, mergedMeta),
    metadata: mergedMeta,
    pageCount: allPages.length,
  };
}

/**
 * Edits the /Info dictionary in place, so keys this tool does not manage (CreationDate, custom keys) survive
 * and fields left blank keep their original bytes; a file without a usable /Info object gets a new one.
 */
function updateInfoIncrementally(doc: PdfDocument, meta: PdfMetadata): Uint8Array {
  const changes: Array<[string, PdfValue]> = [];
  const fields: ReadonlyArray<readonly [string, string | undefined]> = [
    ["Title", meta.title],
    ["Author", meta.author],
    ["Subject", meta.subject],
    ["Keywords", meta.keywords],
    ["Producer", meta.producer],
  ];
  for (const [key, value] of fields) {
    if (value !== undefined && value.length > 0) changes.push([key, pdfTextString(value)]);
  }
  const update = new IncrementalUpdate(doc);
  const infoRef = dictGet(doc.trailer, "Info");
  const info = doc.resolve(infoRef);
  const existing = info !== null && typeof info === "object" && info.kind === "dict" ? info : pdfDict([]);
  const merged = dictWith(existing, changes);
  if (infoRef !== null && typeof infoRef === "object" && infoRef.kind === "ref" && existing === info) {
    update.replace(infoRef.obj, merged);
  } else {
    update.setTrailerEntry("Info", update.add(merged));
  }
  return update.toBytes();
}
