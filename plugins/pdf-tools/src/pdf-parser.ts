/** Pure-JS PDF document parser, XRef/ObjStm loader, and page tree resolver (Box-safe). */

import { decodeLatin1, decodePdfTextBytes, encodeLatin1 } from "./bytes.ts";
import { inflateZlib, undoPngPredictor } from "./inflate.ts";
import {
  ENCODED_STARTXREF,
  findLastBytes,
  PdfScanner,
  readBigEndianUint,
} from "./pdf-scanner.ts";
import {
  dictGet,
  MAX_PDF_DEPTH,
  pdfDict,
  type PdfDict,
  type PdfMetadata,
  type PdfRef,
  type PdfStream,
  type PdfValue,
  type ResolvedPage,
} from "./pdf-types.ts";

const MAX_XREF_ENTRIES = 200_000;
const MAX_OBJSTM_ENTRIES = 100_000;
const MAX_PAGES = 20_000;
const MAX_PREV_CHAIN = 64;

interface XrefLocation {
  readonly kind: "direct" | "compressed";
  readonly offsetOrStream: number;
  readonly indexOrGen: number;
}

/** Parsed in-memory representation of a PDF document. */
export class PdfDocument {
  readonly bytes: Uint8Array;
  readonly version: string;
  readonly trailer: PdfDict;
  private readonly locations = new Map<number, XrefLocation>();
  private readonly freed = new Set<number>();
  private readonly objectCache = new Map<number, PdfValue>();
  private readonly objStreamCache = new Map<number, Map<number, PdfValue>>();
  private readonly inProgress = new Set<number>();
  private xrefEntryCount = 0;
  private newestXrefOffset: number | undefined;
  private newestXrefIsStream = false;
  private repairedByScan = false;
  private pageTreeObjects: ReadonlySet<number> | undefined;

  private constructor(bytes: Uint8Array, version: string, trailer: PdfDict) {
    this.bytes = bytes;
    this.version = version;
    this.trailer = trailer;
  }

  /** Parses a PDF byte buffer, validating header, cross-references, and encryption absence. */
  static parse(bytes: Uint8Array): PdfDocument {
    if (bytes.length < 8) {
      throw new Error("File is too small to be a valid PDF");
    }
    const headStr = decodeLatin1(bytes, 0, Math.min(1024, bytes.length));
    const verMatch = /%PDF-(\d+\.\d+)/.exec(headStr);
    if (!verMatch) {
      throw new Error("Missing %PDF- header");
    }
    const version = verMatch[1]!;

    const doc = new PdfDocument(bytes, version, pdfDict([]));
    doc.loadXrefOrScan();

    const enc = doc.resolve(dictGet(doc.trailer, "Encrypt"));
    if (enc !== undefined && enc !== null) {
      throw new Error("Encrypted or password-protected PDFs are not supported offline");
    }
    return doc;
  }

  private loadXrefOrScan(): void {
    const startxrefIdx = findLastBytes(this.bytes, ENCODED_STARTXREF, 4096);
    let primaryTrailer: PdfDict | undefined;

    if (startxrefIdx >= 0) {
      const scanner = new PdfScanner(this.bytes, startxrefIdx + ENCODED_STARTXREF.length);
      const offsetStr = scanner.readToken();
      const firstOffset = Number(offsetStr);
      if (Number.isInteger(firstOffset) && firstOffset >= 0 && firstOffset < this.bytes.length) {
        const visited = new Set<number>();
        let nextOffset: number | undefined = firstOffset;
        while (nextOffset !== undefined && !visited.has(nextOffset) && visited.size < MAX_PREV_CHAIN) {
          visited.add(nextOffset);
          const section = this.parseXrefSection(nextOffset);
          if (!section) break;
          const sectionTrailer = section.trailer;
          if (!primaryTrailer) {
            primaryTrailer = sectionTrailer;
            this.newestXrefOffset = nextOffset;
            this.newestXrefIsStream = section.isStream;
          }
          const prev = dictGet(sectionTrailer, "Prev");
          nextOffset =
            typeof prev === "number" && Number.isInteger(prev) && prev >= 0 && prev < this.bytes.length
              ? prev
              : undefined;
        }
      }
    }

    if (this.locations.size === 0 || !primaryTrailer) {
      this.repairedByScan = true;
      this.scanIndirectObjectsFallback();
      if (!primaryTrailer) {
        primaryTrailer = this.scanTrailerFallback() ?? pdfDict([]);
      }
    }

    (this as { trailer: PdfDict }).trailer = primaryTrailer;
  }

