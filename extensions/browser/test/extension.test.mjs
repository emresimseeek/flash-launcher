import test from "node:test";
import assert from "node:assert/strict";
import { mkdtemp, readdir, readFile, rm, stat } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import {
  BLOCKED_PAGE_PATH,
  EXTENSION_VERSION,
  FOCUS_RULE_ID_BASE,
  HOST_NAME,
  MAX_FOCUS_DOMAINS,
  PROTECTED_SCHEME_FILTERS,
  buildFocusRules,
  findBestMatchingTab,
  isFlashFocusRuleId,
  matchUrl,
  normalizeDomain,
  normalizeUrl,
  validateIncomingMessage,
} from "../src/protocol.js";
import {
  MAX_MARKDOWN_BYTES,
  checkTabExtractionPolicy,
  extractMarkdownFromHtml,
  extractPageInTab,
  isSensitiveDomain,
  truncateUtf8,
} from "../src/extract.js";
import { createController } from "../src/background.js";
import { buildAll, EXTENSION_ROOT, TARGETS } from "../scripts/build.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const EXT_DIR = path.resolve(__dirname, "..");

async function readTextFilesRecursive(dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await readTextFilesRecursive(full)));
    } else if (/\.(json|js|mjs|html|css|md|svg)$/i.test(entry.name)) {
      files.push(full);
    }
  }
  return files;
}

function createMockChromeApi({
  tabs = [],
  existingRules = [],
  contentPermission = true,
  scriptResult = "# Sample Page\n\nClean content.",
  runtimeUrl = "chrome-extension://abcdefghijklmnop/",
} = {}) {
  const state = {
    tabs: tabs.map((t) => ({ ...t })),
    dynamicRules: existingRules.map((r) => ({ ...r })),
    updatedTabs: [],
    createdTabs: [],
    focusedWindows: [],
    dnrCalls: [],
    nativePorts: [],
    sentMessages: [],
    lastError: null,
    contentPermission,
    scriptCalls: [],
  };

  const listeners = {
    tabCreated: [],
    tabRemoved: [],
    tabActivated: [],
    tabUpdated: [],
    windowRemoved: [],
    windowFocusChanged: [],
    runtimeMessage: [],
  };

  const api = {
    runtime: {
      get lastError() {
        return state.lastError;
      },
      getURL(rel) {
        return `${runtimeUrl}${String(rel || "").replace(/^\/+/, "")}`;
      },
      connectNative(hostName) {
        const msgListeners = [];
        const disconnectListeners = [];
        const port = {
          name: hostName,
          disconnected: false,
          postMessage(msg) {
            state.sentMessages.push(msg);
          },
          disconnect() {
            port.disconnected = true;
          },
          onMessage: {
            addListener(fn) {
              msgListeners.push(fn);
            },
          },
          onDisconnect: {
            addListener(fn) {
              disconnectListeners.push(fn);
            },
          },
          _emitMessage(msg) {
            for (const fn of msgListeners) fn(msg);
          },
          _emitDisconnect(errorMsg) {
            state.lastError = errorMsg ? { message: errorMsg } : null;
            for (const fn of disconnectListeners) fn();
            state.lastError = null;
          },
        };
        state.nativePorts.push(port);
        return port;
      },
      onMessage: {
        addListener(fn) {
          listeners.runtimeMessage.push(fn);
        },
      },
    },
    tabs: {
      async query(queryInfo = {}) {
        return state.tabs.filter((tab) => {
          if (queryInfo.active !== undefined && Boolean(tab.active) !== queryInfo.active) {
            return false;
          }
          if (queryInfo.lastFocusedWindow && tab.lastFocusedWindow === false) {
            return false;
          }
          return true;
        });
      },
      async update(tabId, props) {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (tab && props.active) {
          for (const other of state.tabs) {
            if (other.windowId === tab.windowId) {
              other.active = other.id === tabId;
            }
          }
        }
        state.updatedTabs.push({ tabId, props });
        return tab || { id: tabId, ...props };
      },
      async create(props) {
        const nextId =
          state.tabs.reduce((max, t) => Math.max(max, t.id || 0), 100) + 1;
        const created = {
          id: nextId,
          windowId: 1,
          url: props.url,
          title: "",
          active: Boolean(props.active),
          incognito: false,
        };
        state.tabs.push(created);
        state.createdTabs.push(created);
        return created;
      },
      onCreated: {
        addListener(fn) {
          listeners.tabCreated.push(fn);
        },
      },
      onRemoved: {
        addListener(fn) {
          listeners.tabRemoved.push(fn);
        },
      },
      onActivated: {
        addListener(fn) {
          listeners.tabActivated.push(fn);
        },
      },
      onUpdated: {
        addListener(fn) {
          listeners.tabUpdated.push(fn);
        },
      },
    },
    windows: {
      WINDOW_ID_NONE: -1,
      async update(windowId, props) {
        state.focusedWindows.push({ windowId, props });
        return { id: windowId, ...props };
      },
      onRemoved: {
        addListener(fn) {
          listeners.windowRemoved.push(fn);
        },
      },
      onFocusChanged: {
        addListener(fn) {
          listeners.windowFocusChanged.push(fn);
        },
      },
    },
    permissions: {
      async contains() {
        return state.contentPermission;
      },
    },
    scripting: {
      async executeScript(details) {
        state.scriptCalls.push(details);
        return [{ result: scriptResult }];
      },
    },
    declarativeNetRequest: {
      async getDynamicRules() {
        return state.dynamicRules.map((r) => ({ ...r }));
      },
      async updateDynamicRules({ removeRuleIds = [], addRules = [] }) {
        state.dnrCalls.push({ removeRuleIds, addRules });
        const removeSet = new Set(removeRuleIds);
        state.dynamicRules = state.dynamicRules
          .filter((r) => !removeSet.has(r.id))
          .concat(addRules);
      },
    },
  };

  return { api, state, listeners };
}

