import { normalizeDomain, normalizeUrl } from "./protocol.js";

export const MAX_MARKDOWN_BYTES = 16 * 1024;

export const DEFAULT_SENSITIVE_DOMAINS = Object.freeze([
  // Password managers & secret vaults
  "1password.com",
  "bitwarden.com",
  "lastpass.com",
  "dashlane.com",
  "nordpass.com",
  "keepersecurity.com",
  "roboform.com",
  "protonpass.proton.me",
  "pass.proton.me",
  "keepassxc.org",
  // Identity, SSO, and authentication providers
  "accounts.google.com",
  "myaccount.google.com",
  "login.microsoftonline.com",
  "login.live.com",
  "account.live.com",
  "appleid.apple.com",
  "id.apple.com",
  "auth0.com",
  "okta.com",
  "duo.com",
  "duosecurity.com",
  "onelogin.com",
  "pingidentity.com",
  // Banking, brokerage, and payment portals
  "paypal.com",
  "stripe.com",
  "chase.com",
  "bankofamerica.com",
  "wellsfargo.com",
  "citi.com",
  "citibank.com",
  "capitalone.com",
  "americanexpress.com",
  "discover.com",
  "usbank.com",
  "pnc.com",
  "schwab.com",
  "fidelity.com",
  "vanguard.com",
  "hsbc.com",
  "barclays.co.uk",
  "monzo.com",
  "revolut.com",
  "wise.com",
  "mercury.com",
  "brex.com",
  "coinbase.com",
  "kraken.com",
  "binance.com",
]);

const SENSITIVE_HOST_PREFIXES = Object.freeze([
  "login.",
  "signin.",
  "sign-in.",
  "auth.",
  "sso.",
  "oauth.",
  "accounts.",
  "vault.",
  "banking.",
  "onlinebanking.",
  "netbanking.",
  "checkout.",
  "billing.",
  "payments.",
]);

const VOID_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

const RAW_SKIP_TAGS = new Set([
  "script",
  "style",
  "noscript",
  "template",
  "title",
  "head",
  "iframe",
  "object",
  "embed",
  "svg",
  "canvas",
  "audio",
  "video",
  "textarea",
  "select",
  "option",
]);

const BLOCK_TAGS = new Set([
  "address",
  "article",
  "aside",
  "blockquote",
  "dd",
  "details",
  "dialog",
  "div",
  "dl",
  "dt",
  "fieldset",
  "figcaption",
  "figure",
  "footer",
  "form",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "header",
  "hr",
  "li",
  "main",
  "nav",
  "ol",
  "p",
  "pre",
  "section",
  "table",
  "tbody",
  "thead",
  "tfoot",
  "tr",
  "ul",
]);

const NAMED_ENTITIES = Object.freeze({
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: " ",
  mdash: "\u2014",
  ndash: "\u2013",
  hellip: "\u2026",
  copy: "\u00A9",
});

function domainMatches(hostname, ruleDomain) {
  return hostname === ruleDomain || hostname.endsWith(`.${ruleDomain}`);
}

export function isSensitiveDomain(hostname, extraSensitiveDomains = []) {
  const host = normalizeDomain(hostname);
  if (!host) {
    return true;
  }

  for (const domain of DEFAULT_SENSITIVE_DOMAINS) {
    if (domainMatches(host, domain)) {
      return true;
    }
  }

  for (const prefix of SENSITIVE_HOST_PREFIXES) {
    if (host.startsWith(prefix)) {
      return true;
    }
  }

  if (host.endsWith(".bank")) {
    return true;
  }

  if (Array.isArray(extraSensitiveDomains)) {
    for (const raw of extraSensitiveDomains) {
      const normalized = normalizeDomain(raw);
      if (normalized && domainMatches(host, normalized)) {
        return true;
      }
    }
  }

  return false;
}

export function checkTabExtractionPolicy({
  url,
  incognito = false,
  allowIncognito = false,
  sensitiveDomains = [],
} = {}) {
  if (incognito && !allowIncognito) {
    return { allowed: false, blockedReason: "incognito" };
  }

  const parsed = normalizeUrl(url);
  if (!parsed) {
    return { allowed: false, blockedReason: "internal_scheme" };
  }

  if (isSensitiveDomain(parsed.hostname, sensitiveDomains)) {
    return { allowed: false, blockedReason: "sensitive_domain" };
  }

  return { allowed: true, blockedReason: null };
}