  private parseXrefSection(offset: number): { readonly trailer: PdfDict; readonly isStream: boolean } | undefined {
    const scanner = new PdfScanner(this.bytes, offset);
    scanner.skipWsAndComments();
    const firstTok = scanner.readToken();
    if (firstTok === "xref") {
      // A hybrid file lists its compressed objects as free here and in the stream /XRefStm names, which a
      // reader consults before /Prev, so this section's free entries only count after that stream is read.
      const sectionFrees: number[] = [];
      outer: while (scanner.pos < this.bytes.length && this.xrefEntryCount < MAX_XREF_ENTRIES) {
        scanner.skipWsAndComments();
        const saved = scanner.pos;
        const tok = scanner.readToken();
        if (tok === "trailer" || tok.length === 0) {
          if (tok !== "trailer") scanner.pos = saved;
          break;
        }
        const countTok = scanner.readToken();
        if (!/^\d+$/.test(tok) || !/^\d+$/.test(countTok)) {
          break;
        }
        const startObj = Number(tok);
        const count = Number(countTok);
        if (!Number.isInteger(startObj) || startObj < 0 || !Number.isInteger(count) || count < 0) {
          break;
        }
        for (let i = 0; i < count; i += 1) {
          if (this.xrefEntryCount >= MAX_XREF_ENTRIES) {
            break outer;
          }
          const objOffStr = scanner.readToken();
          const genStr = scanner.readToken();
          const flag = scanner.readToken();
          if (objOffStr.length === 0 || genStr.length === 0 || flag.length === 0) {
            break outer;
          }
          this.xrefEntryCount += 1;
          const objNum = startObj + i;
          if (flag === "f") {
            sectionFrees.push(objNum);
            continue;
          }
          const objOff = Number(objOffStr);
          const gen = Number(genStr);
          if (
            flag === "n" &&
            Number.isInteger(objOff) &&
            objOff > 0 &&
            objOff < this.bytes.length &&
            !this.locations.has(objNum) &&
            !this.freed.has(objNum)
          ) {
            this.locations.set(objNum, {
              kind: "direct",
              offsetOrStream: objOff,
              indexOrGen: Number.isInteger(gen) ? gen : 0,
            });
          }
        }
      }
      const tr = scanner.readValue((ref) => this.resolveDirectLength(ref));
      const trailer = tr && typeof tr === "object" && "kind" in tr && tr.kind === "dict" ? tr : undefined;
      const hybridOffset = trailer === undefined ? undefined : dictGet(trailer, "XRefStm");
      if (
        typeof hybridOffset === "number" &&
        Number.isInteger(hybridOffset) &&
        hybridOffset >= 0 &&
        hybridOffset < this.bytes.length
      ) {
        const hybridStream = this.readXrefStream(hybridOffset);
        if (hybridStream !== undefined) this.parseXrefStreamEntries(hybridStream);
      }
      for (const objNum of sectionFrees) {
        if (!this.locations.has(objNum)) this.freed.add(objNum);
      }
      return trailer === undefined ? undefined : { trailer, isStream: false };
    }

    const stream = this.readXrefStream(offset);
    if (stream === undefined) return undefined;
    this.parseXrefStreamEntries(stream);
    return { trailer: stream.dict, isStream: true };
  }

  /** Reads the PDF 1.5+ cross-reference stream object that starts at `offset`. */
  private readXrefStream(offset: number): PdfStream | undefined {
    const scanner = new PdfScanner(this.bytes, offset);
    scanner.skipWsAndComments();
    const objStr = scanner.readToken();
    const genStr = scanner.readToken();
    const objKw = scanner.readToken();
    if (!/^\d+$/.test(objStr) || !/^\d+$/.test(genStr) || objKw !== "obj") return undefined;
    const val = scanner.readValue((ref) => this.resolveDirectLength(ref));
    if (!val || typeof val !== "object" || !("kind" in val) || val.kind !== "stream") return undefined;
    const typeVal = dictGet(val.dict, "Type");
    const isXref =
      typeVal !== undefined &&
      typeVal !== null &&
      typeof typeVal === "object" &&
      typeVal.kind === "name" &&
      typeVal.value === "XRef";
    return isXref ? val : undefined;
  }

