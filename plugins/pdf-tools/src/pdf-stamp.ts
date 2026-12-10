/** Text stamp (watermark) drawn over all or selected PDF pages (Box-safe). */

import { concatBytes, encodeLatin1 } from "./bytes.ts";
import {
  canUpdateIncrementally,
  dictGet,
  IncrementalUpdate,
  PdfDocument,
  pdfDict,
  pdfName,
  pdfString,
  serializePdfValue,
  withOverlay,
  writePdfFromPages,
  type PageWriteSpec,
  type PdfDict,
  type ResolvedPage,
} from "./pdf-codec.ts";
import { parsePageSpec } from "./pdf-ops.ts";
import { helveticaBoldWidth, winAnsiCode } from "./stamp-metrics.ts";

/** Longest stamp accepted; a longer line would shrink below a readable size on a letter page. */
export const MAX_STAMP_CHARS = 120;

// The stamp matches the studio's look on the Mac: bold, 40 pt at most, red at about a third opacity.
const STAMP_FONT_PT = 40;
const STAMP_FONT = "Helvetica-Bold";
const STAMP_RGB = "0.9 0.22 0.22";
const STAMP_OPACITY = 0.36;
const BASELINE_DROP_EM = 0.35;
const STAMP_WIDTH_SHARE = 0.8;
const DEFAULT_BOX: readonly [number, number, number, number] = [0, 0, 612, 792];

/** Error thrown when the stamp text cannot be drawn with the standard font. */
export class StampTextError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "StampTextError";
  }
}

/**
 * Checks the stamp text: one line the standard PDF font can encode in WinAnsiEncoding. Letters outside it
 * (for example İ, ş or ğ) would print as wrong glyphs; refusing them is better than a silently garbled stamp.
 */
export function checkStampText(raw: string): string {
  const text = raw.trim();
  if (text.length === 0) {
    throw new StampTextError("Enter the stamp text");
  }
  if (text.length > MAX_STAMP_CHARS) {
    throw new StampTextError(`Stamp text is limited to ${MAX_STAMP_CHARS} characters`);
  }
  for (const ch of text) {
    if (winAnsiCode(ch.codePointAt(0)!) === undefined) {
      throw new StampTextError(
        `"${ch}" cannot be drawn with the standard PDF font; ` +
          "use Western European letters, digits or symbols such as €",
      );
    }
  }
  return text;
}

/** The WinAnsiEncoding bytes of text `checkStampText` accepted. */
function encodeWinAnsi(text: string): Uint8Array {
  return Uint8Array.from([...text], (ch) => winAnsiCode(ch.codePointAt(0)!) ?? 0x20);
}

function formatNumber(val: number): string {
  const rounded = Number(val.toFixed(3));
  return Object.is(rounded, -0) ? "0" : String(rounded);
}

// Exact values for the four page rotations, so an upright page gets a plain 1 0 0 1 matrix.
function rotationOf(degrees: number): { readonly cos: number; readonly sin: number } {
  switch (degrees) {
    case 90:
      return { cos: 0, sin: 1 };
    case 180:
      return { cos: -1, sin: 0 };
    case 270:
      return { cos: 0, sin: -1 };
    default:
      return { cos: 1, sin: 0 };
  }
}

function freeResourceName(page: ResolvedPage, category: string, base: string): string {
  const resources = page.doc.resolve(dictGet(page.dict, "Resources") ?? page.inheritedResources);
  const taken = new Set<string>();
  if (resources !== null && typeof resources === "object" && resources.kind === "dict") {
    const group = page.doc.resolve(dictGet(resources, category));
    if (group !== null && typeof group === "object" && group.kind === "dict") {
      for (const [key] of group.entries) taken.add(key);
    }
  }
  let name = base;
  for (let n = 1; taken.has(name); n += 1) name = `${base}${n}`;
  return name;
}

/**
 * The operators that draw `text` centred on the visible page. A page with `/Rotate` is shown turned
 * clockwise, so the line is turned the same angle the other way to read level on screen.
 */
