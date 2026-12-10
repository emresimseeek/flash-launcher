/** Core PDF value types, constructors, and dictionary helpers (Box-safe). */

import { encodePdfTextBytes } from "./bytes.ts";
import type { PdfDocument } from "./pdf-parser.ts";

export const MAX_PDF_DEPTH = 64;

export type PdfValue =
  | null
  | boolean
  | number
  | { readonly kind: "name"; readonly value: string }
  | { readonly kind: "string"; readonly bytes: Uint8Array; readonly hex: boolean }
  | { readonly kind: "array"; readonly items: PdfValue[] }
  | { readonly kind: "dict"; readonly entries: Array<[string, PdfValue]> }
  | { readonly kind: "ref"; readonly obj: number; readonly gen: number }
  | { readonly kind: "stream"; readonly dict: PdfDict; readonly data: Uint8Array };

export type PdfDict = { readonly kind: "dict"; readonly entries: Array<[string, PdfValue]> };
export type PdfArray = { readonly kind: "array"; readonly items: PdfValue[] };
export type PdfRef = { readonly kind: "ref"; readonly obj: number; readonly gen: number };
export type PdfStream = { readonly kind: "stream"; readonly dict: PdfDict; readonly data: Uint8Array };

export interface PdfMetadata {
  readonly title?: string;
  readonly author?: string;
  readonly subject?: string;
  readonly keywords?: string;
  readonly creator?: string;
  readonly producer?: string;
}

export interface ResolvedPage {
  readonly doc: PdfDocument;
  readonly objNum: number;
  readonly dict: PdfDict;
  readonly mediaBox: readonly [number, number, number, number] | undefined;
  readonly cropBox: readonly [number, number, number, number] | undefined;
  readonly rotate: number;
  readonly inheritedResources: PdfValue | undefined;
}

/** One named resource an overlay's operators refer to, such as a font under `/Font`. */
export interface OverlayResource {
  /** Resource category key in the page's `/Resources` (for example `Font` or `ExtGState`). */
  readonly category: string;
  /** Name the overlay's operators use; the caller picks one the page does not already use. */
  readonly name: string;
  /** The resource dictionary, written as a new indirect object. */
  readonly value: PdfDict;
}

/** Content drawn over a page after its own content, in the page's default user space. */
export interface PageOverlay {
  readonly content: Uint8Array;
  readonly resources: readonly OverlayResource[];
}

/** Descriptor for building/rebuilding a PDF from selected pages and optional Info overrides. */
export interface PageWriteSpec {
  readonly page: ResolvedPage;
  readonly overrideRotate?: number;
  readonly overlay?: PageOverlay;
}

export function pdfName(value: string): PdfValue {
  return { kind: "name", value };
}

export function pdfString(bytes: Uint8Array, hex = false): PdfValue {
  return { kind: "string", bytes, hex };
}

/** Encodes a metadata string, using hex representation when UTF-16BE BOM is emitted. */
export function pdfTextString(text: string): PdfValue {
  const encoded = encodePdfTextBytes(text);
  const isUtf16 = encoded.length >= 2 && encoded[0] === 0xfe && encoded[1] === 0xff;
  return pdfString(encoded, isUtf16);
}

export function pdfArray(items: PdfValue[]): PdfArray {
  return { kind: "array", items };
}

export function pdfDict(entries: Array<[string, PdfValue]>): PdfDict {
  return { kind: "dict", entries };
}

export function pdfRef(obj: number, gen = 0): PdfRef {
  return { kind: "ref", obj, gen };
}

export function dictGet(dict: PdfDict, key: string): PdfValue | undefined {
  for (const [k, v] of dict.entries) {
    if (k === key) return v;
  }
  return undefined;
}

export function dictWith(
  dict: PdfDict,
  updates: ReadonlyArray<readonly [string, PdfValue | undefined]>,
): PdfDict {
  const map = new Map<string, PdfValue>();
  for (const [k, v] of dict.entries) {
    map.set(k, v);
  }
  for (const [k, v] of updates) {
    if (v === undefined) {
      map.delete(k);
    } else {
      map.set(k, v);
    }
  }
  return { kind: "dict", entries: Array.from(map.entries()) };
}

export function isWhitespace(b: number): boolean {
  return b === 0 || b === 9 || b === 10 || b === 12 || b === 13 || b === 32;
}

export function isDelimiter(b: number): boolean {
  return (
    b === 0x28 || // (
    b === 0x29 || // )
    b === 0x3c || // <
    b === 0x3e || // >
    b === 0x5b || // [
    b === 0x5d || // ]
    b === 0x7b || // {
    b === 0x7d || // }
    b === 0x2f || // /
    b === 0x25 // %
  );
}