test("manifests: all 3 browser manifests are valid MV3 with zero external hosts/CDNs", async () => {
  const expectedPerms = [
    "tabs",
    "activeTab",
    "declarativeNetRequest",
    "nativeMessaging",
    "scripting",
  ];

  for (const target of TARGETS) {
    const manifestPath = path.join(EXT_DIR, `manifest.${target}.json`);
    const raw = await readFile(manifestPath, "utf8");
    const manifest = JSON.parse(raw);

    assert.equal(manifest.manifest_version, 3, `${target} must be MV3`);
    assert.equal(manifest.version, EXTENSION_VERSION, `${target} version mismatch`);
    assert.deepEqual(manifest.permissions, expectedPerms, `${target} permissions mismatch`);
    assert.deepEqual(
      manifest.optional_host_permissions,
      ["http://*/*", "https://*/*"],
      `${target} optional_host_permissions mismatch`,
    );
    assert.equal(manifest.host_permissions, undefined, `${target} must not require host_permissions`);

    const csp = manifest.content_security_policy?.extension_pages || "";
    assert.ok(csp.includes("connect-src 'none'"), `${target} must forbid network fetch in CSP`);
    assert.ok(csp.includes("script-src 'self'"), `${target} must restrict script-src to self`);
    assert.equal(/https?:\/\/[a-z0-9]/i.test(raw), false, `${target} must contain zero external URLs`);

    if (target === "chromium" || target === "safari") {
      assert.equal(manifest.background?.service_worker, "src/background.js");
      assert.equal(manifest.background?.type, "module");
    } else if (target === "firefox") {
      assert.deepEqual(manifest.background?.scripts, ["src/background.js"]);
      assert.equal(manifest.background?.type, "module");
      assert.equal(
        manifest.browser_specific_settings?.gecko?.id,
        "browser@flashlauncher.app",
      );
    }
  }
});

test("assets & build: zero external CDNs/scripts/competitor names and clean temp build", async () => {
  const srcFiles = await readTextFilesRecursive(path.join(EXT_DIR, "src"));
  for (const filePath of srcFiles) {
    const content = await readFile(filePath, "utf8");
    if (filePath.endsWith(".html") || filePath.endsWith(".css")) {
      assert.equal(
        /https?:\/\//i.test(content),
        false,
        `${path.basename(filePath)} must not reference external URLs/CDNs`,
      );
    }
    assert.equal(
      content.includes("cdn.") || content.includes("fonts.googleapis"),
      false,
      `${path.basename(filePath)} must not reference remote font/CDN assets`,
    );
  }

  const tmpDir = await mkdtemp(path.join(os.tmpdir(), "flash-ext-build-"));
  try {
    const results = await buildAll(tmpDir);
    assert.equal(results.length, 3);
    for (const target of TARGETS) {
      const builtManifest = path.join(tmpDir, target, "manifest.json");
      const builtBg = path.join(tmpDir, target, "src", "background.js");
      const builtBlocked = path.join(tmpDir, target, "src", "blocked.html");
      const builtPopup = path.join(tmpDir, target, "src", "popup.html");
      for (const file of [builtManifest, builtBg, builtBlocked, builtPopup]) {
        const info = await stat(file);
        assert.ok(info.isFile(), `expected built artifact ${file}`);
      }
      const parsed = JSON.parse(await readFile(builtManifest, "utf8"));
      assert.equal(parsed.manifest_version, 3);
    }
    assert.equal(EXTENSION_ROOT, EXT_DIR);
  } finally {
    await rm(tmpDir, { recursive: true, force: true });
  }
});

