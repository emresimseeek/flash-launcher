# Building the Safari Web Extension

Flash's browser extension ships standard Manifest V3 ES modules (`manifest.safari.json`) with zero external dependencies, ready to wrap for Safari 16.4+ on macOS using Apple's `safari-web-extension-converter`.

## Prerequisites

- macOS 13+ with Xcode 15+ installed (`xcode-select --install` / Xcode Command Line Tools)
- Safari 16.4+
- Node.js 24+

## 1. Assemble the Safari WebExtension bundle

From `extensions/browser/`:

```bash
node scripts/build.mjs --target safari --out /tmp/flash-browser-dist
```

This writes the self-contained MV3 bundle (`manifest.json` + `src/`) into `/tmp/flash-browser-dist/safari`.

## 2. Generate the Xcode Safari Web Extension project

Run Apple's converter against the assembled Safari directory:

```bash
xcrun safari-web-extension-converter /tmp/flash-browser-dist/safari \
  --project-location /tmp/flash-safari-xcode \
  --app-name "Flash Browser Bridge" \
  --bundle-identifier app.flashlauncher.browser.safari \
  --macos-only \
  --swift \
  --no-open
```

## 3. Build & Enable in Safari

1. Open `/tmp/flash-safari-xcode/Flash Browser Bridge/Flash Browser Bridge.xcodeproj` in Xcode.
2. Select your Apple Development team for signing on both the host app and Safari Web Extension targets.
3. Build and run (`Cmd+R`) once to register the extension with Safari.
4. In Safari, open **Settings -> Extensions** and enable **Flash Browser Bridge**.
   - For local unsigned/ad-hoc testing, enable **Develop -> Allow Unsigned Extensions** in Safari first.

## Native Messaging Bridge Note

Safari Web Extensions route `browser.runtime.connectNative("app.flashlauncher.browser")` through the containing macOS app extension's `SafariWebExtensionHandler`. Forward incoming messages from `SafariWebExtensionHandler.beginRequest(with:)` to Flash's `flash browser-host` CLI helper (`Flash.app/Contents/Helpers/flash browser-host`) or the authenticated loopback bridge described in `ARCHITECTURE.md`.