export function truncateUtf8(text, maxBytes = MAX_MARKDOWN_BYTES) {
  const input = typeof text === "string" ? text : "";
  if (maxBytes <= 0) {
    return "";
  }
  const encoder = new TextEncoder();
  const encoded = encoder.encode(input);
  if (encoded.byteLength <= maxBytes) {
    return input;
  }

  // Walk back to a valid UTF-8 leading byte boundary so multi-byte characters stay intact.
  let end = maxBytes;
  while (end > 0 && (encoded[end] & 0xc0) === 0x80) {
    end -= 1;
  }
  const decoder = new TextDecoder("utf-8", { fatal: false });
  return decoder.decode(encoded.subarray(0, end)).trimEnd();
}

export function decodeHtmlEntities(input) {
  if (typeof input !== "string" || !input.includes("&")) {
    return input || "";
  }
  return input.replace(/&(#x?[0-9a-fA-F]+|[a-zA-Z]+);/g, (match, entity) => {
    if (entity[0] === "#") {
      const isHex = entity[1] === "x" || entity[1] === "X";
      const codePoint = Number.parseInt(
        isHex ? entity.slice(2) : entity.slice(1),
        isHex ? 16 : 10,
      );
      if (Number.isFinite(codePoint) && codePoint > 0 && codePoint <= 0x10ffff) {
        try {
          return String.fromCodePoint(codePoint);
        } catch {
          return match;
        }
      }
      return match;
    }
    const lower = entity.toLowerCase();
    return Object.prototype.hasOwnProperty.call(NAMED_ENTITIES, lower)
      ? NAMED_ENTITIES[lower]
      : match;
  });
}

function parseAttributes(attrSource) {
  const attrs = new Map();
  if (!attrSource) {
    return attrs;
  }
  const attrRe = /([a-zA-Z_:][a-zA-Z0-9_.:-]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
  let match;
  while ((match = attrRe.exec(attrSource)) !== null) {
    const name = match[1].toLowerCase();
    const value = match[2] ?? match[3] ?? match[4] ?? "";
    attrs.set(name, value);
  }
  return attrs;
}

function isSensitiveElement(tagName, attrs) {
  if (attrs.has("data-sensitive")) {
    const val = (attrs.get("data-sensitive") || "").trim().toLowerCase();
    if (val !== "false" && val !== "0") {
      return true;
    }
  }
  if (attrs.has("hidden")) {
    return true;
  }
  if ((attrs.get("aria-hidden") || "").trim().toLowerCase() === "true") {
    return true;
  }

  const autocomplete = (attrs.get("autocomplete") || "").trim().toLowerCase();
  if (
    autocomplete.startsWith("cc-") ||
    autocomplete === "current-password" ||
    autocomplete === "new-password" ||
    autocomplete === "one-time-code"
  ) {
    return true;
  }

  if (tagName === "input") {
    // Never extract values or markup from any form inputs (especially password/hidden/cc-*).
    return true;
  }

  return false;
}

function sanitizeHref(rawHref) {
  if (!rawHref) {
    return null;
  }
  const trimmed = decodeHtmlEntities(rawHref).trim();
  if (!trimmed) {
    return null;
  }
  if (trimmed.startsWith("http://") || trimmed.startsWith("https://")) {
    return trimmed;
  }
  return null;
}

export function finalizeMarkdown(raw, maxBytes = MAX_MARKDOWN_BYTES) {
  if (typeof raw !== "string") {
    return "";
  }
  const normalized = raw
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trimEnd())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  return truncateUtf8(normalized, maxBytes);
}