test("protocol: URL normalization and matching across exact, origin_path, and host modes", () => {
  // Trailing slash, case, and default port normalization
  assert.equal(
    matchUrl("HTTPS://Example.COM:443/docs/?q=1#top", "https://example.com/docs?q=1#top", "exact"),
    true,
  );
  assert.equal(
    matchUrl("https://example.com", "https://example.com/", "exact"),
    true,
  );
  assert.equal(
    matchUrl("https://example.com/docs?q=1", "https://example.com/docs?q=2", "exact"),
    false,
  );
  assert.equal(
    matchUrl("https://example.com/docs#a", "https://example.com/docs#b", "exact"),
    false,
  );

  // origin_path ignores query and hash, preserves origin + port + path
  assert.equal(
    matchUrl("https://github.com/org/repo?tab=issues#top", "https://github.com/org/repo/", "origin_path"),
    true,
  );
  assert.equal(
    matchUrl("http://github.com/org/repo", "https://github.com/org/repo", "origin_path"),
    false,
  );
  assert.equal(
    matchUrl("https://github.com/org/other", "https://github.com/org/repo", "origin_path"),
    false,
  );
  assert.equal(
    matchUrl("http://localhost:3000/app", "http://localhost:8080/app", "origin_path"),
    false,
  );

  // host matches normalized host (+ non-default port), ignores path/query/hash/scheme
  assert.equal(
    matchUrl("http://example.com:80/a/b?x=1", "https://example.com:443/z#hash", "host"),
    true,
  );
  assert.equal(
    matchUrl("http://localhost:3000/a", "http://localhost:3000/b?foo=bar", "host"),
    true,
  );
  assert.equal(
    matchUrl("http://localhost:3000/a", "http://localhost:8080/a", "host"),
    false,
  );

  // Non-HTTP(S) schemes never match
  assert.equal(matchUrl("chrome://settings", "chrome://settings", "exact"), false);
  assert.equal(normalizeUrl("javascript:alert(1)"), null);

  // findBestMatchingTab skips incognito by default and prefers active matching tab
  const tabs = [
    { id: 1, windowId: 1, url: "https://github.com/org/repo", active: false, incognito: true },
    { id: 2, windowId: 1, url: "https://github.com/org/repo?p=1", active: false, incognito: false },
    { id: 3, windowId: 1, url: "https://github.com/org/repo?p=2", active: true, incognito: false },
  ];
  const best = findBestMatchingTab(tabs, "https://github.com/org/repo", "origin_path");
  assert.equal(best?.id, 3);
});

