export const HOST_NAME = "app.flashlauncher.browser";
export const EXTENSION_VERSION = "0.1.9";

export const FOCUS_RULE_ID_BASE = 10000;
export const FOCUS_RULE_ID_MAX = 19999;
export const MAX_FOCUS_DOMAINS = 256;
export const MAX_SNAPSHOT_TABS = 500;
export const BLOCKED_PAGE_PATH = "/src/blocked.html";

export const PROTECTED_SCHEME_FILTERS = Object.freeze([
  "|chrome-extension://",
  "|moz-extension://",
  "|safari-web-extension://",
  "|about:",
  "|chrome://",
]);

export const VALID_MATCH_MODES = Object.freeze(["exact", "origin_path", "host"]);
export const VALID_FOCUS_MODES = Object.freeze(["block", "allow"]);
export const VALID_RPC_TYPES = Object.freeze([
  "ping",
  "get_active_tab",
  "list_tabs",
  "focus_or_open_tab",
  "focus_tab",
  "set_focus_rules",
]);

const HTTP_SCHEMES = new Set(["http:", "https:"]);
const DOMAIN_LABEL_RE = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

export function isInternalOrBlockedScheme(rawUrl) {
  if (typeof rawUrl !== "string" || rawUrl.trim() === "") {
    return true;
  }
  try {
    const parsed = new URL(rawUrl.trim());
    return !HTTP_SCHEMES.has(parsed.protocol.toLowerCase());
  } catch {
    return true;
  }
}