  /** Offset `startxref` names for the newest cross-reference section, or undefined when it could not be read. */
  get lastXrefOffset(): number | undefined {
    return this.newestXrefOffset;
  }

  /** Whether the newest cross-reference section is a cross-reference stream rather than a classic table. */
  get lastXrefIsStream(): boolean {
    return this.newestXrefIsStream;
  }

  /**
   * False when the cross-references could not be followed and objects were found by scanning the bytes; an
   * incremental update chains onto the original cross-references, so it is only sound when this is true.
   */
  get xrefReliable(): boolean {
    return this.newestXrefOffset !== undefined && !this.repairedByScan;
  }

  /** One past the highest object number the file defines or reserves; new objects of an update start here. */
  get nextObjectNumber(): number {
    let next = 1;
    const size = dictGet(this.trailer, "Size");
    if (typeof size === "number" && Number.isInteger(size) && size > next) next = size;
    for (const objNum of this.locations.keys()) next = Math.max(next, objNum + 1);
    for (const objNum of this.freed) next = Math.max(next, objNum + 1);
    return next;
  }

  /** Generation number an update must reuse when it replaces `objNum`; compressed objects always have 0. */
  generationOf(objNum: number): number {
    const loc = this.locations.get(objNum);
    return loc !== undefined && loc.kind === "direct" ? loc.indexOrGen : 0;
  }

  /** Object numbers of every node of the page tree, intermediate `/Pages` nodes and leaf pages alike. */
  pageTreeObjectNumbers(): ReadonlySet<number> {
    if (this.pageTreeObjects === undefined) this.getPages();
    return this.pageTreeObjects ?? new Set<number>();
  }

  private parseXrefStreamEntries(stream: PdfStream): void {
    const decoded = this.decodeStreamData(stream);
    const wVal = dictGet(stream.dict, "W");
    if (!wVal || typeof wVal !== "object" || !("kind" in wVal) || wVal.kind !== "array" || wVal.items.length < 3) {
      return;
    }
    const w0 = wVal.items[0];
    const w1 = wVal.items[1];
    const w2 = wVal.items[2];
    if (
      typeof w0 !== "number" ||
      !Number.isInteger(w0) ||
      w0 < 0 ||
      w0 > 6 ||
      typeof w1 !== "number" ||
      !Number.isInteger(w1) ||
      w1 < 0 ||
      w1 > 6 ||
      typeof w2 !== "number" ||
      !Number.isInteger(w2) ||
      w2 < 0 ||
      w2 > 6
    ) {
      return;
    }
    const entrySize = w0 + w1 + w2;
    if (entrySize <= 0) return;

    const indexVal = dictGet(stream.dict, "Index");
    const pairs: Array<[number, number]> = [];
    if (indexVal !== undefined) {
      if (typeof indexVal !== "object" || indexVal === null || !("kind" in indexVal) || indexVal.kind !== "array") {
        return;
      }
      for (let i = 0; i + 1 < indexVal.items.length; i += 2) {
        const startRaw = indexVal.items[i];
        const countRaw = indexVal.items[i + 1];
        if (
          typeof startRaw !== "number" ||
          !Number.isInteger(startRaw) ||
          startRaw < 0 ||
          typeof countRaw !== "number" ||
          !Number.isInteger(countRaw) ||
          countRaw < 0
        ) {
          return;
        }
        pairs.push([startRaw, countRaw]);
      }
    } else {
      const sizeRaw = dictGet(stream.dict, "Size");
      if (typeof sizeRaw !== "number" || !Number.isInteger(sizeRaw) || sizeRaw < 0) {
        return;
      }
      pairs.push([0, sizeRaw]);
    }

    let cursor = 0;
    for (const [startObj, count] of pairs) {
      for (let i = 0; i < count && cursor + entrySize <= decoded.length; i += 1) {
        if (this.xrefEntryCount >= MAX_XREF_ENTRIES) {
          return;
        }
        this.xrefEntryCount += 1;
        const typ = w0 === 0 ? 1 : readBigEndianUint(decoded, cursor, w0);
        const f1 = w1 === 0 ? 0 : readBigEndianUint(decoded, cursor + w0, w1);
        const f2 = w2 === 0 ? 0 : readBigEndianUint(decoded, cursor + w0 + w1, w2);
        cursor += entrySize;
        const objNum = startObj + i;
        if (typ === 0) {
          if (!this.locations.has(objNum)) {
            this.freed.add(objNum);
          }
          continue;
        }
        if (!this.locations.has(objNum) && !this.freed.has(objNum)) {
          if (typ === 1 && f1 > 0 && f1 < this.bytes.length) {
            this.locations.set(objNum, { kind: "direct", offsetOrStream: f1, indexOrGen: f2 });
          } else if (typ === 2) {
            this.locations.set(objNum, { kind: "compressed", offsetOrStream: f1, indexOrGen: f2 });
          }
        }
      }
    }
  }