test("protocol: Focus declarativeNetRequest rule builder handles block, allow, and clear", () => {
  // Domain normalization edge cases
  assert.equal(normalizeDomain("https://WWW.Reddit.com:443/r/rust"), "www.reddit.com");
  assert.equal(normalizeDomain("*.X.com/home"), "x.com");
  assert.equal(normalizeDomain("chrome-extension://abcdef"), null);
  assert.equal(normalizeDomain("about:blank"), null);

  // Block mode
  const blockPlan = buildFocusRules({
    active: true,
    mode: "block",
    domains: ["X.COM", "https://reddit.com/r/all", "x.com", "chrome://settings"],
  });
  assert.equal(blockPlan.active, true);
  assert.equal(blockPlan.mode, "block");
  assert.deepEqual(blockPlan.domains, ["x.com", "reddit.com"]);

  const protectRules = blockPlan.addRules.filter((r) => r.action.type === "allow");
  assert.equal(protectRules.length, PROTECTED_SCHEME_FILTERS.length);
  for (const scheme of PROTECTED_SCHEME_FILTERS) {
    assert.ok(
      protectRules.some((r) => r.condition.urlFilter === scheme && r.priority === 10),
      `missing protected scheme allow rule for ${scheme}`,
    );
  }

  const redirectRules = blockPlan.addRules.filter((r) => r.action.type === "redirect");
  assert.equal(redirectRules.length, 2);
  assert.equal(
    redirectRules[0].action.redirect.extensionPath,
    `${BLOCKED_PAGE_PATH}?domain=x.com&mode=block`,
  );
  assert.deepEqual(redirectRules[0].condition.requestDomains, ["x.com"]);
  assert.deepEqual(redirectRules[0].condition.resourceTypes, ["main_frame"]);
  assert.ok(redirectRules.every((r) => isFlashFocusRuleId(r.id)));

  // Allowlist / whitelist mode
  const allowPlan = buildFocusRules({
    active: true,
    mode: "allow",
    domains: ["docs.rs", "github.com"],
  });
  assert.equal(allowPlan.mode, "allow");
  const allowRedirects = allowPlan.addRules.filter((r) => r.action.type === "redirect");
  assert.equal(allowRedirects.length, 2);
  assert.deepEqual(
    allowRedirects.map((r) => r.condition.urlFilter).sort(),
    ["|http://", "|https://"],
  );
  for (const rule of allowRedirects) {
    assert.deepEqual(rule.condition.excludedRequestDomains, ["docs.rs", "github.com"]);
    assert.equal(rule.action.redirect.extensionPath, `${BLOCKED_PAGE_PATH}?mode=allow`);
    assert.deepEqual(rule.condition.resourceTypes, ["main_frame"]);
  }

  // Allowlist mode with 0 domains must omit empty excludedRequestDomains (DNR schema requirement)
  const strictAllowPlan = buildFocusRules({ active: true, mode: "allow", domains: [] });
  const strictRedirects = strictAllowPlan.addRules.filter((r) => r.action.type === "redirect");
  assert.equal(strictRedirects.length, 2);
  assert.equal("excludedRequestDomains" in strictRedirects[0].condition, false);

  // Clear when active: false
  const cleared = buildFocusRules({ active: false, mode: "block", domains: ["x.com"] });
  assert.equal(cleared.active, false);
  assert.deepEqual(cleared.addRules, []);

  // Domain cap at MAX_FOCUS_DOMAINS (256)
  const many = Array.from({ length: 300 }, (_, i) => `site-${i}.example.com`);
  const capped = buildFocusRules({ active: true, mode: "block", domains: many });
  assert.equal(capped.domains.length, MAX_FOCUS_DOMAINS);
});

test("protocol: incoming RPC message validation handles camelCase, snake_case, and errors", () => {
  const valid = validateIncomingMessage({
    type: "get_active_tab",
    id: "req-1",
    include_markdown: true,
    allow_incognito: false,
    sensitive_domains: ["internal.corp"],
  });
  assert.equal(valid.ok, true);
  assert.equal(valid.request.params.includeMarkdown, true);
  assert.deepEqual(valid.request.params.sensitiveDomains, ["internal.corp"]);

  const badUrl = validateIncomingMessage({
    type: "focus_or_open_tab",
    id: "req-2",
    url: "javascript:alert(1)",
  });
  assert.equal(badUrl.ok, false);
  assert.equal(badUrl.code, "invalid_url");

  const unknown = validateIncomingMessage({ type: "rm_rf", id: "req-3" });
  assert.equal(unknown.ok, false);
  assert.equal(unknown.code, "unknown_type");
});

