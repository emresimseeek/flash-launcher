// Code-point-aware text chunking up to 15,000 characters in 5,000-character pieces.

/** Google Cloud Translation Basic recommended maximum characters per synchronous request. */
export const CHUNK_MAX_CHARS = 5000;
/** Maximum three chunks allowed inside one query before exceeding the 8.5 s budget. */
export const TEXT_MAX_CHARS = 15_000;
/** Leaves a 1.5 s margin for host IPC and UI updates inside the 10 s host query cap. */
export const TRANSLATE_BUDGET_MS = 8500;

export interface ChunkPart {
  readonly text: string;
  readonly separatorAfter: string;
}

export type ChunkSplitResult =
  | { readonly ok: true; readonly chunks: readonly ChunkPart[]; readonly totalChars: number }
  | { readonly ok: false; readonly totalChars: number };

/** Returns exact Unicode code point count and UTF-16 offset table (index `i` -> UTF-16 offset). */
function buildOffsetTable(text: string): number[] {
  const offsets: number[] = [0];
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const low = text.charCodeAt(i + 1);
      if (low >= 0xdc00 && low <= 0xdfff) {
        i += 1;
      }
    }
    offsets.push(i + 1);
  }
  return offsets;
}

/** Counts Unicode code points in `text`. */
export function codePointLength(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const low = text.charCodeAt(i + 1);
      if (low >= 0xdc00 && low <= 0xdfff) {
        i += 1;
      }
    }
    count += 1;
  }
  return count;
}

/** Returns the UTF-8 encoded byte length of `text` without requiring `TextEncoder`. */
export function utf8ByteLength(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x80) {
      bytes += 1;
    } else if (code < 0x800) {
      bytes += 2;
    } else if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const low = text.charCodeAt(i + 1);
      if (low >= 0xdc00 && low <= 0xdfff) {
        bytes += 4;
        i += 1;
      } else {
        bytes += 3;
      }
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function cpIndexForUtf16(offsets: readonly number[], utf16Pos: number): number {
  let lo = 0;
  let hi = offsets.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const val = offsets[mid]!;
    if (val === utf16Pos) {
      return mid;
    }
    if (val < utf16Pos) {
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return lo;
}

interface SplitPoint {
  readonly chunkEndCp: number;
  readonly nextStartCp: number;
}

function findLastRegexSplit(
  text: string,
  offsets: readonly number[],
  startCp: number,
  limitCp: number,
  pattern: RegExp,
  includeGroup1InChunk: boolean,
): SplitPoint | undefined {
  const startUtf16 = offsets[startCp]!;
  // Scan slightly beyond limitCp so trailing separators starting at/before limitCp match cleanly.
  const scanEndCp = Math.min(offsets.length - 1, limitCp + 16);
  const slice = text.slice(startUtf16, offsets[scanEndCp]!);
  pattern.lastIndex = 0;
  let best: SplitPoint | undefined;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(slice)) !== null) {
    const splitUtf16 = includeGroup1InChunk
      ? startUtf16 + match.index + (match[1]?.length ?? 0)
      : startUtf16 + match.index;
    const nextUtf16 = startUtf16 + match.index + match[0].length;
    const chunkEndCp = cpIndexForUtf16(offsets, splitUtf16);
    const nextStartCp = cpIndexForUtf16(offsets, nextUtf16);
    if (chunkEndCp > startCp && chunkEndCp <= limitCp && nextStartCp > startCp) {
      best = { chunkEndCp, nextStartCp };
    }
    if (match[0].length === 0) {
      pattern.lastIndex += 1;
    }
  }
  return best;
}

function pickSplit(
  text: string,
  offsets: readonly number[],
  startCp: number,
  limitCp: number,
): SplitPoint | undefined {
  return (
    findLastRegexSplit(text, offsets, startCp, limitCp, /\r?\n[ \t]*\r?\n+/g, false) ??
    findLastRegexSplit(text, offsets, startCp, limitCp, /([.!?。？！])(\s+)/g, true) ??
    findLastRegexSplit(text, offsets, startCp, limitCp, /\s+/g, false)
  );
}

/**
 * Splits `text` into chunks of at most 5,000 code points (at most 15,000 total) on paragraph,
 * sentence, or whitespace boundaries, preserving removed separators for exact rejoining.
 */
export function splitIntoChunks(text: string): ChunkSplitResult {
  const offsets = buildOffsetTable(text);
  const totalChars = offsets.length - 1;
  if (totalChars > TEXT_MAX_CHARS) {
    return { ok: false, totalChars };
  }
  if (totalChars === 0) {
    return { ok: true, chunks: [], totalChars: 0 };
  }

  const chunks: ChunkPart[] = [];
  let startCp = 0;
  while (startCp < totalChars) {
    if (totalChars - startCp <= CHUNK_MAX_CHARS) {
      chunks.push({ text: text.slice(offsets[startCp]!), separatorAfter: "" });
      break;
    }
    const limitCp = startCp + CHUNK_MAX_CHARS;
    const split = pickSplit(text, offsets, startCp, limitCp);
    if (split === undefined) {
      return { ok: false, totalChars };
    }
    chunks.push({
      text: text.slice(offsets[startCp]!, offsets[split.chunkEndCp]!),
      separatorAfter: text.slice(offsets[split.chunkEndCp]!, offsets[split.nextStartCp]!),
    });
    startCp = split.nextStartCp;
  }

  return { ok: true, chunks, totalChars };
}

/** Rejoins translated chunk texts using the exact separators retained from `splitIntoChunks`. */
export function joinTranslatedChunks(
  translated: readonly string[],
  chunks: readonly ChunkPart[],
): string {
  let out = "";
  for (let i = 0; i < translated.length; i += 1) {
    out += translated[i]! + (chunks[i]?.separatorAfter ?? "");
  }
  return out;
}
