/** Pure-JS PDF content-stream text extractor (Box-safe). */

import { decodePdfTextBytes } from "./bytes.ts";
import { MAX_CMAP_BYTES, parseToUnicodeCMap } from "./pdf-cmap.ts";
import type { PdfDocument } from "./pdf-parser.ts";
import { PdfScanner } from "./pdf-scanner.ts";
import { dictGet, type PdfDict, type PdfStream, type PdfValue, type ResolvedPage } from "./pdf-types.ts";

/** Decodes the bytes a text operator shows with one font into Unicode text. */
export type FontDecoder = (bytes: Uint8Array) => string;

/** Finds the decoder for a font resource name, or undefined when the font needs none. */
export type FontDecoderLookup = (fontName: string) => FontDecoder | undefined;

// Deep enough for real content streams; a deeper q nesting only loses the font a later Q would restore.
const MAX_SAVED_STATES = 256;

// One parse per font object: the parser caches objects, so every page that uses a font sees the same instance.
const decoderCache = new WeakMap<PdfDict, FontDecoder | null>();

function isDict(val: PdfValue | undefined): val is PdfDict {
  return val !== undefined && val !== null && typeof val === "object" && val.kind === "dict";
}

function fontDecoder(doc: PdfDocument, font: PdfDict): FontDecoder | undefined {
  const cached = decoderCache.get(font);
  if (cached !== undefined) return cached ?? undefined;
  let decoder: FontDecoder | null = null;
  const toUnicode = doc.resolve(dictGet(font, "ToUnicode"));
  if (toUnicode !== undefined && toUnicode !== null && typeof toUnicode === "object" && toUnicode.kind === "stream") {
    if (toUnicode.data.length <= MAX_CMAP_BYTES) {
      try {
        decoder = parseToUnicodeCMap(doc.decodeStreamData(toUnicode))?.decode ?? null;
      } catch {
        decoder = null;
      }
    }
  }
  decoderCache.set(font, decoder);
  return decoder ?? undefined;
}

/** Looks fonts up in the page's resources, its own or those it inherits from the page tree. */
function pageFontDecoders(page: ResolvedPage): FontDecoderLookup {
  const doc = page.doc;
  const resources = doc.resolve(dictGet(page.dict, "Resources") ?? page.inheritedResources);
  const fonts = isDict(resources) ? doc.resolve(dictGet(resources, "Font")) : undefined;
  return (fontName) => {
    if (!isDict(fonts)) return undefined;
    const font = doc.resolve(dictGet(fonts, fontName));
    return isDict(font) ? fontDecoder(doc, font) : undefined;
  };
}

/** Extracts readable text from a PDF page's `/Contents` stream(s). */
export function extractPageText(page: ResolvedPage): string {
  const contentsVal = dictGet(page.dict, "Contents");
  if (contentsVal === undefined) return "";

  const streamRefs: PdfValue[] = [];
  const resolved = page.doc.resolve(contentsVal);
  if (resolved && typeof resolved === "object" && "kind" in resolved) {
    if (resolved.kind === "stream") {
      streamRefs.push(resolved);
    } else if (resolved.kind === "array") {
      for (const item of resolved.items) {
        const s = page.doc.resolve(item);
        if (s && typeof s === "object" && "kind" in s && s.kind === "stream") {
          streamRefs.push(s);
        }
      }
    }
  }

  const lines: string[] = [];
  // The streams of one page run as one, so a font set in one stream still applies in the next.
  const state: TextState = { font: undefined, saved: [] };
  const fonts = pageFontDecoders(page);
  for (const sVal of streamRefs) {
    const stream = sVal as PdfStream;
    let decoded: Uint8Array;
    try {
      decoded = page.doc.decodeStreamData(stream);
    } catch {
      continue;
    }
    const text = extractWithState(decoded, fonts, state);
    if (text.length > 0) lines.push(text);
  }
  return lines.join("\n").trim();
}

interface TextState {
  font: FontDecoder | undefined;
  readonly saved: Array<FontDecoder | undefined>;
}

