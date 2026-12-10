/** Pure-JS binary, encoding, and chunked `ctx.files` helpers (Box-safe). */

import type { AttachmentRef, Files } from "#flash";

const READ_CHUNK_BYTES = 2 * 1024 * 1024;
const WRITE_CHUNK_BYTES = 256 * 1024;
export const MAX_PDF_INPUT_BYTES = 50 * 1024 * 1024;

/** Encodes ASCII/Latin-1 string bytes (0x00..0xFF) into a `Uint8Array`. */
export function encodeLatin1(text: string): Uint8Array {
  const out = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i += 1) {
    out[i] = text.charCodeAt(i) & 0xff;
  }
  return out;
}

/** Decodes raw bytes as Latin-1 (1 byte = 1 code unit). */
export function decodeLatin1(bytes: Uint8Array, start = 0, end = bytes.length): string {
  const parts: string[] = [];
  const chunkSize = 8192;
  for (let i = start; i < end; i += chunkSize) {
    const limit = Math.min(i + chunkSize, end);
    let s = "";
    for (let j = i; j < limit; j += 1) {
      s += String.fromCharCode(bytes[j]!);
    }
    parts.push(s);
  }
  return parts.join("");
}

/** Encodes a JS string as UTF-8 bytes without `TextEncoder`. */
export function encodeUtf8(text: string): Uint8Array {
  const out: number[] = [];
  for (let i = 0; i < text.length; i += 1) {
    let cp = text.charCodeAt(i);
    if (cp >= 0xd800 && cp <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        cp = 0x10000 + ((cp - 0xd800) << 10) + (next - 0xdc00);
        i += 1;
      }
    }
    if (cp < 0x80) {
      out.push(cp);
    } else if (cp < 0x800) {
      out.push(0xc0 | (cp >> 6), 0x80 | (cp & 0x3f));
    } else if (cp < 0x10000) {
      out.push(0xe0 | (cp >> 12), 0x80 | ((cp >> 6) & 0x3f), 0x80 | (cp & 0x3f));
    } else {
      out.push(
        0xf0 | (cp >> 18),
        0x80 | ((cp >> 12) & 0x3f),
        0x80 | ((cp >> 6) & 0x3f),
        0x80 | (cp & 0x3f),
      );
    }
  }
  return new Uint8Array(out);
}

/** Decodes a PDF string byte slice (UTF-16BE with FE FF BOM, UTF-8, or PDFDocEncoding fallback). */
export function decodePdfTextBytes(bytes: Uint8Array): string {
  if (bytes.length >= 2 && bytes[0] === 0xfe && bytes[1] === 0xff) {
    let out = "";
    for (let i = 2; i + 1 < bytes.length; i += 2) {
      const code = (bytes[i]! << 8) | bytes[i + 1]!;
      out += String.fromCharCode(code);
    }
    return out;
  }
  return decodeLatin1(bytes);
}

/** Encodes a metadata string for PDF Info: printable ASCII (0x20..0x7E) directly, otherwise UTF-16BE with BOM. */
export function encodePdfTextBytes(text: string): Uint8Array {
  let asciiOnly = true;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x20 || code > 0x7e) {
      asciiOnly = false;
      break;
    }
  }
  if (asciiOnly) {
    return encodeLatin1(text);
  }
  const out = new Uint8Array(2 + text.length * 2);
  out[0] = 0xfe;
  out[1] = 0xff;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    out[2 + i * 2] = (code >> 8) & 0xff;
    out[3 + i * 2] = code & 0xff;
  }
  return out;
}

/** Concatenates an array of byte chunks into one `Uint8Array`. */
export function concatBytes(chunks: readonly Uint8Array[]): Uint8Array {
  let total = 0;
  for (const chunk of chunks) {
    total += chunk.length;
  }
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

/** Formats a byte count cleanly for UI metadata. */
export function formatByteSize(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

const MAX_NAME_BYTES = 64;
const RESERVED_STEMS = new Set([
  "con", "prn", "aux", "nul",
  "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9",
  "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
]);

function trimNameEdges(text: string): string {
  return text.replace(/^[.-]+/, "").replace(/[.-]+$/, "");
}

/**
 * The host's files store refuses any name outside `[A-Za-z0-9._-]`, over 64 bytes, with a
 * leading dot or with a Windows device stem, so output names are built to pass that check.
 */
export function hostSafeFileName(stem: string, suffix: string, fallbackStem: string): string {
  const budget = MAX_NAME_BYTES - suffix.length;
  // Decomposing first keeps accented letters readable (Ağustos -> Agustos) instead of dashes.
  const mapped = stem
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .replace(/[^A-Za-z0-9._-]+/g, "-")
    .replace(/-{2,}/g, "-");
  let safe = trimNameEdges(trimNameEdges(mapped).slice(0, budget)) || fallbackStem;
  const deviceStem = `${safe}${suffix}`.split(".")[0]!.toLowerCase();
  if (RESERVED_STEMS.has(deviceStem)) {
    safe = `_${safe}`.slice(0, budget).replace(/[.-]+$/, "");
  }
  return `${safe}${suffix}`;
}

function stripSuffix(name: string, suffix: string): string {
  return name.toLowerCase().endsWith(suffix) ? name.slice(0, name.length - suffix.length) : name;
}

/** Sanitizes a user-supplied output file name so `files.write` and `saveFile` accept it. */
export function sanitizeOutputName(rawName: unknown, fallback: string, ext: string): string {
  const suffix = ext.startsWith(".") ? ext.toLowerCase() : `.${ext.toLowerCase()}`;
  const candidate = typeof rawName === "string" ? rawName.trim() : "";
  return hostSafeFileName(stripSuffix(candidate, suffix), suffix, stripSuffix(fallback, suffix));
}

/** Reads an attached file completely in bounded chunks. */
export async function readAttachmentBytes(files: Files, att: AttachmentRef): Promise<Uint8Array> {
  if (!Number.isFinite(att.sizeBytes) || att.sizeBytes < 0) {
    throw new Error(`Invalid file size for "${att.name}"`);
  }
  if (att.sizeBytes > MAX_PDF_INPUT_BYTES) {
    throw new Error(
      `"${att.name}" (${formatByteSize(att.sizeBytes)}) exceeds the 50 MB offline PDF limit`,
    );
  }
  if (att.sizeBytes <= READ_CHUNK_BYTES) {
    return files.read(att.ref, { offset: 0, length: att.sizeBytes });
  }
  const chunks: Uint8Array[] = [];
  for (let offset = 0; offset < att.sizeBytes; offset += READ_CHUNK_BYTES) {
    const length = Math.min(READ_CHUNK_BYTES, att.sizeBytes - offset);
    const part = await files.read(att.ref, { offset, length });
    if (part.length === 0) {
      break;
    }
    chunks.push(part);
  }
  return concatBytes(chunks);
}

/** Writes bytes to the plugin's sandboxed files folder in bounded chunks. */
export async function writePluginFile(files: Files, path: string, data: Uint8Array): Promise<void> {
  if (data.length === 0) {
    await files.write(path, data, { append: false });
    return;
  }
  for (let offset = 0; offset < data.length; offset += WRITE_CHUNK_BYTES) {
    const end = Math.min(offset + WRITE_CHUNK_BYTES, data.length);
    const slice = data.subarray(offset, end);
    await files.write(path, slice, { append: offset > 0 });
  }
}
