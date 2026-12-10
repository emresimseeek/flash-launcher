/** Low-level PDF byte scanner and binary search helpers (Box-safe). */

import { decodeLatin1, encodeLatin1 } from "./bytes.ts";
import {
  dictGet,
  isDelimiter,
  isWhitespace,
  MAX_PDF_DEPTH,
  type PdfDict,
  type PdfRef,
  type PdfStream,
  type PdfValue,
} from "./pdf-types.ts";

export const ENCODED_ENDSTREAM = encodeLatin1("endstream");
export const ENCODED_STARTXREF = encodeLatin1("startxref");

export function findBytes(haystack: Uint8Array, needle: Uint8Array, from = 0): number {
  const limit = haystack.length - needle.length;
  for (let i = from; i <= limit; i += 1) {
    let matched = true;
    for (let j = 0; j < needle.length; j += 1) {
      if (haystack[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (matched) return i;
  }
  return -1;
}

export function findLastBytes(haystack: Uint8Array, needle: Uint8Array, fromEndLimit = 2048): number {
  const start = Math.max(0, haystack.length - fromEndLimit);
  for (let i = haystack.length - needle.length; i >= start; i -= 1) {
    let matched = true;
    for (let j = 0; j < needle.length; j += 1) {
      if (haystack[i + j] !== needle[j]) {
        matched = false;
        break;
      }
    }
    if (matched) return i;
  }
  return -1;
}

export function readBigEndianUint(bytes: Uint8Array, offset: number, width: number): number {
  let val = 0;
  for (let i = 0; i < width; i += 1) {
    val = val * 256 + bytes[offset + i]!;
  }
  return val;
}

export class PdfScanner {
  readonly data: Uint8Array;
  pos: number;

  constructor(data: Uint8Array, pos = 0) {
    this.data = data;
    this.pos = pos;
  }

  skipWsAndComments(): void {
    while (this.pos < this.data.length) {
      const b = this.data[this.pos]!;
      if (isWhitespace(b)) {
        this.pos += 1;
      } else if (b === 0x25) {
        while (this.pos < this.data.length && this.data[this.pos] !== 10 && this.data[this.pos] !== 13) {
          this.pos += 1;
        }
      } else {
        break;
      }
    }
  }

  peekByte(): number {
    return this.pos < this.data.length ? this.data[this.pos]! : -1;
  }

  readToken(): string {
    this.skipWsAndComments();
    const start = this.pos;
    while (this.pos < this.data.length) {
      const b = this.data[this.pos]!;
      if (isWhitespace(b) || isDelimiter(b)) {
        break;
      }
      this.pos += 1;
    }
    return decodeLatin1(this.data, start, this.pos);
  }

  readName(): { readonly kind: "name"; readonly value: string } {
    this.pos += 1; // skip '/'
    const bytes: number[] = [];
    while (this.pos < this.data.length) {
      const b = this.data[this.pos]!;
      if (isWhitespace(b) || isDelimiter(b)) {
        break;
      }
      if (b === 0x23 && this.pos + 2 < this.data.length) {
        const hex = decodeLatin1(this.data, this.pos + 1, this.pos + 3);
        if (/^[0-9a-fA-F]{2}$/.test(hex)) {
          bytes.push(Number.parseInt(hex, 16));
          this.pos += 3;
          continue;
        }
      }
      bytes.push(b);
      this.pos += 1;
    }
    return { kind: "name", value: decodeLatin1(new Uint8Array(bytes)) };
  }

  readLiteralString(): { readonly kind: "string"; readonly bytes: Uint8Array; readonly hex: false } {
    this.pos += 1; // skip '('
    const out: number[] = [];
    let depth = 1;
    while (this.pos < this.data.length && depth > 0) {
      const b = this.data[this.pos++]!;
      if (b === 0x28) {
        depth += 1;
        out.push(b);
      } else if (b === 0x29) {
        depth -= 1;
        if (depth > 0) out.push(b);
      } else if (b === 0x5c) {
        if (this.pos >= this.data.length) break;
        const esc = this.data[this.pos++]!;
        if (esc === 110) out.push(10);
        else if (esc === 114) out.push(13);
        else if (esc === 116) out.push(9);
        else if (esc === 98) out.push(8);
        else if (esc === 102) out.push(12);
        else if (esc === 10) {
          // line continuation
        } else if (esc === 13) {
          if (this.pos < this.data.length && this.data[this.pos] === 10) this.pos += 1;
        } else if (esc >= 48 && esc <= 55) {
          let oct = esc - 48;
          for (let k = 0; k < 2 && this.pos < this.data.length; k += 1) {
            const d = this.data[this.pos]!;
            if (d >= 48 && d <= 55) {
              oct = oct * 8 + (d - 48);
              this.pos += 1;
            } else {
              break;
            }
          }
          out.push(oct & 0xff);
        } else {
          out.push(esc);
        }
      } else if (b === 13) {
        if (this.pos < this.data.length && this.data[this.pos] === 10) this.pos += 1;
        out.push(10);
      } else {
        out.push(b);
      }
    }
    return { kind: "string", bytes: new Uint8Array(out), hex: false };
  }

  readHexString(): { readonly kind: "string"; readonly bytes: Uint8Array; readonly hex: true } {
    this.pos += 1; // skip '<'
    const nibbles: number[] = [];
    while (this.pos < this.data.length) {
      const b = this.data[this.pos++]!;
      if (b === 0x3e) break; // '>'
      if (b >= 48 && b <= 57) nibbles.push(b - 48);
      else if (b >= 65 && b <= 70) nibbles.push(b - 55);
      else if (b >= 97 && b <= 102) nibbles.push(b - 87);
    }
    if (nibbles.length % 2 === 1) {
      nibbles.push(0);
    }
    const bytes = new Uint8Array(nibbles.length / 2);
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = (nibbles[i * 2]! << 4) | nibbles[i * 2 + 1]!;
    }
    return { kind: "string", bytes, hex: true };
  }

  readValue(resolveLength?: (ref: PdfRef) => number | undefined, depth = 0): PdfValue | undefined {
    if (depth > MAX_PDF_DEPTH) {
      throw new Error(`PDF nesting depth exceeds limit (${MAX_PDF_DEPTH})`);
    }
    this.skipWsAndComments();
    if (this.pos >= this.data.length) return undefined;
    const b = this.data[this.pos]!;

    if (b === 0x2f) {
      return this.readName();
    }
    if (b === 0x28) {
      return this.readLiteralString();
    }
    if (b === 0x3c) {
      if (this.pos + 1 < this.data.length && this.data[this.pos + 1] === 0x3c) {
        return this.readDictOrStream(resolveLength, depth);
      }
      return this.readHexString();
    }
    if (b === 0x5b) {
      this.pos += 1;
      const items: PdfValue[] = [];
      while (this.pos < this.data.length) {
        this.skipWsAndComments();
        if (this.peekByte() === 0x5d) {
          this.pos += 1;
          break;
        }
        const item = this.readValue(resolveLength, depth + 1);
        if (item === undefined) break;
        items.push(item);
      }
      return { kind: "array", items };
    }

    const tok = this.readToken();
    if (tok === "null") return null;
    if (tok === "true") return true;
    if (tok === "false") return false;
    if (tok.length === 0) return undefined;

    if (/^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(tok)) {
      const num = Number(tok);
      // Check for indirect reference: "<int> <int> R"
      if (Number.isInteger(num) && num >= 0 && !tok.includes(".")) {
        const saved = this.pos;
        const tok2 = this.readToken();
        if (/^\d+$/.test(tok2)) {
          const tok3 = this.readToken();
          if (tok3 === "R") {
            return { kind: "ref", obj: num, gen: Number(tok2) };
          }
        }
        this.pos = saved;
      }
      return num;
    }

    return undefined;
  }

  private readDictOrStream(
    resolveLength?: (ref: PdfRef) => number | undefined,
    depth = 0,
  ): PdfDict | PdfStream {
    if (depth > MAX_PDF_DEPTH) {
      throw new Error(`PDF nesting depth exceeds limit (${MAX_PDF_DEPTH})`);
    }
    this.pos += 2; // skip '<<'
    const entries: Array<[string, PdfValue]> = [];
    while (this.pos < this.data.length) {
      this.skipWsAndComments();
      if (
        this.pos + 1 < this.data.length &&
        this.data[this.pos] === 0x3e &&
        this.data[this.pos + 1] === 0x3e
      ) {
        this.pos += 2;
        break;
      }
      const keyVal = this.readValue(resolveLength, depth + 1);
      if (
        keyVal === undefined ||
        typeof keyVal !== "object" ||
        keyVal === null ||
        !("kind" in keyVal) ||
        keyVal.kind !== "name"
      ) {
        break;
      }
      const val = this.readValue(resolveLength, depth + 1);
      if (val === undefined) break;
      entries.push([keyVal.value, val]);
    }
    const dict: PdfDict = { kind: "dict", entries };

    const saved = this.pos;
    this.skipWsAndComments();
    if (
      this.pos + 6 <= this.data.length &&
      decodeLatin1(this.data, this.pos, this.pos + 6) === "stream"
    ) {
      let streamStart = this.pos + 6;
      if (this.data[streamStart] === 13 && this.data[streamStart + 1] === 10) {
        streamStart += 2;
      } else if (this.data[streamStart] === 10 || this.data[streamStart] === 13) {
        streamStart += 1;
      }
      let length: number | undefined;
      const lenVal = dictGet(dict, "Length");
      if (typeof lenVal === "number" && Number.isFinite(lenVal) && lenVal >= 0) {
        length = Math.trunc(lenVal);
      } else if (
        lenVal &&
        typeof lenVal === "object" &&
        "kind" in lenVal &&
        lenVal.kind === "ref" &&
        resolveLength
      ) {
        length = resolveLength(lenVal);
      }
      if (
        length !== undefined &&
        Number.isFinite(length) &&
        length >= 0 &&
        streamStart + length <= this.data.length
      ) {
        const streamBytes = this.data.subarray(streamStart, streamStart + length);
        this.pos = streamStart + length;
        this.skipWsAndComments();
        if (decodeLatin1(this.data, this.pos, Math.min(this.pos + 9, this.data.length)) === "endstream") {
          this.pos += 9;
        }
        return { kind: "stream", dict, data: streamBytes };
      }
      const endPos = findBytes(this.data, ENCODED_ENDSTREAM, streamStart);
      if (endPos >= streamStart) {
        let trimEnd = endPos;
        if (trimEnd > streamStart && this.data[trimEnd - 1] === 10) trimEnd -= 1;
        if (trimEnd > streamStart && this.data[trimEnd - 1] === 13) trimEnd -= 1;
        const streamBytes = this.data.subarray(streamStart, trimEnd);
        this.pos = endPos + ENCODED_ENDSTREAM.length;
        return { kind: "stream", dict, data: streamBytes };
      }
    }
    this.pos = saved;
    return dict;
  }
}