export function normalizeDomain(raw) {
  if (typeof raw !== "string") {
    return null;
  }
  let value = raw.trim().toLowerCase();
  if (!value) {
    return null;
  }

  // Reject explicit non-HTTP(S) schemes such as chrome://, about:, chrome-extension://.
  if (/^[a-z][a-z0-9+.-]*:/i.test(value)) {
    try {
      const parsed = new URL(value);
      if (!HTTP_SCHEMES.has(parsed.protocol.toLowerCase())) {
        return null;
      }
      value = parsed.hostname.toLowerCase();
    } catch {
      return null;
    }
  } else {
    // Strip wildcard prefix, path, query, hash, userinfo, and port.
    value = value.replace(/^\*+\./, "");
    const slashIdx = value.search(/[/?#]/);
    if (slashIdx !== -1) {
      value = value.slice(0, slashIdx);
    }
    const atIdx = value.lastIndexOf("@");
    if (atIdx !== -1) {
      value = value.slice(atIdx + 1);
    }
    const colonIdx = value.indexOf(":");
    if (colonIdx !== -1) {
      value = value.slice(0, colonIdx);
    }
  }

  value = value.replace(/^\.+|\.+$/g, "");
  if (!value || value.length > 253) {
    return null;
  }

  // Reject raw IPv6 brackets or malformed hostnames.
  if (value.includes("[") || value.includes("]") || value.includes(" ")) {
    return null;
  }

  const labels = value.split(".");
  if (labels.length < 2 && value !== "localhost") {
    return null;
  }
  for (const label of labels) {
    if (!DOMAIN_LABEL_RE.test(label)) {
      return null;
    }
  }
  return value;
}

export function normalizeDomainList(domains, max = MAX_FOCUS_DOMAINS) {
  if (!Array.isArray(domains)) {
    return [];
  }
  const seen = new Set();
  const out = [];
  for (const raw of domains) {
    const normalized = normalizeDomain(raw);
    if (!normalized || seen.has(normalized)) {
      continue;
    }
    seen.add(normalized);
    out.push(normalized);
    if (out.length >= max) {
      break;
    }
  }
  return out;
}

export function normalizeUrl(rawUrl) {
  if (typeof rawUrl !== "string" || rawUrl.trim() === "") {
    return null;
  }
  let parsed;
  try {
    parsed = new URL(rawUrl.trim());
  } catch {
    return null;
  }

  const protocol = parsed.protocol.toLowerCase();
  if (!HTTP_SCHEMES.has(protocol)) {
    return null;
  }

  const hostname = parsed.hostname.toLowerCase().replace(/\.+$/, "");
  if (!hostname) {
    return null;
  }

  let port = parsed.port || "";
  if ((protocol === "http:" && port === "80") || (protocol === "https:" && port === "443")) {
    port = "";
  }

  const hostKey = port ? `${hostname}:${port}` : hostname;
  const origin = `${protocol}//${hostKey}`;

  let pathname = parsed.pathname || "/";
  if (pathname.length > 1) {
    pathname = pathname.replace(/\/+$/, "") || "/";
  }

  const search = parsed.search || "";
  const hash = parsed.hash || "";

  return {
    protocol,
    hostname,
    port,
    hostKey,
    origin,
    pathname,
    search,
    hash,
    normalizedOriginPath: `${origin}${pathname}`,
    normalizedExact: `${origin}${pathname}${search}${hash}`,
  };
}

export function matchUrl(candidateUrl, targetUrl, matchMode = "origin_path") {
  const mode = VALID_MATCH_MODES.includes(matchMode) ? matchMode : "origin_path";
  const a = normalizeUrl(candidateUrl);
  const b = normalizeUrl(targetUrl);
  if (!a || !b) {
    return false;
  }

  switch (mode) {
    case "exact":
      return (
        a.origin === b.origin &&
        a.pathname === b.pathname &&
        a.search === b.search &&
        a.hash === b.hash
      );
    case "origin_path":
      return a.origin === b.origin && a.pathname === b.pathname;
    case "host":
      return a.hostKey === b.hostKey;
    default:
      return false;
  }
}

export function findBestMatchingTab(
  tabs,
  targetUrl,
  matchMode = "origin_path",
  { allowIncognito = false } = {},
) {
  if (!Array.isArray(tabs) || tabs.length === 0) {
    return null;
  }
  const matches = tabs.filter((tab) => {
    if (!tab || typeof tab.url !== "string") {
      return false;
    }
    if (tab.incognito && !allowIncognito) {
      return false;
    }
    return matchUrl(tab.url, targetUrl, matchMode);
  });

  if (matches.length === 0) {
    return null;
  }

  // Prefer an already-active tab when multiple tabs match the target URL.
  const activeMatch = matches.find((tab) => tab.active);
  return activeMatch || matches[0];
}

export function isFlashFocusRuleId(id) {
  return Number.isInteger(id) && id >= FOCUS_RULE_ID_BASE && id <= FOCUS_RULE_ID_MAX;
}

export function buildFocusRules({
  active = false,
  mode = "block",
  domains = [],
  blockedPagePath = BLOCKED_PAGE_PATH,
} = {}) {
  const normalizedMode = mode === "allow" ? "allow" : "block";
  if (!active) {
    return {
      active: false,
      mode: normalizedMode,
      domains: [],
      addRules: [],
    };
  }

  const normalizedDomains = normalizeDomainList(domains, MAX_FOCUS_DOMAINS);
  if (normalizedMode === "block" && normalizedDomains.length === 0) {
    return {
      active: true,
      mode: "block",
      domains: [],
      addRules: [],
    };
  }

  const addRules = [];

  // Always protect extension pages (including blocked.html) and browser-internal schemes.
  PROTECTED_SCHEME_FILTERS.forEach((schemeFilter, idx) => {
    addRules.push({
      id: FOCUS_RULE_ID_BASE + 1 + idx,
      priority: 10,
      action: { type: "allow" },
      condition: {
        urlFilter: schemeFilter,
        resourceTypes: ["main_frame"],
      },
    });
  });

  if (normalizedMode === "block") {
    normalizedDomains.forEach((domain, idx) => {
      const extensionPath = `${blockedPagePath}?domain=${encodeURIComponent(domain)}&mode=block`;
      addRules.push({
        id: FOCUS_RULE_ID_BASE + 10 + idx,
        priority: 2,
        action: {
          type: "redirect",
          redirect: { extensionPath },
        },
        condition: {
          urlFilter: `||${domain}^`,
          requestDomains: [domain],
          resourceTypes: ["main_frame"],
        },
      });
    });
  } else {
    const extensionPath = `${blockedPagePath}?mode=allow`;
    const httpCondition = {
      urlFilter: "|http://",
      resourceTypes: ["main_frame"],
    };
    const httpsCondition = {
      urlFilter: "|https://",
      resourceTypes: ["main_frame"],
    };
    if (normalizedDomains.length > 0) {
      httpCondition.excludedRequestDomains = normalizedDomains;
      httpsCondition.excludedRequestDomains = normalizedDomains;
    }

    addRules.push(
      {
        id: FOCUS_RULE_ID_BASE + 10,
        priority: 1,
        action: {
          type: "redirect",
          redirect: { extensionPath },
        },
        condition: httpCondition,
      },
      {
        id: FOCUS_RULE_ID_BASE + 11,
        priority: 1,
        action: {
          type: "redirect",
          redirect: { extensionPath },
        },
        condition: httpsCondition,
      },
    );
  }

  return {
    active: true,
    mode: normalizedMode,
    domains: normalizedDomains,
    addRules,
  };
}

export function buildHelloMessage(browser = "unknown", version = EXTENSION_VERSION) {
  return {
    type: "hello",
    browser: typeof browser === "string" && browser ? browser : "unknown",
    version: typeof version === "string" && version ? version : EXTENSION_VERSION,
  };
}

export function buildActiveTabChangedMessage(tab) {
  const incognito = Boolean(tab?.incognito);
  return {
    type: "active_tab_changed",
    url: incognito ? "" : typeof tab?.url === "string" ? tab.url : "",
    title: incognito ? "" : typeof tab?.title === "string" ? tab.title : "",
    tabId: typeof tab?.id === "number" ? tab.id : typeof tab?.tabId === "number" ? tab.tabId : null,
    windowId: typeof tab?.windowId === "number" ? tab.windowId : null,
    incognito,
  };
}

export function buildTabsUpdatedMessage(tabs, maxTabs = MAX_SNAPSHOT_TABS) {
  const out = [];
  if (Array.isArray(tabs)) {
    for (const tab of tabs) {
      if (!tab || tab.incognito) {
        continue;
      }
      const url = typeof tab.url === "string" ? tab.url.trim() : "";
      if (!url || isInternalOrBlockedScheme(url)) {
        continue;
      }
      const id = typeof tab.id === "number" ? tab.id : typeof tab.tabId === "number" ? tab.tabId : null;
      if (id === null) {
        continue;
      }
      out.push({
        id,
        windowId: typeof tab.windowId === "number" ? tab.windowId : 0,
        url,
        title: typeof tab.title === "string" ? tab.title : "",
        active: Boolean(tab.active),
      });
      if (out.length >= maxTabs) {
        break;
      }
    }
  }
  return {
    type: "tabs_updated",
    tabs: out,
  };
}

export function buildPongResponse(id, browser = "unknown", version = EXTENSION_VERSION) {
  const message = {
    type: "pong",
    ok: true,
    result: {
      pong: true,
      version,
      browser,
    },
  };
  if (id !== undefined && id !== null) {
    message.id = id;
  }
  return message;
}

export function buildResponse(id, result) {
  const message = {
    type: "response",
    ok: true,
    result,
  };
  if (id !== undefined && id !== null) {
    message.id = id;
  }
  return message;
}

export function buildErrorResponse(id, code, messageText) {
  const message = {
    type: "response",
    ok: false,
    error: {
      code: String(code || "internal_error"),
      message: String(messageText || "Request failed"),
    },
  };
  if (id !== undefined && id !== null) {
    message.id = id;
  }
  return message;
}

function pickField(source, primaryKey, aliasKey) {
  if (source[primaryKey] !== undefined) {
    return source[primaryKey];
  }
  if (aliasKey && source[aliasKey] !== undefined) {
    return source[aliasKey];
  }
  return undefined;
}

export function validateIncomingMessage(raw) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return {
      ok: false,
      id: null,
      code: "invalid_message",
      message: "Incoming message must be a JSON object.",
    };
  }

  const id =
    typeof raw.id === "string" || typeof raw.id === "number" ? raw.id : null;
  const type = typeof raw.type === "string" ? raw.type.trim() : "";

  if (!VALID_RPC_TYPES.includes(type)) {
    return {
      ok: false,
      id,
      code: "unknown_type",
      message: `Unsupported message type: ${type || "<missing>"}`,
    };
  }

  const body =
    raw.params && typeof raw.params === "object" && !Array.isArray(raw.params)
      ? { ...raw, ...raw.params }
      : raw;

  switch (type) {
    case "ping":
      return { ok: true, request: { type, id, params: {} } };

    case "get_active_tab": {
      const includeMarkdown = Boolean(
        pickField(body, "includeMarkdown", "include_markdown") ?? false,
      );
      const allowIncognito = Boolean(
        pickField(body, "allowIncognito", "allow_incognito") ?? false,
      );
      const rawSensitive = pickField(body, "sensitiveDomains", "sensitive_domains");
      const sensitiveDomains = normalizeDomainList(rawSensitive, 512);
      return {
        ok: true,
        request: {
          type,
          id,
          params: { includeMarkdown, allowIncognito, sensitiveDomains },
        },
      };
    }

    case "list_tabs": {
      const allowIncognito = Boolean(
        pickField(body, "allowIncognito", "allow_incognito") ?? false,
      );
      return {
        ok: true,
        request: { type, id, params: { allowIncognito } },
      };
    }

    case "focus_or_open_tab": {
      const url = typeof body.url === "string" ? body.url.trim() : "";
      if (!url || !normalizeUrl(url)) {
        return {
          ok: false,
          id,
          code: "invalid_url",
          message: "focus_or_open_tab requires a valid http:// or https:// URL.",
        };
      }
      const rawMode = pickField(body, "matchMode", "match_mode");
      const matchMode =
        typeof rawMode === "string" && VALID_MATCH_MODES.includes(rawMode)
          ? rawMode
          : "origin_path";
      const allowIncognito = Boolean(
        pickField(body, "allowIncognito", "allow_incognito") ?? false,
      );
      return {
        ok: true,
        request: {
          type,
          id,
          params: { url, matchMode, allowIncognito },
        },
      };
    }

    case "focus_tab": {
      const rawTabId = pickField(body, "tabId", "tab_id");
      const tabId = typeof rawTabId === "number" && Number.isInteger(rawTabId) ? rawTabId : null;
      if (tabId === null) {
        return {
          ok: false,
          id,
          code: "invalid_tab_id",
          message: "focus_tab requires an integer tabId.",
        };
      }
      const rawWinId = pickField(body, "windowId", "window_id");
      const windowId =
        typeof rawWinId === "number" && Number.isInteger(rawWinId) ? rawWinId : null;
      return {
        ok: true,
        request: {
          type,
          id,
          params: { tabId, windowId },
        },
      };
    }

    case "set_focus_rules": {
      const active = Boolean(body.active);
      const rawMode = typeof body.mode === "string" ? body.mode.toLowerCase() : "block";
      const mode = VALID_FOCUS_MODES.includes(rawMode) ? rawMode : "block";
      const domains = normalizeDomainList(body.domains, MAX_FOCUS_DOMAINS);
      return {
        ok: true,
        request: {
          type,
          id,
          params: { active, mode, domains },
        },
      };
    }

    default:
      return {
        ok: false,
        id,
        code: "unknown_type",
        message: `Unsupported message type: ${type}`,
      };
  }
}
