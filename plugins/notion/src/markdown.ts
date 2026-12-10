// Notion-flavored Markdown to CommonMark conversion, escaping, and line-boundary byte truncation.

import { PREVIEW_MARKDOWN_BYTES } from "./limits.ts";

const TRUNCATION_NOTICE = "Open the page in Notion to read the rest";
const FENCE_RE = /^ {0,3}(`{3,}|~{3,})/;

/** Computes UTF-8 byte length without Node `Buffer` or `TextEncoder` for QuickJS box safety. */
export function utf8ByteLength(text: string): number {
  let bytes = 0;
  for (let i = 0; i < text.length; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 0x80) {
      bytes += 1;
    } else if (code < 0x800) {
      bytes += 2;
    } else if (code >= 0xd800 && code <= 0xdbff && i + 1 < text.length) {
      const next = text.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 1;
        continue;
      }
      bytes += 3;
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function sliceToUtf8Bytes(text: string, maxBytes: number): string {
  let bytes = 0;
  let out = "";
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    const chBytes = cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
    if (bytes + chBytes > maxBytes) {
      break;
    }
    bytes += chBytes;
    out += ch;
  }
  return out;
}

function fenceMarker(line: string): { char: string; len: number } | undefined {
  const match = FENCE_RE.exec(line);
  if (!match) {
    return undefined;
  }
  const run = match[1]!;
  return { char: run[0]!, len: run.length };
}

function isClosingFence(line: string, active: { char: string; len: number }): boolean {
  const trimmed = line.replace(/^ {0,3}/, "");
  if (!trimmed.startsWith(active.char)) {
    return false;
  }
  let count = 0;
  while (count < trimmed.length && trimmed[count] === active.char) {
    count += 1;
  }
  return count >= active.len && trimmed.slice(count).trim().length === 0;
}

function readAttr(attrs: string, name: string): string | undefined {
  const dq = new RegExp(`(?:^|\\s)${name}="([^"]*)"`, "i").exec(attrs);
  if (dq) {
    return dq[1];
  }
  const sq = new RegExp(`(?:^|\\s)${name}='([^']*)'`, "i").exec(attrs);
  return sq ? sq[1] : undefined;
}

function isHttpsUrl(url: string | undefined): url is string {
  return url !== undefined && /^https:\/\//i.test(url);
}

function convertPairedTag(tagName: string, attrs: string, inner: string): string {
  const lower = tagName.toLowerCase();
  if (lower === "mention" || lower === "page" || lower === "database") {
    const url = readAttr(attrs, "url");
    if (isHttpsUrl(url)) {
      const label = inner.length > 0 ? inner : readAttr(attrs, "alt") ?? url;
      return `[${label}](${url})`;
    }
    return inner;
  }
  if (lower === "image") {
    return inner;
  }
  return inner;
}

function convertSelfClosingTag(tagName: string, attrs: string): string {
  const lower = tagName.toLowerCase();
  if (lower === "unknown" || lower === "mention" || lower === "page" || lower === "database") {
    const url = readAttr(attrs, "url");
    const alt = readAttr(attrs, "alt") ?? "";
    if (isHttpsUrl(url)) {
      return `[${alt.length > 0 ? alt : "Link"}](${url})`;
    }
    return alt;
  }
  if (lower === "image") {
    return readAttr(attrs, "alt") ?? "";
  }
  return "";
}

function findClosingBackticks(line: string, from: number, tickLen: number): number {
  let pos = from;
  while (pos < line.length) {
    if (line[pos] !== "`") {
      pos += 1;
      continue;
    }
    let runLen = 1;
    while (pos + runLen < line.length && line[pos + runLen] === "`") {
      runLen += 1;
    }
    if (runLen === tickLen) {
      return pos;
    }
    pos += runLen;
  }
  return -1;
}

function consumeInlineCodeSpan(line: string, start: number): { text: string; nextIndex: number } {
  let tickLen = 1;
  while (start + tickLen < line.length && line[start + tickLen] === "`") {
    tickLen += 1;
  }
  const closeAt = findClosingBackticks(line, start + tickLen, tickLen);
  const end = closeAt !== -1 ? closeAt + tickLen : start + tickLen;
  return { text: line.slice(start, end), nextIndex: end };
}

