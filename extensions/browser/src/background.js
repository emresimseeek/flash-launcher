import {
  EXTENSION_VERSION,
  HOST_NAME,
  buildActiveTabChangedMessage,
  buildErrorResponse,
  buildHelloMessage,
  buildPongResponse,
  buildResponse,
  buildTabsUpdatedMessage,
  findBestMatchingTab,
  isFlashFocusRuleId,
  normalizeUrl,
  validateIncomingMessage,
} from "./protocol.js";
import {
  MAX_MARKDOWN_BYTES,
  checkTabExtractionPolicy,
  extractPageInTab,
  truncateUtf8,
} from "./extract.js";

export const CONTENT_HOST_ORIGINS = Object.freeze(["http://*/*", "https://*/*"]);
export const ACTIVE_TAB_DEBOUNCE_MS = 150;
export const TABS_SNAPSHOT_DEBOUNCE_MS = 250;
export const INITIAL_RECONNECT_MS = 1000;
export const MAX_RECONNECT_MS = 30000;

export function detectBrowser(api, userAgent = globalThis.navigator?.userAgent || "") {
  const runtimeUrl =
    typeof api?.runtime?.getURL === "function" ? String(api.runtime.getURL("")) : "";
  if (runtimeUrl.startsWith("moz-extension://")) {
    return /zen/i.test(userAgent) ? "zen" : "firefox";
  }
  if (runtimeUrl.startsWith("safari-web-extension://")) {
    return "safari";
  }

  const ua = String(userAgent || "");
  if (/Edg\//i.test(ua)) return "edge";
  if (/Brave/i.test(ua) || globalThis.navigator?.brave) return "brave";
  if (/Arc\//i.test(ua)) return "arc";
  if (/Firefox\//i.test(ua)) return /Zen/i.test(ua) ? "zen" : "firefox";
  if (/Safari\//i.test(ua) && !/Chrome\//i.test(ua) && !/Chromium\//i.test(ua)) {
    return "safari";
  }
  if (/Chromium\//i.test(ua)) return "chromium";
  if (/Chrome\//i.test(ua)) return "chrome";
  return "unknown";
}

async function hasPageContentPermission(api, tabUrl) {
  if (!api?.permissions?.contains) {
    return false;
  }
  try {
    const allGranted = await api.permissions.contains({
      origins: [...CONTENT_HOST_ORIGINS],
    });
    if (allGranted) {
      return true;
    }
    const parsed = normalizeUrl(tabUrl);
    if (!parsed) {
      return false;
    }
    return Boolean(
      await api.permissions.contains({
        origins: [`${parsed.origin}/*`],
      }),
    );
  } catch {
    return false;
  }
}

export function createController(api, options = {}) {
  const debounceMs =
    typeof options.debounceMs === "number" ? options.debounceMs : ACTIVE_TAB_DEBOUNCE_MS;
  const tabsDebounceMs =
    typeof options.tabsDebounceMs === "number" ? options.tabsDebounceMs : TABS_SNAPSHOT_DEBOUNCE_MS;
  const initialReconnectMs =
    typeof options.initialReconnectMs === "number"
      ? options.initialReconnectMs
      : INITIAL_RECONNECT_MS;
  const maxReconnectMs =
    typeof options.maxReconnectMs === "number" ? options.maxReconnectMs : MAX_RECONNECT_MS;
  const setTimeoutFn = options.setTimeout || globalThis.setTimeout.bind(globalThis);
  const clearTimeoutFn = options.clearTimeout || globalThis.clearTimeout.bind(globalThis);
  const browserName = options.browser || detectBrowser(api, options.userAgent);

  let port = null;
  let connected = false;
  let connecting = false;
  let lastError = null;
  let reconnectDelayMs = initialReconnectMs;
  let reconnectTimer = null;
  let stabilityTimer = null;
  let activeTabTimer = null;
  let tabsSnapshotTimer = null;
  let lastPushedTabKey = null;
  let lastPushedTabsKey = null;
  let disposed = false;

  let focusState = {
    active: false,
    mode: "block",
    domains: [],
    ruleCount: 0,
  };

  function postToHost(message) {
    if (!port) {
      return false;
    }
    try {
      port.postMessage(message);
      return true;
    } catch {
      return false;
    }
  }

  function clearTimers() {
    if (reconnectTimer !== null) {
      clearTimeoutFn(reconnectTimer);
      reconnectTimer = null;
    }
    if (stabilityTimer !== null) {
      clearTimeoutFn(stabilityTimer);
      stabilityTimer = null;
    }
    if (activeTabTimer !== null) {
      clearTimeoutFn(activeTabTimer);
      activeTabTimer = null;
    }
    if (tabsSnapshotTimer !== null) {
      clearTimeoutFn(tabsSnapshotTimer);
      tabsSnapshotTimer = null;
    }
  }

  function scheduleReconnect() {
    if (disposed || reconnectTimer !== null) {
      return;
    }
    const delay = reconnectDelayMs;
    reconnectDelayMs = Math.min(reconnectDelayMs * 2, maxReconnectMs);
    reconnectTimer = setTimeoutFn(() => {
      reconnectTimer = null;
      connect();
    }, delay);
  }

  async function queryActiveTab() {
    if (!api?.tabs?.query) {
      return null;
    }
    const tabs = await api.tabs.query({ active: true, lastFocusedWindow: true });
    if (Array.isArray(tabs) && tabs.length > 0) {
      return tabs[0];
    }
    const fallback = await api.tabs.query({ active: true });
    return Array.isArray(fallback) && fallback.length > 0 ? fallback[0] : null;
  }

  async function pushActiveTabNow(force = false) {
    if (!connected || !port) {
      return false;
    }
    try {
      const tab = await queryActiveTab();
      if (!tab) {
        return false;
      }
      const event = buildActiveTabChangedMessage(tab);
      const key = `${event.tabId}|${event.windowId}|${event.incognito}|${event.url}|${event.title}`;
      if (!force && key === lastPushedTabKey) {
        return false;
      }
      lastPushedTabKey = key;
      return postToHost(event);
    } catch {
      return false;
    }
  }

  function scheduleActiveTabPush(force = false) {
    if (disposed || !connected) {
      return;
    }
    if (activeTabTimer !== null) {
      clearTimeoutFn(activeTabTimer);
    }
    activeTabTimer = setTimeoutFn(() => {
      activeTabTimer = null;
      void pushActiveTabNow(force);
    }, debounceMs);
  }

  async function pushTabsSnapshotNow(force = false) {
    if (!connected || !port || !api?.tabs?.query) {
      return false;
    }
    try {
      const allTabs = (await api.tabs.query({})) || [];
      const event = buildTabsUpdatedMessage(allTabs);
      const key = JSON.stringify(event.tabs);
      if (!force && key === lastPushedTabsKey) {
        return false;
      }
      lastPushedTabsKey = key;
      return postToHost(event);
    } catch {
      return false;
    }
  }

  function scheduleTabsSnapshotPush(force = false) {
    if (disposed || !connected) {
      return;
    }
    if (tabsSnapshotTimer !== null) {
      clearTimeoutFn(tabsSnapshotTimer);
    }
    tabsSnapshotTimer = setTimeoutFn(() => {
      tabsSnapshotTimer = null;
      void pushTabsSnapshotNow(force);
    }, tabsDebounceMs);
  }

  async function handleGetActiveTab(params) {
    const tab = await queryActiveTab();
    if (!tab) {
      return {
        url: "",
        title: "",
        tabId: null,
        windowId: null,
        incognito: false,
        markdown: null,
        blockedReason: "no_active_tab",
      };
    }

    const incognito = Boolean(tab.incognito);
    const policy = checkTabExtractionPolicy({
      url: tab.url || "",
      incognito,
      allowIncognito: params.allowIncognito,
      sensitiveDomains: params.sensitiveDomains,
    });

    if (incognito && !params.allowIncognito) {
      return {
        url: "",
        title: "",
        tabId: typeof tab.id === "number" ? tab.id : null,
        windowId: typeof tab.windowId === "number" ? tab.windowId : null,
        incognito: true,
        markdown: null,
        blockedReason: "incognito",
      };
    }

    const base = {
      url: typeof tab.url === "string" ? tab.url : "",
      title: typeof tab.title === "string" ? tab.title : "",
      tabId: typeof tab.id === "number" ? tab.id : null,
      windowId: typeof tab.windowId === "number" ? tab.windowId : null,
      incognito,
      markdown: null,
      blockedReason: policy.blockedReason,
    };

    if (!params.includeMarkdown) {
      return base;
    }

    if (!policy.allowed) {
      return base;
    }

    const granted = await hasPageContentPermission(api, base.url);
    if (!granted) {
      return {
        ...base,
        markdown: null,
        blockedReason: "permission_required",
      };
    }

    if (!api?.scripting?.executeScript || typeof tab.id !== "number") {
      return {
        ...base,
        markdown: null,
        blockedReason: "extract_failed",
      };
    }

    try {
      const results = await api.scripting.executeScript({
        target: { tabId: tab.id },
        func: extractPageInTab,
        args: [MAX_MARKDOWN_BYTES],
      });
      const rawMarkdown = Array.isArray(results) && results[0] ? results[0].result : "";
      return {
        ...base,
        markdown: truncateUtf8(typeof rawMarkdown === "string" ? rawMarkdown : "", MAX_MARKDOWN_BYTES),
        blockedReason: null,
      };
    } catch {
      return {
        ...base,
        markdown: null,
        blockedReason: "extract_failed",
      };
    }
  }

  async function handleListTabs(params) {
    const allTabs = (await api?.tabs?.query?.({})) || [];
    const tabs = [];
    for (const tab of allTabs) {
      if (!tab) continue;
      if (tab.incognito && !params.allowIncognito) {
        continue;
      }
      tabs.push({
        id: typeof tab.id === "number" ? tab.id : null,
        windowId: typeof tab.windowId === "number" ? tab.windowId : null,
        url: typeof tab.url === "string" ? tab.url : "",
        title: typeof tab.title === "string" ? tab.title : "",
        active: Boolean(tab.active),
      });
    }
    return { tabs };
  }

  async function handleFocusOrOpenTab(params) {
    const allTabs = (await api?.tabs?.query?.({})) || [];
    const matched = findBestMatchingTab(allTabs, params.url, params.matchMode, {
      allowIncognito: params.allowIncognito,
    });

    if (matched && typeof matched.id === "number") {
      await api.tabs.update(matched.id, { active: true });
      if (typeof matched.windowId === "number" && api?.windows?.update) {
        await api.windows.update(matched.windowId, { focused: true });
      }
      return {
        action: "focused",
        tabId: matched.id,
        windowId: typeof matched.windowId === "number" ? matched.windowId : null,
        url: typeof matched.url === "string" ? matched.url : params.url,
        title: typeof matched.title === "string" ? matched.title : "",
      };
    }

    const created = await api.tabs.create({ url: params.url, active: true });
    if (typeof created?.windowId === "number" && api?.windows?.update) {
      await api.windows.update(created.windowId, { focused: true });
    }
    return {
      action: "opened",
      tabId: typeof created?.id === "number" ? created.id : null,
      windowId: typeof created?.windowId === "number" ? created.windowId : null,
      url: typeof created?.url === "string" && created.url ? created.url : params.url,
      title: typeof created?.title === "string" ? created.title : "",
    };
  }

  async function handleFocusTab(params) {
    const updated = await api.tabs.update(params.tabId, { active: true });
    const winId =
      typeof params.windowId === "number"
        ? params.windowId
        : typeof updated?.windowId === "number"
          ? updated.windowId
          : null;
    if (winId !== null && api?.windows?.update) {
      await api.windows.update(winId, { focused: true });
    }
    return {
      action: "focused",
      tabId: params.tabId,
      windowId: winId,
      url: typeof updated?.url === "string" ? updated.url : "",
      title: typeof updated?.title === "string" ? updated.title : "",
    };
  }

  async function handleSetFocusRules(_params) {
    const dnr = api?.declarativeNetRequest;
    if (dnr?.getDynamicRules && dnr?.updateDynamicRules) {
      const existingRules = (await dnr.getDynamicRules()) || [];
      const removeRuleIds = existingRules
        .map((rule) => rule?.id)
        .filter((id) => isFlashFocusRuleId(id));
      if (removeRuleIds.length > 0) {
        await dnr.updateDynamicRules({
          removeRuleIds,
          addRules: [],
        });
      }
    }

    focusState = {
      active: false,
      mode: "block",
      domains: [],
      ruleCount: 0,
    };

    return {
      active: false,
      mode: "block",
      ruleCount: 0,
    };
  }

  async function handleIncomingMessage(raw) {
    // Receiving any message proves the native host session is healthy.
    reconnectDelayMs = initialReconnectMs;
    lastError = null;

    const validated = validateIncomingMessage(raw);
    if (!validated.ok) {
      const errResp = buildErrorResponse(validated.id, validated.code, validated.message);
      if (validated.id !== null) {
        postToHost(errResp);
      }
      return errResp;
    }

    const { type, id, params } = validated.request;
    try {
      let response;
      switch (type) {
        case "ping":
          response = buildPongResponse(id, browserName, EXTENSION_VERSION);
          break;
        case "get_active_tab":
          response = buildResponse(id, await handleGetActiveTab(params));
          break;
        case "list_tabs":
          response = buildResponse(id, await handleListTabs(params));
          break;
        case "focus_or_open_tab":
          response = buildResponse(id, await handleFocusOrOpenTab(params));
          break;
        case "focus_tab":
          response = buildResponse(id, await handleFocusTab(params));
          break;
        case "set_focus_rules":
          response = buildResponse(id, await handleSetFocusRules(params));
          break;
        default:
          response = buildErrorResponse(id, "unknown_type", `Unsupported type: ${type}`);
      }

      if (id !== null || type === "ping") {
        postToHost(response);
      }
      return response;
    } catch (err) {
      const errResp = buildErrorResponse(
        id,
        "rpc_failed",
        err instanceof Error ? err.message : "RPC execution failed.",
      );
      if (id !== null) {
        postToHost(errResp);
      }
      return errResp;
    }
  }

  function connect() {
    if (disposed || !api?.runtime?.connectNative) {
      return false;
    }
    if (reconnectTimer !== null) {
      clearTimeoutFn(reconnectTimer);
      reconnectTimer = null;
    }
    if (port) {
      try {
        port.disconnect();
      } catch {
        // Ignore disconnect errors during manual reconnect.
      }
      port = null;
    }

    connecting = true;
    try {
      const nextPort = api.runtime.connectNative(HOST_NAME);
      port = nextPort;
      connected = true;
      connecting = false;
      lastError = null;
      lastPushedTabKey = null;
      lastPushedTabsKey = null;

      nextPort.onMessage.addListener((msg) => {
        void handleIncomingMessage(msg);
      });

      nextPort.onDisconnect.addListener(() => {
        if (port !== nextPort) {
          return;
        }
        port = null;
        connected = false;
        connecting = false;
        if (stabilityTimer !== null) {
          clearTimeoutFn(stabilityTimer);
          stabilityTimer = null;
        }
        lastError =
          (api?.runtime?.lastError && api.runtime.lastError.message) ||
          "Native messaging host disconnected.";
        scheduleReconnect();
      });

      if (stabilityTimer !== null) {
        clearTimeoutFn(stabilityTimer);
      }
      stabilityTimer = setTimeoutFn(() => {
        stabilityTimer = null;
        if (connected) {
          reconnectDelayMs = initialReconnectMs;
        }
      }, 5000);

      postToHost(buildHelloMessage(browserName, EXTENSION_VERSION));
      scheduleActiveTabPush(true);
      scheduleTabsSnapshotPush(true);
      return true;
    } catch (err) {
      port = null;
      connected = false;
      connecting = false;
      lastError = err instanceof Error ? err.message : "Failed to connect to native host.";
      scheduleReconnect();
      return false;
    }
  }

  async function getStatus() {
    let hasContentPermission = false;
    try {
      if (api?.permissions?.contains) {
        hasContentPermission = Boolean(
          await api.permissions.contains({ origins: [...CONTENT_HOST_ORIGINS] }),
        );
      }
    } catch {
      hasContentPermission = false;
    }

    return {
      connected,
      connecting,
      browser: browserName,
      version: EXTENSION_VERSION,
      lastError,
      hasContentPermission,
      focus: {
        active: focusState.active,
        mode: focusState.mode,
        domainCount: focusState.domains.length,
        ruleCount: focusState.ruleCount,
      },
    };
  }

  function registerListeners() {
    api?.tabs?.onCreated?.addListener(() => {
      scheduleTabsSnapshotPush(false);
    });

    api?.tabs?.onRemoved?.addListener(() => {
      scheduleTabsSnapshotPush(false);
    });

    api?.tabs?.onActivated?.addListener(() => {
      scheduleActiveTabPush(false);
      scheduleTabsSnapshotPush(false);
    });

    api?.tabs?.onUpdated?.addListener((_tabId, changeInfo, tab) => {
      const relevantChange =
        changeInfo?.url !== undefined ||
        changeInfo?.title !== undefined ||
        changeInfo?.status === "complete";
      if (!relevantChange) {
        return;
      }
      scheduleTabsSnapshotPush(false);
      if (tab?.active) {
        scheduleActiveTabPush(false);
      }
    });

    api?.windows?.onRemoved?.addListener(() => {
      scheduleTabsSnapshotPush(false);
    });

    api?.windows?.onFocusChanged?.addListener((windowId) => {
      const noneId = api?.windows?.WINDOW_ID_NONE ?? -1;
      if (windowId !== noneId) {
        scheduleActiveTabPush(false);
      }
    });

    api?.runtime?.onMessage?.addListener((message, _sender, sendResponse) => {
      if (!message || typeof message !== "object") {
        return false;
      }
      if (message.type === "popup_get_status") {
        void getStatus().then(sendResponse);
        return true;
      }
      if (message.type === "popup_reconnect") {
        reconnectDelayMs = initialReconnectMs;
        connect();
        void getStatus().then(sendResponse);
        return true;
      }
      return false;
    });
  }

  function start() {
    registerListeners();
    connect();
  }

  function dispose() {
    disposed = true;
    clearTimers();
    if (port) {
      try {
        port.disconnect();
      } catch {
        // Ignore cleanup errors.
      }
      port = null;
    }
    connected = false;
    connecting = false;
  }

  return {
    start,
    connect,
    dispose,
    getStatus,
    pushActiveTabNow,
    scheduleActiveTabPush,
    pushTabsSnapshotNow,
    scheduleTabsSnapshotPush,
    handleIncomingMessage,
    handleGetActiveTab,
    handleListTabs,
    handleFocusOrOpenTab,
    handleFocusTab,
    handleSetFocusRules,
  };
}

const extensionApi = globalThis.browser || globalThis.chrome;
if (extensionApi?.runtime?.connectNative) {
  const controller = createController(extensionApi);
  controller.start();
}
