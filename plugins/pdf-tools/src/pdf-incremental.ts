/** Incremental update writer: appends changed objects after the untouched original bytes (Box-safe). */

import { concatBytes, encodeLatin1 } from "./bytes.ts";
import type { PdfDocument } from "./pdf-parser.ts";
import { dictGet, pdfArray, pdfDict, pdfName, pdfRef, type PdfDict, type PdfRef, type PdfValue } from "./pdf-types.ts";
import { serializePdfValue, type OverlayWriter } from "./pdf-writer.ts";

// An update trailer repeats every entry of the previous trailer except /Prev. A cross-reference stream's
// dictionary doubles as its trailer, so the entries that only describe that stream are not carried, and
// /XRefStm stays with the hybrid section it belongs to, which /Prev still reaches.
const TRAILER_KEYS_NOT_CARRIED = new Set([
  "Prev",
  "XRefStm",
  "Type",
  "Size",
  "W",
  "Index",
  "Filter",
  "DecodeParms",
  "Length",
  "DL",
  "F",
  "FFilter",
  "FDecodeParms",
]);

const XREF_GENERATION_BYTES = 2;

function isRef(val: PdfValue | undefined): val is PdfRef {
  return val !== undefined && val !== null && typeof val === "object" && val.kind === "ref";
}

/**
 * True when `doc` can take an incremental update: the update chains onto the original cross-references
 * through /Prev, so a file the parser had to repair by scanning gets a full rewrite instead.
 */
export function canUpdateIncrementally(doc: PdfDocument): boolean {
  return doc.xrefReliable && doc.lastXrefOffset !== undefined && isRef(dictGet(doc.trailer, "Root"));
}

/** Collects replaced and new objects for one incremental update of `doc`. */
export class IncrementalUpdate {
  private readonly doc: PdfDocument;
  private readonly objects = new Map<number, { readonly gen: number; readonly value: PdfValue }>();
  private readonly trailerUpdates = new Map<string, PdfValue>();
  private readonly sharedResources = new Map<PdfDict, PdfRef>();
  private nextObj: number;

  constructor(doc: PdfDocument) {
    if (!canUpdateIncrementally(doc)) {
      throw new Error("This PDF's cross-references cannot take an incremental update");
    }
    this.doc = doc;
    this.nextObj = doc.nextObjectNumber;
  }

  /** Writes a new version of object `objNum`; readers take the newest copy, so the number and generation stay. */
  replace(objNum: number, value: PdfValue): void {
    this.objects.set(objNum, { gen: this.doc.generationOf(objNum), value });
  }

  /** Writes a new object under the next unused object number. */
  add(value: PdfValue): PdfRef {
    const objNum = this.nextObj;
    this.nextObj += 1;
    this.objects.set(objNum, { gen: 0, value });
    return pdfRef(objNum, 0);
  }

  setTrailerEntry(key: string, value: PdfValue): void {
    this.trailerUpdates.set(key, value);
  }

  /** Overlay hooks for this update: source references keep their numbers, new objects get fresh ones. */
  overlayWriter(): OverlayWriter {
    return {
      rewrite: (val) => val,
      allocate: (val) => this.add(val),
      sharedResources: this.sharedResources,
    };
  }

  /** The original bytes unchanged, followed by the update section. */
  toBytes(): Uint8Array {
    const original = this.doc.bytes;
    const chunks: Uint8Array[] = [original];
    let cursor = original.length;
    const push = (bytes: Uint8Array): void => {
      chunks.push(bytes);
      cursor += bytes.length;
    };
    const last = original[original.length - 1];
    if (last !== 0x0a && last !== 0x0d) push(encodeLatin1("\n"));

    const entries: Array<{ readonly objNum: number; readonly gen: number; readonly offset: number }> = [];
    const numbers = [...this.objects.keys()].sort((a, b) => a - b);
    for (const objNum of numbers) {
      const { gen, value } = this.objects.get(objNum)!;
      entries.push({ objNum, gen, offset: cursor });
      push(encodeLatin1(`${objNum} ${gen} obj\n`));
      const body: Uint8Array[] = [];
      serializePdfValue(value, body, 0);
      for (const chunk of body) push(chunk);
      push(encodeLatin1("\nendobj\n"));
    }

    const carried: Array<[string, PdfValue]> = [];
    for (const [key, val] of this.doc.trailer.entries) {
      if (TRAILER_KEYS_NOT_CARRIED.has(key) || this.trailerUpdates.has(key)) continue;
      carried.push([key, val]);
    }
    for (const [key, val] of this.trailerUpdates) carried.push([key, val]);
    const prev = this.doc.lastXrefOffset!;

    if (this.doc.lastXrefIsStream) {
      this.appendXrefStream(entries, carried, prev, cursor, push);
    } else {
      this.appendXrefTable(entries, carried, prev, cursor, push);
    }
    return concatBytes(chunks);
  }