function convertLineOutsideCode(line: string): string {
  let out = "";
  let i = 0;
  while (i < line.length) {
    const ch = line[i]!;
    // Preserve backslash escapes such as `\<tag>`.
    if (ch === "\\" && i + 1 < line.length) {
      out += line.slice(i, i + 2);
      i += 2;
      continue;
    }
    // Preserve inline code spans verbatim.
    if (ch === "`") {
      const span = consumeInlineCodeSpan(line, i);
      out += span.text;
      i = span.nextIndex;
      continue;
    }
    if (ch === "<") {
      const paired = /^<(mention|page|database|image)([^>]*)>([\s\S]*?)<\/\1>/i.exec(line.slice(i));
      if (paired) {
        out += convertPairedTag(paired[1]!, paired[2]!, paired[3]!);
        i += paired[0].length;
        continue;
      }
      const selfClosing = /^<([A-Za-z][A-Za-z0-9-]*)((?:\s[^>]*)?)\/>/.exec(line.slice(i));
      if (selfClosing) {
        out += convertSelfClosingTag(selfClosing[1]!, selfClosing[2]!);
        i += selfClosing[0].length;
        continue;
      }
      const openOrClose = /^<\/?([A-Za-z][A-Za-z0-9-]*)(?:\s[^>]*)?>/.exec(line.slice(i));
      if (openOrClose) {
        i += openOrClose[0].length;
        continue;
      }
    }
    out += ch;
    i += 1;
  }
  return out;
}

/**
 * Converts Notion-flavored Markdown into clean CommonMark for Flash's detail renderer:
 * links `<mention>`, `<page>`, `<database>`, and `<unknown>` tags with `https://` URLs, strips
 * `<image>` wrappers (keeping captions) and structural Notion tags while preserving fenced code,
 * inline code, and backslash-escaped tags.
 */
export function commonMarkFromNotion(notionMd: string): string {
  const lines = notionMd.replace(/\r\n?/g, "\n").split("\n");
  const out: string[] = [];
  let fence: { char: string; len: number } | undefined;

  for (const line of lines) {
    if (fence !== undefined) {
      out.push(line);
      if (isClosingFence(line, fence)) {
        fence = undefined;
      }
      continue;
    }
    const start = fenceMarker(line);
    if (start !== undefined) {
      fence = start;
      out.push(line);
      continue;
    }
    out.push(convertLineOutsideCode(line));
  }

  return out.join("\n").replace(/\n{3,}/g, "\n\n").trim();
}

function escapePlainLineAngles(line: string): string {
  let out = "";
  let i = 0;
  while (i < line.length) {
    const ch = line[i]!;
    if (ch === "\\" && i + 1 < line.length) {
      out += line.slice(i, i + 2);
      i += 2;
      continue;
    }
    if (ch === "`") {
      const span = consumeInlineCodeSpan(line, i);
      out += span.text;
      i = span.nextIndex;
      continue;
    }
    out += ch === "<" ? "\\<" : ch;
    i += 1;
  }
  return out;
}

/**
 * Escapes `<` outside fenced code blocks as `\<` so user-entered Markdown is never parsed as
 * Notion XML tags when creating pages with `markdown_version: "v2"`.
 */
export function notionMarkdownFrom(text: string): string {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const out: string[] = [];
  let fence: { char: string; len: number } | undefined;

  for (const line of lines) {
    if (fence !== undefined) {
      out.push(line);
      if (isClosingFence(line, fence)) {
        fence = undefined;
      }
      continue;
    }
    const start = fenceMarker(line);
    if (start !== undefined) {
      fence = start;
      out.push(line);
      continue;
    }
    out.push(escapePlainLineAngles(line));
  }
  return out.join("\n");
}

/**
 * Cuts Markdown at `PREVIEW_MARKDOWN_BYTES` on a line boundary and appends the Notion notice when
 * cut or when the server flagged `truncated: true`.
 */
export function truncatePreviewMarkdown(
  markdown: string,
  serverTruncated: boolean,
  maxBytes = PREVIEW_MARKDOWN_BYTES,
): string {
  const suffix = `\n\n${TRUNCATION_NOTICE}`;
  const suffixBytes = utf8ByteLength(suffix);
  const totalBytes = utf8ByteLength(markdown);

  if (totalBytes <= maxBytes && !serverTruncated) {
    return markdown;
  }
  if (totalBytes + (markdown.length > 0 ? suffixBytes : utf8ByteLength(TRUNCATION_NOTICE)) <= maxBytes) {
    return markdown.length > 0 ? `${markdown}${suffix}` : TRUNCATION_NOTICE;
  }

  const budget = Math.max(0, maxBytes - suffixBytes);
  const lines = markdown.split("\n");
  const kept: string[] = [];
  let usedBytes = 0;

  for (const line of lines) {
    const addition = (kept.length > 0 ? 1 : 0) + utf8ByteLength(line);
    if (usedBytes + addition > budget) {
      break;
    }
    kept.push(line);
    usedBytes += addition;
  }

  if (kept.length === 0 && budget > 0 && lines.length > 0) {
    kept.push(sliceToUtf8Bytes(lines[0]!, budget));
  }

  const prefix = kept.join("\n").trimEnd();
  return prefix.length > 0 ? `${prefix}${suffix}` : TRUNCATION_NOTICE;
}