/**
 * Extracts the text a content stream shows. With `fonts`, strings shown in a font that has a ToUnicode map
 * are decoded through it; other strings are read as PDF text bytes.
 */
export function extractTextOperators(contentBytes: Uint8Array, fonts?: FontDecoderLookup): string {
  return extractWithState(contentBytes, fonts, { font: undefined, saved: [] });
}

function extractWithState(contentBytes: Uint8Array, fonts: FontDecoderLookup | undefined, state: TextState): string {
  const scanner = new PdfScanner(contentBytes, 0);
  const stack: PdfValue[] = [];
  const out: string[] = [];
  let inText = false;
  let textY = 0;

  const pushNewline = (): void => {
    if (out.length > 0 && out[out.length - 1] !== "\n") {
      out.push("\n");
    }
  };

  const pushSpace = (): void => {
    if (out.length > 0 && !out[out.length - 1]!.endsWith(" ") && out[out.length - 1] !== "\n") {
      out.push(" ");
    }
  };

  const pushString = (val: PdfValue): void => {
    if (val && typeof val === "object" && "kind" in val && val.kind === "string") {
      const s = state.font === undefined ? decodePdfTextBytes(val.bytes) : state.font(val.bytes);
      if (s.length > 0) out.push(s);
    }
  };

  while (scanner.pos < contentBytes.length) {
    scanner.skipWsAndComments();
    if (scanner.pos >= contentBytes.length) break;
    const b = scanner.peekByte();

    if (b === 0x28 || b === 0x3c || b === 0x5b || b === 0x2f) {
      const v = scanner.readValue();
      if (v !== undefined) stack.push(v);
      continue;
    }

    const tok = scanner.readToken();
    if (tok.length === 0) {
      scanner.pos += 1;
      continue;
    }
    if (/^[+-]?(?:\d+\.?\d*|\.\d+)$/.test(tok)) {
      stack.push(Number(tok));
      continue;
    }
    // The font is part of the graphics state, so it can be set outside BT and q/Q save and restore it.
    if (tok === "Tf") {
      stack.pop();
      const name = stack.pop();
      if (name !== undefined && name !== null && typeof name === "object" && name.kind === "name") {
        state.font = fonts?.(name.value);
      }
      stack.length = 0;
    } else if (tok === "q") {
      if (state.saved.length < MAX_SAVED_STATES) state.saved.push(state.font);
      stack.length = 0;
    } else if (tok === "Q") {
      if (state.saved.length > 0) state.font = state.saved.pop();
      stack.length = 0;
    } else if (tok === "BT") {
      inText = true;
      textY = 0;
      stack.length = 0;
    } else if (tok === "ET") {
      inText = false;
      pushNewline();
      stack.length = 0;
    } else if (inText && (tok === "Tj" || tok === "'" || tok === "\"")) {
      if (tok === "'" || tok === "\"") {
        pushNewline();
      }
      const arg = stack.pop();
      if (arg !== undefined) pushString(arg);
      stack.length = 0;
    } else if (inText && tok === "TJ") {
      const arr = stack.pop();
      if (arr && typeof arr === "object" && "kind" in arr && arr.kind === "array") {
        for (const item of arr.items) {
          if (typeof item === "number") {
            if (item <= -180) {
              pushSpace();
            }
          } else {
            pushString(item);
          }
        }
      }
      stack.length = 0;
    } else if (inText && (tok === "Td" || tok === "TD")) {
      const tyVal = stack.pop();
      const txVal = stack.pop();
      const ty = typeof tyVal === "number" ? tyVal : 0;
      const tx = typeof txVal === "number" ? txVal : 0;
      if (ty !== 0) {
        pushNewline();
        textY += ty;
      } else if (Math.abs(tx) > 0) {
        pushSpace();
      }
      stack.length = 0;
    } else if (inText && tok === "T*") {
      pushNewline();
      stack.length = 0;
    } else if (inText && tok === "Tm") {
      const yVal = stack.pop();
      if (typeof yVal === "number") {
        if (yVal !== textY) {
          pushNewline();
        }
        textY = yVal;
      }
      stack.length = 0;
    } else {
      stack.length = 0;
    }
  }

  return out.join("").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
}