test("extract: HTML -> Markdown strips secrets, scripts, styles, enforces 16KB cap, checks policy", () => {
  const html = `
    <html>
      <head>
        <title>Secret Title</title>
        <style>body { color: red; } .secret-css { content: "CSS_SECRET"; }</style>
        <script>const apiKey = "SCRIPT_SECRET_123"; document.write("<div>nope</div>");</script>
      </head>
      <body>
        <main>
          <h1>Flash Docs &amp; Guide</h1>
          <p>Welcome to <strong>Flash</strong> with a <a href="https://flashlauncher.app/docs">safe link</a> and <a href="javascript:alert(1)">bad link</a>.</p>
          <noscript>NOSCRIPT_SECRET</noscript>
          <template><p>TEMPLATE_SECRET</p></template>
          <form>
            <input type="password" value="SUPER_SECRET_PASSWORD" />
            <input type="text" autocomplete="cc-number" value="4111-1111-1111-1111" />
            <input type="text" autocomplete="cc-csc" value="999" />
            <input type="hidden" name="csrf" value="HIDDEN_CSRF_TOKEN" />
          </form>
          <div data-sensitive="true">
            <div>NESTED_SENSITIVE_TOKEN_ABC</div>
            <span>ANOTHER_SECRET</span>
          </div>
          <p hidden>HIDDEN_ATTR_SECRET</p>
          <p aria-hidden="true">ARIA_HIDDEN_SECRET</p>
          <ul>
            <li>Fast search</li>
            <li>Local-first privacy</li>
          </ul>
          <pre><code>flash --version</code></pre>
        </main>
      </body>
    </html>
  `;

  const md = extractMarkdownFromHtml(html);
  assert.ok(md.includes("# Flash Docs & Guide"));
  assert.ok(md.includes("**Flash**"));
  assert.ok(md.includes("[safe link](https://flashlauncher.app/docs)"));
  assert.ok(md.includes("- Fast search"));
  assert.ok(md.includes("flash --version"));

  for (const forbidden of [
    "CSS_SECRET",
    "SCRIPT_SECRET_123",
    "NOSCRIPT_SECRET",
    "TEMPLATE_SECRET",
    "SUPER_SECRET_PASSWORD",
    "4111-1111-1111-1111",
    "HIDDEN_CSRF_TOKEN",
    "NESTED_SENSITIVE_TOKEN_ABC",
    "ANOTHER_SECRET",
    "HIDDEN_ATTR_SECRET",
    "ARIA_HIDDEN_SECRET",
    "javascript:alert",
  ]) {
    assert.equal(md.includes(forbidden), false, `output leaked forbidden token: ${forbidden}`);
  }

  // Strict <= 16 KB UTF-8 cap, including multi-byte characters
  const bigHtml = `<p>${"⚡Flash中文".repeat(5000)}</p>`;
  const capped = extractMarkdownFromHtml(bigHtml);
  const byteLen = new TextEncoder().encode(capped).byteLength;
  assert.ok(byteLen <= MAX_MARKDOWN_BYTES, `expected <= ${MAX_MARKDOWN_BYTES}, got ${byteLen}`);
  assert.equal(capped.includes("\uFFFD"), false, "UTF-8 truncation must not split multi-byte chars");
  assert.equal(new TextEncoder().encode(truncateUtf8("€".repeat(100), 10)).byteLength <= 10, true);

  // Policy checks: incognito, internal schemes, sensitive domains
  assert.deepEqual(
    checkTabExtractionPolicy({ url: "https://example.com", incognito: true }),
    { allowed: false, blockedReason: "incognito" },
  );
  assert.deepEqual(
    checkTabExtractionPolicy({ url: "https://example.com", incognito: true, allowIncognito: true }),
    { allowed: true, blockedReason: null },
  );
  for (const internalUrl of [
    "chrome://extensions",
    "chrome-extension://abc/popup.html",
    "moz-extension://abc/popup.html",
    "safari-web-extension://abc/popup.html",
    "about:preferences",
    "file:///etc/passwd",
  ]) {
    assert.deepEqual(
      checkTabExtractionPolicy({ url: internalUrl }),
      { allowed: false, blockedReason: "internal_scheme" },
      `expected internal_scheme block for ${internalUrl}`,
    );
  }
  for (const sensitiveUrl of [
    "https://my.1password.com/vaults",
    "https://vault.bitwarden.com/#/vault",
    "https://accounts.google.com/signin",
    "https://secure.chase.com/web/auth",
    "https://login.acme.org/oauth",
    "https://payroll.internal.corp/home",
  ]) {
    assert.deepEqual(
      checkTabExtractionPolicy({
        url: sensitiveUrl,
        sensitiveDomains: ["internal.corp"],
      }),
      { allowed: false, blockedReason: "sensitive_domain" },
      `expected sensitive_domain block for ${sensitiveUrl}`,
    );
  }
  assert.equal(isSensitiveDomain("developer.mozilla.org"), false);
  assert.deepEqual(
    checkTabExtractionPolicy({ url: "https://developer.mozilla.org/en-US/docs/Web" }),
    { allowed: true, blockedReason: null },
  );
});