  private scanIndirectObjectsFallback(): void {
    const text = decodeLatin1(this.bytes);
    const re = /(?:^|[\r\n])\s*(\d+)\s+(\d+)\s+obj\b/g;
    let m: RegExpExecArray | null;
    while ((m = re.exec(text)) !== null) {
      const objNum = Number(m[1]);
      const genNum = Number(m[2]);
      const matchStart = m.index + (m[0].startsWith("\r") || m[0].startsWith("\n") ? 1 : 0);
      if (!this.freed.has(objNum)) {
        this.locations.set(objNum, { kind: "direct", offsetOrStream: matchStart, indexOrGen: genNum });
      }
    }
  }

  private scanTrailerFallback(): PdfDict | undefined {
    const idx = findLastBytes(this.bytes, encodeLatin1("trailer"), 16384);
    if (idx >= 0) {
      const scanner = new PdfScanner(this.bytes, idx + 7);
      const val = scanner.readValue((ref) => this.resolveDirectLength(ref));
      if (val && typeof val === "object" && "kind" in val && val.kind === "dict") {
        return val;
      }
    }
    return undefined;
  }

  private resolveDirectLength(ref: PdfRef): number | undefined {
    const val = this.getObject(ref.obj);
    return typeof val === "number" && Number.isFinite(val) && val >= 0 ? Math.trunc(val) : undefined;
  }

  /** Fetches and caches an indirect PDF object by object number. */
  getObject(objNum: number): PdfValue | undefined {
    if (this.objectCache.has(objNum)) {
      return this.objectCache.get(objNum);
    }
    if (this.inProgress.has(objNum)) {
      return undefined;
    }
    const loc = this.locations.get(objNum);
    if (!loc) return undefined;

    this.inProgress.add(objNum);
    try {
      if (loc.kind === "direct") {
        const scanner = new PdfScanner(this.bytes, loc.offsetOrStream);
        scanner.skipWsAndComments();
        const numTok = scanner.readToken();
        const genTok = scanner.readToken();
        const objKw = scanner.readToken();
        if (Number(numTok) !== objNum || objKw !== "obj" || !/^\d+$/.test(genTok)) {
          return undefined;
        }
        const val = scanner.readValue((ref) => this.resolveDirectLength(ref));
        if (val !== undefined) {
          this.objectCache.set(objNum, val);
        }
        return val;
      }

      const stmMap = this.loadObjectStream(loc.offsetOrStream);
      const val = stmMap.get(objNum);
      if (val !== undefined) {
        this.objectCache.set(objNum, val);
      }
      return val;
    } finally {
      this.inProgress.delete(objNum);
    }
  }

