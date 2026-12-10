/** Bounded parser for a font's ToUnicode CMap, mapping shown string bytes to Unicode text (Box-safe). */

import { PdfScanner } from "./pdf-scanner.ts";
import type { PdfValue } from "./pdf-types.ts";

/** Largest CMap stream, raw or decoded, that is parsed; real ToUnicode maps of large CJK fonts stay far below. */
export const MAX_CMAP_BYTES = 1024 * 1024;
/** Most mapping entries (bfchar lines, bfrange lines and bfrange array items together) one CMap may hold. */
export const MAX_CMAP_ENTRIES = 65_536;
const MAX_CMAP_TOKENS = 1_000_000;
const MAX_CODESPACE_RANGES = 256;
// A bfrange is never expanded into single codes; it is resolved at lookup, so its span only has to stay
// within the 2-byte code space that well-formed maps use.
const MAX_RANGE_SPAN = 0x10000;
// ISO 32000-1 9.10.3: a destination string holds up to 512 bytes.
const MAX_DESTINATION_BYTES = 512;
// ISO 32000-1 9.7.6.2: a character code is at most 4 bytes long.
const MAX_CODE_BYTES = 4;

interface CodespaceRange {
  readonly lo: Uint8Array;
  readonly hi: Uint8Array;
}

interface BfRange {
  readonly lo: number;
  readonly hi: number;
  /** UTF-16BE destination of `lo`; later codes add their distance from `lo` to it. */
  readonly start?: Uint8Array;
  /** One destination per code, from the array form. */
  readonly list?: readonly string[];
}

/** A parsed ToUnicode CMap. */
export interface ToUnicodeMap {
  /** Decodes the bytes of one shown string into Unicode text. */
  readonly decode: (bytes: Uint8Array) => string;
}

class CMapLimitError extends Error {}

function isString(val: PdfValue | undefined): val is { kind: "string"; bytes: Uint8Array; hex: boolean } {
  return val !== undefined && val !== null && typeof val === "object" && val.kind === "string";
}

function codeValue(bytes: Uint8Array): number {
  let value = 0;
  for (const b of bytes) value = value * 256 + b;
  return value;
}

/** Reads UTF-16BE; surrogate pairs need no work because JavaScript strings are UTF-16 already. */
function utf16beText(bytes: Uint8Array): string {
  if (bytes.length === 1) return String.fromCharCode(bytes[0]!);
  let out = "";
  for (let i = 0; i + 1 < bytes.length; i += 2) out += String.fromCharCode((bytes[i]! << 8) | bytes[i + 1]!);
  return out;
}

/**
 * The destination for a code `offset` places after the start of its range. ISO 32000-1 only increments the
 * last byte, but real files let it run past 0xFF, and readers carry into the byte before, so this does too.
 */
function offsetDestination(start: Uint8Array, offset: number): string {
  const out = Uint8Array.from(start);
  let carry = offset;
  for (let i = out.length - 1; i >= 0 && carry > 0; i -= 1) {
    const sum = out[i]! + carry;
    out[i] = sum % 256;
    carry = Math.floor(sum / 256);
  }
  return utf16beText(out);
}

/** Byte length of the source code a bfchar or bfrange operand names, or 0 when it cannot be one. */
function sourceLength(val: PdfValue | undefined): number {
  return isString(val) && val.bytes.length >= 1 && val.bytes.length <= MAX_CODE_BYTES ? val.bytes.length : 0;
}

/**
 * Parses a ToUnicode CMap (ISO 32000-1 9.10.3, Adobe Technical Note #5014 syntax): codespace ranges, bfchar and
 * both bfrange forms. Returns undefined when the map is larger than the caps above, so a hostile font cannot
 * make text extraction slow; the caller then falls back to decoding without it.
 */
export function parseToUnicodeCMap(data: Uint8Array): ToUnicodeMap | undefined {
  if (data.length > MAX_CMAP_BYTES) return undefined;
  try {
    return buildMap(data);
  } catch {
    return undefined;
  }
}