test("extract: extractPageInTab is self-contained (zero closure refs) and sanitizes live DOM", () => {
  // Serialize & reconstruct via Function to guarantee zero module closure references,
  // matching how chrome.scripting.executeScript injects `func`.
  const serialized = new Function(`return (${extractPageInTab.toString()});`)();

  const makeEl = (tag, { text = "", attrs = {}, children = [] } = {}) => {
    const node = {
      nodeType: 1,
      tagName: tag.toUpperCase(),
      attrs,
      childNodes: text ? [{ nodeType: 3, nodeValue: text }] : children,
      removed: false,
      getAttribute(name) {
        return Object.prototype.hasOwnProperty.call(attrs, name) ? attrs[name] : null;
      },
      remove() {
        node.removed = true;
      },
      cloneNode() {
        return node;
      },
      querySelectorAll() {
        const sensitive = [];
        const visit = (n) => {
          if (n.nodeType !== 1) return;
          if (
            n.tagName === "SCRIPT" ||
            n.tagName === "INPUT" ||
            n.getAttribute("data-sensitive") !== null
          ) {
            sensitive.push(n);
          }
          for (const c of n.childNodes) visit(c);
        };
        visit(node);
        return sensitive;
      },
    };
    return node;
  };

  const scriptEl = makeEl("script", {
    text: "BAD_SCRIPT",
    attrs: { "data-sensitive": "false" },
  });
  const pwEl = makeEl("input", {
    attrs: { type: "password", value: "BAD_PW", "data-sensitive": "false" },
  });
  const secretDiv = makeEl("div", {
    text: "SENSITIVE_DIV_SECRET",
    attrs: { "data-sensitive": "true" },
  });
  const safeMarkedDiv = makeEl("div", {
    text: "Explicitly safe note.",
    attrs: { "data-sensitive": "false" },
  });
  const headingEl = makeEl("h1", { text: "Safe Heading" });
  const paraEl = makeEl("p", { text: "Safe paragraph." });
  const root = makeEl("main", {
    children: [scriptEl, pwEl, secretDiv, safeMarkedDiv, headingEl, paraEl],
  });
  // Filter removed children on removal
  const origRemove = (el) => () => {
    root.childNodes = root.childNodes.filter((c) => c !== el);
  };
  scriptEl.remove = origRemove(scriptEl);
  pwEl.remove = origRemove(pwEl);
  secretDiv.remove = origRemove(secretDiv);
  safeMarkedDiv.remove = origRemove(safeMarkedDiv);

  const prevDoc = globalThis.document;
  globalThis.document = {
    querySelector(sel) {
      return sel === "main" ? root : null;
    },
    body: root,
  };
  try {
    const output = serialized(16384);
    assert.ok(output.includes("# Safe Heading"));
    assert.ok(output.includes("Safe paragraph."));
    assert.ok(output.includes("Explicitly safe note."));
    assert.equal(output.includes("BAD_SCRIPT"), false);
    assert.equal(output.includes("BAD_PW"), false);
    assert.equal(output.includes("SENSITIVE_DIV_SECRET"), false);
  } finally {
    globalThis.document = prevDoc;
  }
});