export function extractMarkdownFromHtml(html, { maxBytes = MAX_MARKDOWN_BYTES } = {}) {
  if (typeof html !== "string" || html.trim() === "") {
    return "";
  }

  const len = html.length;
  let pos = 0;
  const parts = [];
  const skipStack = [];
  const linkStack = [];
  let inPre = false;
  let inInlineCode = false;

  while (pos < len) {
    const lt = html.indexOf("<", pos);
    if (lt === -1) {
      if (skipStack.length === 0) {
        const text = decodeHtmlEntities(html.slice(pos));
        parts.push(inPre ? text : text.replace(/\s+/g, " "));
      }
      break;
    }

    if (lt > pos && skipStack.length === 0) {
      const text = decodeHtmlEntities(html.slice(pos, lt));
      parts.push(inPre ? text : text.replace(/\s+/g, " "));
    }

    // HTML comments
    if (html.startsWith("<!--", lt)) {
      const endComment = html.indexOf("-->", lt + 4);
      pos = endComment === -1 ? len : endComment + 3;
      continue;
    }

    // Doctype / declarations
    if (html.startsWith("<!", lt) || html.startsWith("<?", lt)) {
      const gt = html.indexOf(">", lt + 2);
      pos = gt === -1 ? len : gt + 1;
      continue;
    }

    const gt = html.indexOf(">", lt + 1);
    if (gt === -1) {
      break;
    }

    const rawTag = html.slice(lt + 1, gt).trim();
    pos = gt + 1;
    if (!rawTag) {
      continue;
    }

    const isClosing = rawTag.startsWith("/");
    const isSelfClosing = rawTag.endsWith("/");
    const tagBody = rawTag
      .slice(isClosing ? 1 : 0, isSelfClosing ? rawTag.length - 1 : rawTag.length)
      .trim();

    const spaceIdx = tagBody.search(/\s/);
    const tagName = (spaceIdx === -1 ? tagBody : tagBody.slice(0, spaceIdx)).toLowerCase();
    const attrSource = spaceIdx === -1 ? "" : tagBody.slice(spaceIdx + 1);

    if (!tagName || !/^[a-z0-9-]+$/.test(tagName)) {
      continue;
    }

    if (skipStack.length > 0) {
      const top = skipStack[skipStack.length - 1];
      if (isClosing && tagName === top) {
        skipStack.pop();
      } else if (!isClosing && !isSelfClosing && !VOID_TAGS.has(tagName) && tagName === top) {
        // Track nested same-name container tags inside a skipped subtree (e.g. nested <div data-sensitive>).
        skipStack.push(tagName);
      }
      continue;
    }

    if (isClosing) {
      if (tagName === "pre") {
        inPre = false;
        parts.push("\n```\n\n");
      } else if (tagName === "code" && !inPre && inInlineCode) {
        inInlineCode = false;
        parts.push("`");
      } else if ((tagName === "strong" || tagName === "b") && !inPre) {
        parts.push("**");
      } else if ((tagName === "em" || tagName === "i") && !inPre) {
        parts.push("*");
      } else if (tagName === "a") {
        const href = linkStack.pop();
        if (href) {
          parts.push(`](${href})`);
        }
      } else if (tagName === "td" || tagName === "th") {
        parts.push(" | ");
      } else if (BLOCK_TAGS.has(tagName)) {
        parts.push("\n");
      }
      continue;
    }

    const attrs = parseAttributes(attrSource);
    const shouldSkip = RAW_SKIP_TAGS.has(tagName) || isSensitiveElement(tagName, attrs);

    if (shouldSkip) {
      // For raw text tags like <script> / <style>, jump directly to their matching close tag.
      if (tagName === "script" || tagName === "style" || tagName === "noscript") {
        const closeRe = new RegExp(`</${tagName}\\s*>`, "i");
        const rest = html.slice(pos);
        const match = closeRe.exec(rest);
        pos = match ? pos + match.index + match[0].length : len;
      } else if (!isSelfClosing && !VOID_TAGS.has(tagName)) {
        skipStack.push(tagName);
      }
      continue;
    }

    if (tagName === "br") {
      parts.push("\n");
    } else if (tagName === "hr") {
      parts.push("\n\n---\n\n");
    } else if (/^h[1-6]$/.test(tagName)) {
      const level = Number(tagName[1]);
      parts.push(`\n\n${"#".repeat(level)} `);
    } else if (tagName === "li") {
      parts.push("\n- ");
    } else if (tagName === "blockquote") {
      parts.push("\n> ");
    } else if (tagName === "pre") {
      inPre = true;
      parts.push("\n\n```\n");
    } else if (tagName === "code" && !inPre) {
      inInlineCode = true;
      parts.push("`");
    } else if ((tagName === "strong" || tagName === "b") && !inPre) {
      parts.push("**");
    } else if ((tagName === "em" || tagName === "i") && !inPre) {
      parts.push("*");
    } else if (tagName === "a") {
      const href = sanitizeHref(attrs.get("href"));
      if (href) {
        parts.push("[");
        linkStack.push(href);
      } else {
        linkStack.push(null);
      }
    } else if (BLOCK_TAGS.has(tagName)) {
      parts.push("\n\n");
    }
  }

  return finalizeMarkdown(parts.join(""), maxBytes);
}

export function extractMarkdownFromDocument(doc, { maxBytes = MAX_MARKDOWN_BYTES } = {}) {
  if (!doc) {
    return "";
  }
  const root =
    (typeof doc.querySelector === "function" &&
      (doc.querySelector("main") || doc.querySelector("article"))) ||
    doc.body ||
    doc.documentElement;
  if (!root || typeof root.innerHTML !== "string") {
    return "";
  }
  return extractMarkdownFromHtml(root.innerHTML, { maxBytes });
}

/**
 * Self-contained function executed inside the active tab via `scripting.executeScript`.
 * Must NOT reference module-scoped imports or closures because browsers serialize it
 * with `Function.prototype.toString()`.
 */
