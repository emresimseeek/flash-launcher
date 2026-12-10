/** Pure-JS PDF content-stream text extractor (Box-safe). */

import { decodePdfTextBytes } from "./bytes.ts";
import { PdfScanner } from "./pdf-scanner.ts";
import { dictGet, type PdfStream, type PdfValue, type ResolvedPage } from "./pdf-types.ts";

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
  for (const sVal of streamRefs) {
    const stream = sVal as PdfStream;
    let decoded: Uint8Array;
    try {
      decoded = page.doc.decodeStreamData(stream);
    } catch {
      continue;
    }
    const text = extractTextOperators(decoded);
    if (text.length > 0) lines.push(text);
  }
  return lines.join("\n").trim();
}

export function extractTextOperators(contentBytes: Uint8Array): string {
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
      const s = decodePdfTextBytes(val.bytes);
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
    if (tok === "BT") {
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