  private loadObjectStream(stmObjNum: number): Map<number, PdfValue> {
    const existing = this.objStreamCache.get(stmObjNum);
    if (existing) return existing;
    const map = new Map<number, PdfValue>();
    this.objStreamCache.set(stmObjNum, map);

    const stmVal = this.getObject(stmObjNum);
    if (!stmVal || typeof stmVal !== "object" || !("kind" in stmVal) || stmVal.kind !== "stream") {
      return map;
    }
    const n = Number(dictGet(stmVal.dict, "N") ?? 0);
    const first = Number(dictGet(stmVal.dict, "First") ?? 0);
    if (!Number.isInteger(n) || n <= 0 || n > MAX_OBJSTM_ENTRIES || !Number.isInteger(first) || first < 0) {
      return map;
    }

    const decoded = this.decodeStreamData(stmVal);
    if (n > decoded.length || first > decoded.length) {
      return map;
    }
    const headerScanner = new PdfScanner(decoded, 0);
    const pairs: Array<[number, number]> = [];
    for (let i = 0; i < n; i += 1) {
      const oTok = headerScanner.readToken();
      const offTok = headerScanner.readToken();
      if (oTok.length === 0 || offTok.length === 0) {
        break;
      }
      if (!/^\d+$/.test(oTok) || !/^\d+$/.test(offTok)) {
        break;
      }
      pairs.push([Number(oTok), Number(offTok)]);
    }
    for (const [objNum, relOff] of pairs) {
      const absOff = first + relOff;
      if (absOff >= 0 && absOff < decoded.length) {
        const bodyScanner = new PdfScanner(decoded, absOff);
        const parsed = bodyScanner.readValue();
        if (parsed !== undefined) {
          map.set(objNum, parsed);
        }
      }
    }
    return map;
  }

  /** Resolves a `PdfRef` transitively (up to 8 hops) or returns the value directly. */
  resolve(val: PdfValue | undefined): PdfValue | undefined {
    let cur = val;
    for (let hop = 0; hop < 8; hop += 1) {
      if (cur && typeof cur === "object" && "kind" in cur && cur.kind === "ref") {
        cur = this.getObject(cur.obj);
      } else {
        return cur;
      }
    }
    return cur;
  }

  /** Decompresses `/FlateDecode` streams (with optional PNG predictors) or returns raw data. */
  decodeStreamData(stream: PdfStream): Uint8Array {
    const filterRaw = this.resolve(dictGet(stream.dict, "Filter"));
    let filterName: string | undefined;
    if (filterRaw && typeof filterRaw === "object" && "kind" in filterRaw) {
      if (filterRaw.kind === "name") {
        filterName = filterRaw.value;
      } else if (filterRaw.kind === "array" && filterRaw.items.length === 1) {
        const first = filterRaw.items[0];
        if (first && typeof first === "object" && "kind" in first && first.kind === "name") {
          filterName = first.value;
        }
      }
    }

    if (filterName === undefined) {
      return stream.data;
    }
    if (filterName !== "FlateDecode") {
      throw new Error(`Unsupported stream filter /${filterName}`);
    }

    const inflated = inflateZlib(stream.data);
    const dpRaw = this.resolve(dictGet(stream.dict, "DecodeParms"));
    let dp: PdfDict | undefined;
    if (dpRaw && typeof dpRaw === "object" && "kind" in dpRaw) {
      if (dpRaw.kind === "dict") dp = dpRaw;
      else if (
        dpRaw.kind === "array" &&
        dpRaw.items[0] &&
        typeof dpRaw.items[0] === "object" &&
        "kind" in dpRaw.items[0] &&
        dpRaw.items[0].kind === "dict"
      ) {
        dp = dpRaw.items[0];
      }
    }
    if (dp) {
      const predictor = Number(this.resolve(dictGet(dp, "Predictor")) ?? 1);
      if (predictor >= 10) {
        const columns = Number(this.resolve(dictGet(dp, "Columns")) ?? 1);
        const colors = Number(this.resolve(dictGet(dp, "Colors")) ?? 1);
        const bpc = Number(this.resolve(dictGet(dp, "BitsPerComponent")) ?? 8);
        return undoPngPredictor(inflated, predictor, columns, colors, bpc);
      }
    }
    return inflated;
  }