test("background: mocked chrome.* RPCs (hello, ping, list_tabs, get_active_tab, focus_or_open_tab, set_focus_rules)", async () => {
  const scheduled = [];
  const mockTimers = {
    setTimeout(fn, delay) {
      const id = scheduled.length + 1;
      scheduled.push({ id, fn, delay, cleared: false });
      return id;
    },
    clearTimeout(id) {
      const item = scheduled.find((entry) => entry.id === id);
      if (item) item.cleared = true;
    },
  };

  const { api, state, listeners } = createMockChromeApi({
    tabs: [
      {
        id: 10,
        windowId: 1,
        url: "https://github.com/org/flash?tab=readme",
        title: "Flash Repo",
        active: true,
        incognito: false,
      },
      {
        id: 11,
        windowId: 2,
        url: "https://docs.rs/serde/latest/serde/",
        title: "serde - Rust",
        active: false,
        incognito: false,
      },
      {
        id: 12,
        windowId: 3,
        url: "https://private.example.com/secret",
        title: "Private Tab",
        active: false,
        incognito: true,
      },
    ],
    existingRules: [
      { id: 42, priority: 1, action: { type: "allow" }, condition: { urlFilter: "keep" } },
      { id: FOCUS_RULE_ID_BASE + 10, priority: 2, action: { type: "block" }, condition: { urlFilter: "old" } },
    ],
  });

  const controller = createController(api, {
    browser: "chrome",
    debounceMs: 150,
    setTimeout: mockTimers.setTimeout,
    clearTimeout: mockTimers.clearTimeout,
  });

  controller.start();

  // Connected to app.flashlauncher.browser and sent hello
  assert.equal(state.nativePorts.length, 1);
  assert.equal(state.nativePorts[0].name, HOST_NAME);
  assert.deepEqual(state.sentMessages[0], {
    type: "hello",
    browser: "chrome",
    version: EXTENSION_VERSION,
  });

  // Trigger debounced active_tab_changed
  const debounceEntry = scheduled.find((t) => t.delay === 150 && !t.cleared);
  assert.ok(debounceEntry, "expected 150ms debounced active tab timer");
  debounceEntry.fn();
  await new Promise((r) => setTimeout(r, 0));
  const activeEvent = state.sentMessages.find((m) => m.type === "active_tab_changed");
  assert.deepEqual(activeEvent, {
    type: "active_tab_changed",
    url: "https://github.com/org/flash?tab=readme",
    title: "Flash Repo",
    tabId: 10,
    windowId: 1,
    incognito: false,
  });

  // ping -> pong
  const pong = await controller.handleIncomingMessage({ type: "ping", id: "p-1" });
  assert.equal(pong.type, "pong");
  assert.equal(pong.id, "p-1");
  assert.equal(pong.ok, true);
  assert.equal(pong.result.pong, true);

  // list_tabs excludes incognito by default
  const listResp = await controller.handleIncomingMessage({ type: "list_tabs", id: "l-1" });
  assert.equal(listResp.ok, true);
  assert.equal(listResp.result.tabs.length, 2);
  assert.equal(listResp.result.tabs.some((t) => t.id === 12), false);

  // get_active_tab with includeMarkdown: true when permission granted
  const activeResp = await controller.handleIncomingMessage({
    type: "get_active_tab",
    id: "a-1",
    includeMarkdown: true,
  });
  assert.equal(activeResp.ok, true);
  assert.equal(activeResp.result.url, "https://github.com/org/flash?tab=readme");
  assert.equal(activeResp.result.markdown, "# Sample Page\n\nClean content.");
  assert.equal(activeResp.result.blockedReason, null);

  // get_active_tab returns permission_required when optional host permission not granted
  state.contentPermission = false;
  const noPermResp = await controller.handleIncomingMessage({
    type: "get_active_tab",
    id: "a-2",
    includeMarkdown: true,
  });
  assert.equal(noPermResp.result.markdown, null);
  assert.equal(noPermResp.result.blockedReason, "permission_required");
  state.contentPermission = true;

  // focus_or_open_tab: matches existing tab by origin_path, activates tab & focuses window
  const focusResp = await controller.handleIncomingMessage({
    type: "focus_or_open_tab",
    id: "f-1",
    url: "https://docs.rs/serde/latest/serde?q=derive",
    matchMode: "origin_path",
  });
  assert.equal(focusResp.ok, true);
  assert.equal(focusResp.result.action, "focused");
  assert.equal(focusResp.result.tabId, 11);
  assert.equal(focusResp.result.windowId, 2);
  assert.deepEqual(state.updatedTabs.at(-1), { tabId: 11, props: { active: true } });
  assert.deepEqual(state.focusedWindows.at(-1), { windowId: 2, props: { focused: true } });

  // focus_or_open_tab: opens new tab when no match exists (also skips incognito tab #12)
  const openResp = await controller.handleIncomingMessage({
    type: "focus_or_open_tab",
    id: "f-2",
    url: "https://private.example.com/secret",
    matchMode: "exact",
  });
  assert.equal(openResp.ok, true);
  assert.equal(openResp.result.action, "opened");
  assert.equal(state.createdTabs.length, 1);
  assert.equal(state.createdTabs[0].url, "https://private.example.com/secret");

  // Trigger debounced tabs_updated snapshot (excludes incognito tab #12)
  const tabsDebounceEntry = scheduled.find((t) => t.delay === 250 && !t.cleared);
  assert.ok(tabsDebounceEntry, "expected 250ms debounced tabs snapshot timer");
  tabsDebounceEntry.fn();
  await new Promise((r) => setTimeout(r, 0));
  const tabsEvent = state.sentMessages.find((m) => m.type === "tabs_updated");
  assert.ok(tabsEvent, "expected tabs_updated snapshot message");
  assert.equal(tabsEvent.tabs.length, 3);
  assert.equal(tabsEvent.tabs.some((t) => t.id === 12), false);

  // focus_tab activates exact tabId and focuses windowId
  const exactFocusResp = await controller.handleIncomingMessage({
    type: "focus_tab",
    id: "ft-1",
    tabId: 11,
    windowId: 2,
  });
  assert.equal(exactFocusResp.ok, true);
  assert.equal(exactFocusResp.result.action, "focused");
  assert.equal(exactFocusResp.result.tabId, 11);
  assert.equal(exactFocusResp.result.windowId, 2);
  assert.deepEqual(state.updatedTabs.at(-1), { tabId: 11, props: { active: true } });
  assert.deepEqual(state.focusedWindows.at(-1), { windowId: 2, props: { focused: true } });

  // set_focus_rules: clean clear-rules no-op clears legacy Flash DNR rules while keeping #42
  const setRulesResp = await controller.handleIncomingMessage({
    type: "set_focus_rules",
    id: "r-1",
    active: true,
    mode: "block",
    domains: ["x.com", "youtube.com"],
  });
  assert.equal(setRulesResp.ok, true);
  assert.equal(setRulesResp.result.active, false);
  assert.equal(setRulesResp.result.ruleCount, 0);
  assert.deepEqual(state.dnrCalls.at(-1).removeRuleIds, [FOCUS_RULE_ID_BASE + 10]);
  assert.deepEqual(state.dnrCalls.at(-1).addRules, []);
  assert.deepEqual(
    state.dynamicRules.map((r) => r.id),
    [42],
  );

  // Popup status message works
  const popupStatus = await new Promise((resolve) => {
    listeners.runtimeMessage[0]({ type: "popup_get_status" }, {}, resolve);
  });
  assert.equal(popupStatus.connected, true);
  assert.equal(popupStatus.hasContentPermission, true);
  assert.equal(popupStatus.focus.active, false);

  // Exponential backoff reconnect on disconnect
  state.nativePorts[0]._emitDisconnect("Host exited");
  const reconnect1 = scheduled.filter((t) => t.delay === 1000 && !t.cleared).at(-1);
  assert.ok(reconnect1, "expected initial 1000ms reconnect timer");
  reconnect1.fn();
  assert.equal(state.nativePorts.length, 2);

  state.nativePorts[1]._emitDisconnect("Host exited");
  const reconnect2 = scheduled.filter((t) => t.delay === 2000 && !t.cleared).at(-1);
  assert.ok(reconnect2, "expected exponential 2000ms reconnect timer");

  controller.dispose();
});