export function extractPageInTab(maxBytes = 16384) {
  const SENSITIVE_SELECTOR = [
    "script",
    "style",
    "noscript",
    "template",
    "iframe",
    "object",
    "embed",
    "svg",
    "canvas",
    "audio",
    "video",
    'input[type="password"]',
    'input[type="hidden"]',
    'input[autocomplete^="cc-"]',
    '[autocomplete^="cc-"]',
    '[autocomplete="current-password"]',
    '[autocomplete="new-password"]',
    '[autocomplete="one-time-code"]',
    "input",
    "textarea",
    "select",
    "[data-sensitive]",
    "[hidden]",
    '[aria-hidden="true"]',
  ].join(", ");

  const ALWAYS_STRIP_TAGS = new Set([
    "script",
    "style",
    "noscript",
    "template",
    "iframe",
    "object",
    "embed",
    "svg",
    "canvas",
    "audio",
    "video",
    "input",
    "textarea",
    "select",
  ]);

  const root =
    document.querySelector("main") ||
    document.querySelector("article") ||
    document.body ||
    document.documentElement;
  if (!root) {
    return "";
  }

  const clone = root.cloneNode(true);
  if (typeof clone.querySelectorAll === "function") {
    for (const el of clone.querySelectorAll(SENSITIVE_SELECTOR)) {
      const tag = (el.tagName || "").toLowerCase();
      const hasAttr = (name) =>
        typeof el.hasAttribute === "function"
          ? el.hasAttribute(name)
          : Boolean(el.getAttribute && el.getAttribute(name) !== null);
      const getAttr = (name) =>
        ((el.getAttribute && el.getAttribute(name)) || "").trim().toLowerCase();
      const ac = getAttr("autocomplete");
      const alwaysStrip =
        ALWAYS_STRIP_TAGS.has(tag) ||
        hasAttr("hidden") ||
        getAttr("aria-hidden") === "true" ||
        ac.startsWith("cc-") ||
        ac === "current-password" ||
        ac === "new-password" ||
        ac === "one-time-code";
      const ds = getAttr("data-sensitive");
      if (!alwaysStrip && (ds === "false" || ds === "0")) {
        continue;
      }
      el.remove();
    }
  }

  const out = [];
  const walk = (node, inPre) => {
    if (!node) {
      return;
    }
    if (node.nodeType === 3) {
      const value = node.nodeValue || "";
      out.push(inPre ? value : value.replace(/\s+/g, " "));
      return;
    }
    if (node.nodeType !== 1) {
      return;
    }

    const tag = (node.tagName || "").toLowerCase();
    if (tag === "br") {
      out.push("\n");
      return;
    }
    if (tag === "hr") {
      out.push("\n\n---\n\n");
      return;
    }
    if (/^h[1-6]$/.test(tag)) {
      out.push(`\n\n${"#".repeat(Number(tag[1]))} `);
      for (const child of node.childNodes) walk(child, false);
      out.push("\n");
      return;
    }
    if (tag === "pre") {
      out.push("\n\n```\n");
      for (const child of node.childNodes) walk(child, true);
      out.push("\n```\n\n");
      return;
    }
    if (tag === "code" && !inPre) {
      out.push("`");
      for (const child of node.childNodes) walk(child, false);
      out.push("`");
      return;
    }
    if (tag === "li") {
      out.push("\n- ");
      for (const child of node.childNodes) walk(child, false);
      out.push("\n");
      return;
    }
    if (tag === "blockquote") {
      out.push("\n> ");
      for (const child of node.childNodes) walk(child, false);
      out.push("\n");
      return;
    }
    if (tag === "a") {
      const href = node.getAttribute ? node.getAttribute("href") || "" : "";
      const safeHref =
        href.startsWith("http://") || href.startsWith("https://") ? href : null;
      if (safeHref) out.push("[");
      for (const child of node.childNodes) walk(child, false);
      if (safeHref) out.push(`](${safeHref})`);
      return;
    }

    const isBlock =
      tag === "p" ||
      tag === "div" ||
      tag === "section" ||
      tag === "article" ||
      tag === "main" ||
      tag === "header" ||
      tag === "footer" ||
      tag === "tr" ||
      tag === "ul" ||
      tag === "ol" ||
      tag === "table";

    if (isBlock) out.push("\n\n");
    for (const child of node.childNodes) walk(child, inPre);
    if (isBlock) out.push("\n");
  };

  walk(clone, false);

  const normalized = out
    .join("")
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.replace(/[ \t]+/g, " ").trimEnd())
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();

  const limit = Number.isFinite(maxBytes) && maxBytes > 0 ? maxBytes : 16384;
  const encoder = new TextEncoder();
  const bytes = encoder.encode(normalized);
  if (bytes.byteLength <= limit) {
    return normalized;
  }
  let end = limit;
  while (end > 0 && (bytes[end] & 0xc0) === 0x80) {
    end -= 1;
  }
  return new TextDecoder("utf-8", { fatal: false })
    .decode(bytes.subarray(0, end))
    .trimEnd();
}