function stampContent(page: ResolvedPage, text: string, fontName: string, stateName: string): Uint8Array {
  const box = page.cropBox ?? page.mediaBox ?? DEFAULT_BOX;
  const x0 = Math.min(box[0], box[2]);
  const x1 = Math.max(box[0], box[2]);
  const y0 = Math.min(box[1], box[3]);
  const y1 = Math.max(box[1], box[3]);
  const isSideways = page.rotate === 90 || page.rotate === 270;
  const visibleWidth = isSideways ? y1 - y0 : x1 - x0;
  const encoded = encodeWinAnsi(text);
  let widthEm = 0;
  for (const code of encoded) widthEm += (helveticaBoldWidth(code) ?? 0) / 1000;
  const size = widthEm > 0 ? Math.min(STAMP_FONT_PT, (visibleWidth * STAMP_WIDTH_SHARE) / widthEm) : STAMP_FONT_PT;
  const localX = -(widthEm * size) / 2;
  const localY = -size * BASELINE_DROP_EM;
  const { cos, sin } = rotationOf(page.rotate);
  const centreX = (x0 + x1) / 2;
  const centreY = (y0 + y1) / 2;
  const tx = centreX + cos * localX - sin * localY;
  const ty = centreY + sin * localX + cos * localY;

  const literal: Uint8Array[] = [];
  serializePdfValue(pdfString(encoded), literal);
  const matrix = [cos, sin, -sin, cos, tx, ty].map(formatNumber).join(" ");
  return concatBytes([
    encodeLatin1(
      `q\n/${stateName} gs\n${STAMP_RGB} rg\nBT\n/${fontName} ${formatNumber(size)} Tf\n${matrix} Tm\n`,
    ),
    ...literal,
    encodeLatin1(" Tj\nET\nQ\n"),
  ]);
}

function stampFont(): PdfDict {
  return pdfDict([
    ["Type", pdfName("Font")],
    ["Subtype", pdfName("Type1")],
    ["BaseFont", pdfName(STAMP_FONT)],
    ["Encoding", pdfName("WinAnsiEncoding")],
  ]);
}

function stampState(): PdfDict {
  return pdfDict([
    ["Type", pdfName("ExtGState")],
    ["ca", STAMP_OPACITY],
  ]);
}

/** Draws `rawText` over all pages, or the 1-based pages `pageSpec` selects, keeping every other page as is. */
export function stampPdf(
  bytes: Uint8Array,
  rawText: string,
  pageSpec = "",
): { readonly bytes: Uint8Array; readonly stampedPages: readonly number[]; readonly totalPages: number } {
  const text = checkStampText(rawText);
  const doc = PdfDocument.parse(bytes);
  const allPages = doc.getPages();
  const selected = parsePageSpec(pageSpec, allPages.length);
  const targets = new Set(selected);
  // One instance of each dictionary for every page, so the writers emit one shared object for all of them.
  const font = stampFont();
  const state = stampState();
  const specs: PageWriteSpec[] = allPages.map((page, idx) => {
    if (!targets.has(idx + 1)) {
      return { page };
    }
    const fontName = freeResourceName(page, "Font", "FlashStampFont");
    const stateName = freeResourceName(page, "ExtGState", "FlashStampState");
    return {
      page,
      overlay: {
        content: stampContent(page, text, fontName, stateName),
        resources: [
          { category: "Font", name: fontName, value: font },
          { category: "ExtGState", name: stateName, value: state },
        ],
      },
    };
  });
  return {
    bytes: canUpdateIncrementally(doc) ? stampIncrementally(doc, specs) : writePdfFromPages(specs, doc.getMetadata()),
    stampedPages: [...targets].sort((a, b) => a - b),
    totalPages: allPages.length,
  };
}

/** Replaces only the stamped page objects, keeping their numbers, so nothing else in the file is touched. */
function stampIncrementally(doc: PdfDocument, specs: readonly PageWriteSpec[]): Uint8Array {
  const update = new IncrementalUpdate(doc);
  const out = update.overlayWriter();
  for (const spec of specs) {
    if (spec.overlay !== undefined) update.replace(spec.page.objNum, withOverlay(spec.page.dict, spec, out));
  }
  return update.toBytes();
}