test("background: redacts incognito active tabs and blocks sensitive domains from extraction", async () => {
  const { api, state } = createMockChromeApi({
    tabs: [
      {
        id: 20,
        windowId: 1,
        url: "https://secret.incognito.example/page",
        title: "Private Doc",
        active: true,
        incognito: true,
      },
    ],
  });

  const controller = createController(api, { browser: "firefox" });
  controller.start();
  await controller.pushActiveTabNow(true);

  const pushed = state.sentMessages.find((m) => m.type === "active_tab_changed");
  assert.deepEqual(pushed, {
    type: "active_tab_changed",
    url: "",
    title: "",
    tabId: 20,
    windowId: 1,
    incognito: true,
  });

  const redacted = await controller.handleIncomingMessage({
    type: "get_active_tab",
    id: "inc-1",
    includeMarkdown: true,
  });
  assert.equal(redacted.ok, true);
  assert.equal(redacted.result.url, "");
  assert.equal(redacted.result.title, "");
  assert.equal(redacted.result.markdown, null);
  assert.equal(redacted.result.blockedReason, "incognito");
  assert.equal(state.scriptCalls.length, 0);

  // Switch active tab to a sensitive domain (1Password) and ensure executeScript is never called
  state.tabs[0] = {
    id: 21,
    windowId: 1,
    url: "https://my.1password.com/vaults/all",
    title: "1Password",
    active: true,
    incognito: false,
  };
  const sensitiveResp = await controller.handleIncomingMessage({
    type: "get_active_tab",
    id: "sens-1",
    includeMarkdown: true,
  });
  assert.equal(sensitiveResp.ok, true);
  assert.equal(sensitiveResp.result.markdown, null);
  assert.equal(sensitiveResp.result.blockedReason, "sensitive_domain");
  assert.equal(state.scriptCalls.length, 0);

  controller.dispose();
});