function buildMap(data: Uint8Array): ToUnicodeMap {
  const codespace = new Map<number, CodespaceRange[]>();
  const singles = new Map<number, string>();
  const ranges = new Map<number, BfRange[]>();
  const sourceLengths = new Set<number>();
  let codespaceCount = 0;
  let entries = 0;
  const countEntries = (n: number): void => {
    entries += n;
    if (entries > MAX_CMAP_ENTRIES) throw new CMapLimitError("too many CMap entries");
  };

  const scanner = new PdfScanner(data, 0);
  const operands: PdfValue[] = [];
  let section: "codespace" | "bfchar" | "bfrange" | undefined;
  let tokens = 0;
  while (scanner.pos < data.length) {
    tokens += 1;
    if (tokens > MAX_CMAP_TOKENS) throw new CMapLimitError("too many CMap tokens");
    scanner.skipWsAndComments();
    if (scanner.pos >= data.length) break;
    const b = scanner.peekByte();
    if (b === 0x3c || b === 0x5b || b === 0x28 || b === 0x2f) {
      const before = scanner.pos;
      const val = scanner.readValue();
      if (scanner.pos === before) scanner.pos += 1;
      if (val !== undefined && section !== undefined) operands.push(val);
      continue;
    }
    const tok = scanner.readToken();
    if (tok.length === 0) {
      scanner.pos += 1;
      continue;
    }
    // The count before each begin operator is not trusted; operands are read up to the matching end.
    if (tok === "begincodespacerange" || tok === "beginbfchar" || tok === "beginbfrange") {
      section = tok === "begincodespacerange" ? "codespace" : tok === "beginbfchar" ? "bfchar" : "bfrange";
      operands.length = 0;
      continue;
    }
    if (tok === "endcodespacerange" && section === "codespace") {
      for (let i = 0; i + 1 < operands.length; i += 2) {
        const lo = operands[i];
        const hi = operands[i + 1];
        const len = sourceLength(lo);
        if (len === 0 || sourceLength(hi) !== len || !isString(lo) || !isString(hi)) continue;
        codespaceCount += 1;
        if (codespaceCount > MAX_CODESPACE_RANGES) throw new CMapLimitError("too many codespace ranges");
        const list = codespace.get(len) ?? [];
        list.push({ lo: lo.bytes, hi: hi.bytes });
        codespace.set(len, list);
      }
    } else if (tok === "endbfchar" && section === "bfchar") {
      for (let i = 0; i + 1 < operands.length; i += 2) {
        const src = operands[i];
        const dst = operands[i + 1];
        countEntries(1);
        const len = sourceLength(src);
        if (len === 0 || !isString(src) || !isString(dst) || dst.bytes.length > MAX_DESTINATION_BYTES) continue;
        sourceLengths.add(len);
        singles.set(codeValue(src.bytes) * 8 + len, utf16beText(dst.bytes));
      }
    } else if (tok === "endbfrange" && section === "bfrange") {
      for (let i = 0; i + 2 < operands.length; i += 3) {
        const loVal = operands[i];
        const hiVal = operands[i + 1];
        const dst = operands[i + 2];
        countEntries(1);
        const len = sourceLength(loVal);
        if (len === 0 || sourceLength(hiVal) !== len || !isString(loVal) || !isString(hiVal)) continue;
        const lo = codeValue(loVal.bytes);
        const hi = codeValue(hiVal.bytes);
        if (hi < lo || hi - lo >= MAX_RANGE_SPAN) continue;
        let range: BfRange | undefined;
        if (isString(dst) && dst.bytes.length <= MAX_DESTINATION_BYTES) {
          range = { lo, hi, start: dst.bytes };
        } else if (dst !== null && typeof dst === "object" && dst.kind === "array") {
          countEntries(dst.items.length);
          const list = dst.items.map((item) =>
            isString(item) && item.bytes.length <= MAX_DESTINATION_BYTES ? utf16beText(item.bytes) : "",
          );
          range = { lo, hi, list };
        }
        if (range === undefined) continue;
        sourceLengths.add(len);
        const list = ranges.get(len) ?? [];
        list.push(range);
        ranges.set(len, list);
      }
    }
    if (tok.startsWith("end")) {
      section = undefined;
      operands.length = 0;
    }
  }

  for (const list of ranges.values()) list.sort((a, b) => a.lo - b.lo);
  const codespaceLengths = [...codespace.keys()].sort((a, b) => a - b);
  // Without a codespace, the shortest source code the mappings use is the best guess at the code length.
  const fallbackLength = codespaceLengths[0] ?? (sourceLengths.size > 0 ? Math.min(...sourceLengths) : 1);

  const codeLengthAt = (bytes: Uint8Array, at: number): number => {
    for (const len of codespaceLengths) {
      if (at + len > bytes.length) break;
      for (const range of codespace.get(len)!) {
        let inside = true;
        for (let k = 0; k < len && inside; k += 1) {
          const b = bytes[at + k]!;
          inside = b >= range.lo[k]! && b <= range.hi[k]!;
        }
        if (inside) return len;
      }
    }
    // A code outside every codespace range takes the shortest code length (ISO 32000-1 9.7.6.3).
    return fallbackLength;
  };

  const lookup = (len: number, value: number): string | undefined => {
    const single = singles.get(value * 8 + len);
    if (single !== undefined) return single;
    const list = ranges.get(len);
    if (list === undefined) return undefined;
    let low = 0;
    let high = list.length - 1;
    let found: BfRange | undefined;
    while (low <= high) {
      const mid = (low + high) >> 1;
      const range = list[mid]!;
      if (range.lo <= value) {
        found = range;
        low = mid + 1;
      } else {
        high = mid - 1;
      }
    }
    if (found === undefined || value > found.hi) return undefined;
    const offset = value - found.lo;
    if (found.list !== undefined) return found.list[offset];
    return offsetDestination(found.start!, offset);
  };

  return {
    decode: (bytes: Uint8Array): string => {
      let out = "";
      let at = 0;
      while (at < bytes.length) {
        const len = Math.max(1, Math.min(codeLengthAt(bytes, at), bytes.length - at));
        const value = codeValue(bytes.subarray(at, at + len));
        const mapped = lookup(len, value);
        if (mapped !== undefined) {
          out += mapped;
        } else if (len === 1) {
          // An unmapped one-byte code reads as it would without the map.
          out += String.fromCharCode(value);
        }
        at += len;
      }
      return out;
    },
  };
}