  private appendXrefTable(
    entries: ReadonlyArray<{ readonly objNum: number; readonly gen: number; readonly offset: number }>,
    carried: ReadonlyArray<[string, PdfValue]>,
    prev: number,
    xrefOffset: number,
    push: (bytes: Uint8Array) => void,
  ): void {
    // The head of the free list opens the section as Acrobat writes it; some readers take a first subsection
    // that does not start at 0 for a table numbered off by one and try to renumber it.
    let table = "xref\n0 1\n0000000000 65535 f \n";
    for (const run of contiguousRuns(entries.map((e) => e.objNum))) {
      table += `${run.start} ${run.count}\n`;
      for (let i = 0; i < run.count; i += 1) {
        const entry = entries[run.firstIndex + i]!;
        // Each entry is exactly 20 bytes, the two-character end of line included.
        table += `${String(entry.offset).padStart(10, "0")} ${String(entry.gen).padStart(5, "0")} n \n`;
      }
    }
    push(encodeLatin1(table));
    const trailer: PdfDict = pdfDict([["Size", this.nextObj], ["Prev", prev], ...carried]);
    const body: Uint8Array[] = [];
    serializePdfValue(trailer, body, 0);
    push(encodeLatin1("trailer\n"));
    for (const chunk of body) push(chunk);
    push(encodeLatin1(`\nstartxref\n${xrefOffset}\n%%EOF\n`));
  }

  /**
   * A file whose newest section is a cross-reference stream gets its update as one too, because a reader
   * that starts there may not accept a classic table after it. The stream is left uncompressed.
   */
  private appendXrefStream(
    entries: ReadonlyArray<{ readonly objNum: number; readonly gen: number; readonly offset: number }>,
    carried: ReadonlyArray<[string, PdfValue]>,
    prev: number,
    xrefOffset: number,
    push: (bytes: Uint8Array) => void,
  ): void {
    const xrefObj = this.nextObj;
    this.nextObj += 1;
    const all = [...entries, { objNum: xrefObj, gen: 0, offset: xrefOffset }];
    let offsetBytes = 1;
    while (offsetBytes < 6 && xrefOffset >= 2 ** (8 * offsetBytes)) offsetBytes += 1;
    const entrySize = 1 + offsetBytes + XREF_GENERATION_BYTES;
    const data = new Uint8Array(all.length * entrySize);
    all.forEach((entry, i) => {
      const at = i * entrySize;
      data[at] = 1;
      writeBigEndian(data, at + 1, offsetBytes, entry.offset);
      writeBigEndian(data, at + 1 + offsetBytes, XREF_GENERATION_BYTES, entry.gen);
    });
    const index: PdfValue[] = [];
    for (const run of contiguousRuns(all.map((e) => e.objNum))) index.push(run.start, run.count);
    const dict = pdfDict([
      ["Type", pdfName("XRef")],
      ["Size", this.nextObj],
      ["Index", pdfArray(index)],
      ["W", pdfArray([1, offsetBytes, XREF_GENERATION_BYTES])],
      ["Prev", prev],
      ...carried,
    ]);
    const body: Uint8Array[] = [];
    serializePdfValue({ kind: "stream", dict, data }, body, 0);
    push(encodeLatin1(`${xrefObj} 0 obj\n`));
    for (const chunk of body) push(chunk);
    push(encodeLatin1(`\nendobj\nstartxref\n${xrefOffset}\n%%EOF\n`));
  }
}

/** Groups ascending object numbers into the subsections a cross-reference section lists. */
function contiguousRuns(
  sorted: readonly number[],
): Array<{ readonly start: number; readonly count: number; readonly firstIndex: number }> {
  const runs: Array<{ start: number; count: number; firstIndex: number }> = [];
  sorted.forEach((objNum, i) => {
    const current = runs[runs.length - 1];
    if (current !== undefined && current.start + current.count === objNum) {
      current.count += 1;
    } else {
      runs.push({ start: objNum, count: 1, firstIndex: i });
    }
  });
  return runs;
}

function writeBigEndian(out: Uint8Array, at: number, width: number, value: number): void {
  let rest = value;
  for (let i = width - 1; i >= 0; i -= 1) {
    out[at + i] = rest % 256;
    rest = Math.floor(rest / 256);
  }
}
