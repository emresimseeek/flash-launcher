# Flash Browser Bridge WebExtension

Cross-browser Manifest V3 WebExtension connecting Chromium-based browsers (Chrome, Arc, Brave, Edge, Chromium), Gecko browsers (Firefox, Zen), and Safari to the local **Flash** desktop launcher over Native Messaging (`app.flashlauncher.browser`).

## Privacy & Architecture Guarantees

- **100% Local-First:** Zero external servers, zero telemetry, zero remote fonts or CDNs, strict CSP (`connect-src 'none'`).
- **Zero Third-Party Dependencies:** Vanilla ES modules with Node.js 24 built-in `node:test` and `scripts/build.mjs`.
- **Minimal Permissions by Default:** Active tab metadata, quicklink tab switching (`focus_or_open_tab`), and Flash Focus website blocking (`declarativeNetRequest`) require **zero** host permissions.
- **Opt-In Page Content Extraction:** Reading page Markdown for `@browser` and `{browser-tab:markdown}` uses `optional_host_permissions` (`http://*/*`, `https://*/*`), toggled from the extension popup. Extraction runs strictly on-demand, caps output at 16 KB UTF-8, strips `<script>`, `<style>`, `<noscript>`, `<template>`, password/credit-card/hidden inputs, and `[data-sensitive]` elements, and automatically skips incognito tabs, internal browser schemes, and sensitive auth/banking/password-manager domains.

## Directory Layout

- `manifest.chromium.json` — MV3 `service_worker` manifest for Chrome, Arc, Brave, Edge, and Chromium.
- `manifest.firefox.json` — MV3 `background.scripts` manifest (`browser@flashlauncher.app`) for Firefox and Zen.
- `manifest.safari.json` — MV3 manifest for Safari (see [SAFARI.md](./SAFARI.md)).
- `src/protocol.js` — Wire message validation, URL matching (`exact`, `origin_path`, `host`), domain normalization, and `declarativeNetRequest` Focus rule compiler (`block` and `allow` modes).
- `src/extract.js` — Sanitized DOM/HTML -> Markdown extractor (<= 16 KB cap) and sensitivity policy checks.
- `src/background.js` — Native Messaging client with exponential backoff reconnect, 150ms debounced active tab push, and RPC handlers (`ping`, `get_active_tab`, `list_tabs`, `focus_or_open_tab`, `set_focus_rules`).
- `src/blocked.{html,css,js}` — Local dark "Blocked by Flash Focus" redirect page.
- `src/popup.{html,css,js}` — Extension popup for Native Host status, Focus badge, and optional page-content permission toggle.
- `scripts/build.mjs` — Assembles `chromium`, `firefox`, and `safari` bundles without external bundlers.
- `test/extension.test.mjs` — Node.js 24 (`node:test`) unit and mocked `chrome.*` integration tests.

## Building & Loading Locally

```bash
# Build all targets into a temporary directory
node scripts/build.mjs --out /tmp/flash-browser-dist

# Or build a single target (chromium | firefox | safari)
node scripts/build.mjs --target chromium --out /tmp/flash-browser-dist
```

- **Chrome / Arc / Brave / Edge / Chromium:** Open `chrome://extensions`, enable **Developer mode**, click **Load unpacked**, and select `/tmp/flash-browser-dist/chromium`.
- **Firefox / Zen:** Open `about:debugging#/runtime/this-firefox`, click **Load Temporary Add-on…**, and select `/tmp/flash-browser-dist/firefox/manifest.json`.
- **Safari:** Follow [SAFARI.md](./SAFARI.md).

## Running Tests

Requires Node.js 24+:

```bash
node --test test/extension.test.mjs
```