  /** Flattens the `/Pages` tree into ordered leaf `ResolvedPage` descriptors. */
  getPages(): ResolvedPage[] {
    const rootVal = this.resolve(dictGet(this.trailer, "Root"));
    if (!rootVal || typeof rootVal !== "object" || !("kind" in rootVal) || rootVal.kind !== "dict") {
      throw new Error("PDF catalog (/Root) is missing");
    }
    const pagesRef = dictGet(rootVal, "Pages");
    if (!pagesRef || typeof pagesRef !== "object" || !("kind" in pagesRef) || pagesRef.kind !== "ref") {
      throw new Error("PDF /Pages root is missing");
    }

    const pages: ResolvedPage[] = [];
    const visited = new Set<number>();

    const walk = (
      ref: PdfValue,
      inhMedia: readonly [number, number, number, number] | undefined,
      inhCrop: readonly [number, number, number, number] | undefined,
      inhRotate: number,
      inhRes: PdfValue | undefined,
      depth = 0,
    ): void => {
      if (depth > MAX_PDF_DEPTH) {
        throw new Error(`PDF /Pages tree depth exceeds limit (${MAX_PDF_DEPTH})`);
      }
      if (!ref || typeof ref !== "object" || !("kind" in ref) || ref.kind !== "ref") return;
      if (visited.has(ref.obj)) return;
      visited.add(ref.obj);

      const node = this.getObject(ref.obj);
      if (!node || typeof node !== "object" || !("kind" in node) || node.kind !== "dict") return;

      const mediaBox = this.parseBox(dictGet(node, "MediaBox")) ?? inhMedia;
      const cropBox = this.parseBox(dictGet(node, "CropBox")) ?? inhCrop;
      const rawRot = this.resolve(dictGet(node, "Rotate"));
      const rotate =
        typeof rawRot === "number" && Number.isFinite(rawRot)
          ? ((Math.trunc(rawRot) % 360) + 360) % 360
          : inhRotate;
      const resources = dictGet(node, "Resources") ?? inhRes;

      const typeVal = this.resolve(dictGet(node, "Type"));
      const typeName =
        typeVal && typeof typeVal === "object" && "kind" in typeVal && typeVal.kind === "name"
          ? typeVal.value
          : undefined;
      const kids = this.resolve(dictGet(node, "Kids"));

      if (
        typeName === "Pages" ||
        (typeName === undefined && kids && typeof kids === "object" && "kind" in kids && kids.kind === "array")
      ) {
        if (kids && typeof kids === "object" && "kind" in kids && kids.kind === "array") {
          for (const kid of kids.items) {
            walk(kid, mediaBox, cropBox, rotate, resources, depth + 1);
          }
        }
        return;
      }

      if (pages.length >= MAX_PAGES) {
        throw new Error(`PDF exceeds maximum supported page count (${MAX_PAGES})`);
      }

      pages.push({
        doc: this,
        objNum: ref.obj,
        dict: node,
        mediaBox,
        cropBox,
        rotate,
        inheritedResources: resources,
      });
    };

    walk(pagesRef, undefined, undefined, 0, undefined, 0);
    this.pageTreeObjects = visited;
    return pages;
  }

  private parseBox(val: PdfValue | undefined): readonly [number, number, number, number] | undefined {
    const resolved = this.resolve(val);
    if (
      !resolved ||
      typeof resolved !== "object" ||
      !("kind" in resolved) ||
      resolved.kind !== "array" ||
      resolved.items.length !== 4
    ) {
      return undefined;
    }
    const nums = resolved.items.map((x) => Number(this.resolve(x)));
    if (nums.some((n) => !Number.isFinite(n))) return undefined;
    return [nums[0]!, nums[1]!, nums[2]!, nums[3]!];
  }

  /** Reads `/Info` metadata dictionary strings cleanly. */
  getMetadata(): PdfMetadata {
    const infoVal = this.resolve(dictGet(this.trailer, "Info"));
    if (!infoVal || typeof infoVal !== "object" || !("kind" in infoVal) || infoVal.kind !== "dict") {
      return {};
    }
    const readStr = (key: string): string | undefined => {
      const v = this.resolve(dictGet(infoVal, key));
      if (v && typeof v === "object" && "kind" in v && v.kind === "string") {
        const text = decodePdfTextBytes(v.bytes).trim();
        return text.length > 0 ? text : undefined;
      }
      return undefined;
    };
    return {
      title: readStr("Title"),
      author: readStr("Author"),
      subject: readStr("Subject"),
      keywords: readStr("Keywords"),
      creator: readStr("Creator"),
      producer: readStr("Producer"),
    };
  }
}
