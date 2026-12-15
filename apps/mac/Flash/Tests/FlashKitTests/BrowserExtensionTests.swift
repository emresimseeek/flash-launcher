import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Real core in a hermetic temporary `Scratch` folder; never touches live user data or browser
/// Native Messaging manifests in `~/Library/Application Support`.
@MainActor
private final class BrowserCoreFixture {
    let scratch: Scratch
    let core: Core
    var bridgeEvents = 0

    init(_ name: String) throws {
        scratch = Scratch(name)
        let box = BrowserEventBox()
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot,
            features: [.snippetTemplates],
            randomKey: [UInt8](repeating: 0x42, count: 32),
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { event in
            if case .browserBridgeChanged = event { box.fire?() }
        }
        box.fire = { [weak self] in
            self?.bridgeEvents += 1
        }
    }
}

@MainActor
private final class BrowserEventBox {
    var fire: (@MainActor () -> Void)?
}

private let sampleBrowserStateJSON = """
    {
      "enabled": true,
      "running": true,
      "port": 54321,
      "hostId": "app.flashlauncher.browser",
      "connectedBrowsers": [
        {"id": 1, "browser": "chrome", "version": "0.1.9", "connectedAtMs": 1700000000000}
      ],
      "connectedCount": 1,
      "installedBrowsers": ["chrome"],
      "detectedBrowsers": [
        {"id": "chrome", "name": "Google Chrome", "family": "chromium", "detected": true, "installed": true},
        {"id": "firefox", "name": "Firefox", "family": "mozilla", "detected": true, "installed": false}
      ],
      "focusBlockingEnabled": true,
      "focusRulesActive": true,
      "focusMode": "block",
      "focusDomainCount": 3,
      "allowPageContent": true,
      "allowIncognitoContext": false,
      "preferExistingTabMatch": "origin_path",
      "sensitiveDomains": ["vault.example.com"]
    }
    """

@MainActor
@Suite struct BrowserExtensionTests {
    // MARK: Symbols & Palette

    @Test func allFiveBrowserCommandsHaveValidSymbolsAndSkyTone() {
        let expected: [(key: String, symbol: String)] = [
            ("browser.extension_settings", "puzzlepiece.extension"),
            ("browser.copy_active_tab_url", "link"),
            ("browser.copy_active_tab_markdown", "doc.richtext"),
            ("browser.ask_ai_about_tab", "sparkles"),
            ("browser.install_native_host", "arrow.down.circle"),
        ]
        for entry in expected {
            #expect(CommandSymbols.ownSymbol(forIconKey: entry.key) == entry.symbol, "\(entry.key)")
            #expect(NSImage(systemSymbolName: entry.symbol, accessibilityDescription: nil) != nil, "\(entry.symbol)")
            let row = ResultRow(title: entry.key, iconKey: entry.key, kind: ResultRow.commandKind)
            #expect(FlashIconTone.forResultRow(row) == .sky, "\(entry.key) should use .sky")
        }
        #expect(CommandSymbols.symbol(forIconKey: "browser.future_command") == "puzzlepiece.extension")
        #expect(FlashIconTone.forSettingsPage(.browserExtension) == .sky)
        #expect(SettingsPage.browserExtension.rawValue == "Browser Extension")
        #expect(SettingsPage.browserExtension.axName == "browser-extension")
        #expect(NSImage(systemSymbolName: SettingsPage.browserExtension.symbol, accessibilityDescription: nil) != nil)
    }

    // MARK: Real Core Settings Round-Trip & Validation

    @Test func realCoreBrowserSettingsRoundTripAndValidation() throws {
        let f = try BrowserCoreFixture("browser-settings")
        let model = BrowserExtensionSettingsModel(core: f.core, flashBinPathProvider: { nil })

        // Verify defaults
        #expect(model.isEnabled)
        #expect(model.allowPageContent)
        #expect(!model.allowIncognitoContext)
        #expect(model.focusWebsiteBlocking)
        #expect(model.preferExistingTabMatch == "origin_path")
        #expect(model.sensitiveDomains.isEmpty)
        #expect(model.bridgeState?.hostId == "app.flashlauncher.browser")
        #expect(!model.isBridgeRunning, "zero idle listener until host is installed or explicitly started")

        // Mutate every setting
        model.setAllowPageContent(false)
        model.setAllowIncognitoContext(true)
        model.setFocusWebsiteBlocking(false)
        model.setPreferExistingTabMatch("host")
        model.sensitiveDomainInput = "Internal.Bank.Local"
        model.addSensitiveDomain()
        model.addSensitiveDomain("payroll.corp")
        #expect(model.errorText == nil)
        #expect(model.sensitiveDomains == ["internal.bank.local", "payroll.corp"])

        // Validation rejects invalid match mode and empty/control-char domains
        model.setPreferExistingTabMatch("invalid_mode")
        #expect(model.errorText != nil)
        #expect(model.preferExistingTabMatch == "host")

        model.errorText = nil
        model.addSensitiveDomain("   ")
        #expect(model.errorText != nil)

        model.errorText = nil
        model.addSensitiveDomain("bad\ndomain.com")
        #expect(model.errorText != nil)

        // Reload in fresh model to prove persistence in core
        let reloaded = BrowserExtensionSettingsModel(core: f.core, flashBinPathProvider: { nil })
        #expect(!reloaded.allowPageContent)
        #expect(reloaded.allowIncognitoContext)
        #expect(!reloaded.focusWebsiteBlocking)
        #expect(reloaded.preferExistingTabMatch == "host")
        #expect(reloaded.sensitiveDomains == ["internal.bank.local", "payroll.corp"])

        // Remove domain and confirm persistence
        reloaded.removeSensitiveDomain("internal.bank.local")
        #expect(reloaded.sensitiveDomains == ["payroll.corp"])

        reloaded.setEnabled(false)
        #expect(!reloaded.isEnabled)

        model.detach()
        reloaded.detach()
    }

    // MARK: Real Core Bridge Start/Stop, Detect & Focus Rules

    @Test func realCoreBridgeStateDetectStartStopAndPushFocusRules() throws {
        let f = try BrowserCoreFixture("browser-bridge-lifecycle")
        let model = BrowserExtensionSettingsModel(core: f.core, flashBinPathProvider: { nil })

        // Detect browsers works hermetically without modifying disk
        let detected = model.detectBrowsers()
        #expect(!detected.isEmpty)
        #expect(detected.contains { $0.id == "chrome" })
        #expect(detected.contains { $0.id == "firefox" })

        // Start bridge -> ephemeral loopback port bound, redacted state never leaks token
        #expect(model.startBridge())
        #expect(model.isBridgeRunning)
        #expect(model.bridgePort > 0)
        #expect(model.statusBadgeTitle == "Listening")

        let rawState = try f.core.browserStateJSON()
        #expect(!rawState.contains("token"), "bridge state JSON must never expose auth tokens")

        // Push focus rules succeeds cleanly even when Focus is idle
        let pushed = try #require(model.pushFocusRules())
        #expect(pushed.ok)
        #expect(!pushed.active)

        // Stop bridge -> port clears to 0
        #expect(model.stopBridge())
        #expect(!model.isBridgeRunning)
        #expect(model.bridgePort == 0)
        #expect(model.statusBadgeTitle == "Stopped")

        model.detach()
    }

    // MARK: Quicklinks Prefer Existing Tab Round-Trip & Fallback

    @Test func realCoreQuicklinkPreferExistingTabRoundTrip() throws {
        let f = try BrowserCoreFixture("browser-quicklink-tab")
        let settings = SettingsModel(
            core: f.core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil,
            proxyReader: SystemProxyReader(copySettings: { [:] }))
        defer { settings.detach() }

        settings.putQuicklink(
            id: nil, name: "Docs", link: "https://docs.example.com", openWith: "", tags: "dev",
            opensInFlash: false, preferExistingTab: true)
        let saved = try #require(settings.quicklinks.first { $0.name == "Docs" })
        #expect(saved.preferExistingTab)
        #expect(!saved.opensInFlash)

        let rendered = try f.core.renderQuicklink(id: saved.id, request: SnippetRenderRequest())
        #expect(rendered.link == "https://docs.example.com")
        #expect(rendered.preferExistingTab)

        // Toggle preferExistingTab off via update
        settings.putQuicklink(
            id: saved.id, name: "Docs", link: "https://docs.example.com", openWith: "", tags: "dev",
            opensInFlash: false, preferExistingTab: false)
        let updated = try #require(settings.quicklinks.first { $0.id == saved.id })
        #expect(!updated.preferExistingTab)
    }

    @Test func openQuicklinkPrefersExistingTabAndFallsBackWhenExtensionUnavailable() {
        let core = FakeCore()
        core.state.withLock {
            $0.renderedQuicklinks[1] = RenderedQuicklink(
                link: "https://github.com/issues", launch: "", kind: .url, opensInFlash: false,
                preferExistingTab: true)
            $0.browserReplies["focus_or_open_tab"] =
                #"{"ok":true,"handled":true,"action":"focused","browser":"chrome","tabId":42,"windowId":1}"#
        }

        let handled = BrowserExtensionBridge.focusOrOpenTab(core: core, url: "https://github.com/issues")
        #expect(handled)
        let sent = core.browserCommands(op: "focus_or_open_tab")
        #expect(sent.count == 1)
        #expect(sent[0].contains("github.com"))

        // When no extension is connected, handled == false -> caller falls back to openURL
        core.state.withLock {
            $0.browserReplies["focus_or_open_tab"] =
                #"{"ok":true,"handled":false,"action":"unavailable","browser":null,"tabId":null,"windowId":null}"#
        }
        let fallback = BrowserExtensionBridge.focusOrOpenTab(core: core, url: "https://github.com/issues")
        #expect(!fallback)

        // Verify AppDelegate.onOpenQuicklink fallback wiring end-to-end
        let scratch = Scratch("browser-quicklink-fallback")
        let harness = DelegateHarness(scratch: scratch)
        let performer = FakePerformer()
        harness.services.performer = performer
        harness.core.state.withLock {
            $0.renderedQuicklinks[1] = RenderedQuicklink(
                link: "https://github.com/issues", launch: "", kind: .url, opensInFlash: false,
                preferExistingTab: true)
            $0.browserReplies["focus_or_open_tab"] =
                #"{"ok":true,"handled":true,"action":"focused","browser":"chrome","tabId":42,"windowId":1}"#
        }
        let app = AppDelegate(services: harness.services)
        app.start()
        defer { app.shutdown() }

        // First: extension handles it -> performer.open MUST NOT be called
        app.executor?.perform(.openQuicklink(id: 1, inlineArg: "", alternate: false), row: nil, origin: .hotkey)
        #expect(performer.urls.isEmpty, "extension handled tab focus; OS open should be skipped")

        // Second: extension unavailable -> falls back cleanly to normal URL open
        harness.core.state.withLock {
            $0.browserReplies["focus_or_open_tab"] =
                #"{"ok":true,"handled":false,"action":"unavailable","browser":null,"tabId":null,"windowId":null}"#
        }
        app.executor?.perform(.openQuicklink(id: 1, inlineArg: "", alternate: false), row: nil, origin: .hotkey)
        #expect(performer.urls.map(\.absoluteString) == ["https://github.com/issues"])
    }

    // MARK: Scripted Model & Commands

    @Test func scriptedModelInstallUninstallAndStateBadge() throws {
        let core = FakeCore()
        core.state.withLock {
            $0.browserState = sampleBrowserStateJSON
            $0.browserReplies["install_host"] = """
                {"ok":true,"installed":["chrome"],"failed":[],"launcherName":"flash-browser-host.sh",\
                "state":\(sampleBrowserStateJSON)}
                """
            $0.browserReplies["uninstall_host"] = """
                {"ok":true,"removed":["chrome"],"state":\(sampleBrowserStateJSON)}
                """
        }

        let model = BrowserExtensionSettingsModel(
            core: core,
            flashBinPathProvider: { "/Applications/Flash.app/Contents/Helpers/flash" })
        #expect(model.connectedCount == 1)
        #expect(model.statusBadgeTitle == "1 Connected")
        #expect(model.focusRulesActive)
        #expect(model.focusDomainCount == 3)

        model.customExtensionID = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        let installed = try #require(model.installHost(browsers: ["chrome"]))
        #expect(installed.installed == ["chrome"])
        let installCmd = try #require(core.browserCommands(op: "install_host").last)
        let installPayload = try #require(
            try JSONSerialization.jsonObject(with: Data(installCmd.utf8)) as? [String: Any])
        #expect(installPayload["flashBinPath"] as? String == "/Applications/Flash.app/Contents/Helpers/flash")
        #expect(installPayload["extensionId"] as? String == "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")

        let removed = try #require(model.uninstallHost(browsers: ["chrome"]))
        #expect(removed.removed == ["chrome"])
        #expect(core.browserCommands(op: "uninstall_host").count == 1)
    }

    @Test func appDelegateBrowserCommandsCopyUrlMarkdownAndAskAi() {
        let scratch = Scratch("browser-app-commands")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments += ["--timing-file", scratch.sub("timing"), "--system-runner", "record"]
        harness.core.state.withLock {
            $0.browserState = sampleBrowserStateJSON
            $0.browserReplies["active_tab"] = """
                {"ok":true,"available":true,"browser":"chrome","url":"https://flashlauncher.app/docs",\
                "title":"Flash Docs","markdown":"# Flash Docs\\nHello world.","tabId":7,"windowId":1,"incognito":false}
                """
        }
        let app = AppDelegate(services: harness.services)
        app.start()
        defer { app.shutdown() }

        app.runFlashCommand("browser_copy_url")
        #expect(harness.pasteboard.copies.last == "https://flashlauncher.app/docs")

        app.runFlashCommand("browser_copy_markdown")
        #expect(harness.pasteboard.copies.last == "# Flash Docs\nHello world.")

        app.runFlashCommand("browser_settings")
        #expect(app.settingsModel?.page == SettingsPage.browserExtension)

        // `.browserBridgeChanged` refreshes the settings model without crashing
        app.handle(.browserBridgeChanged)
        #expect(app.settingsModel?.browserExtension.connectedCount == 1)

        // `browser_ask_ai` opens Quick AI prefilled with `@window `
        app.runFlashCommand("browser_ask_ai")
        #expect(app.aiQuick?.model?.prompt == "@window ")
    }

    // MARK: Flash AI @window Context Chip

    @Test func aiContextTagSupportsWindowChipAndDropsBrowser() {
        #expect(!AiContextTag.allCases.map(\.rawValue).contains("@browser"))
        #expect(AiContextTag.allCases.contains(.window))
        #expect(AiContextTag.window.rawValue == "@window")
        #expect(NSImage(systemSymbolName: AiContextTag.window.symbol, accessibilityDescription: nil) != nil)
        #expect(AiContextTag.mentioned(in: "Summarize @window please") == [.window])
        #expect(AiContextTag.mentioned(in: "Compare @APP and @clipboard") == [.clipboard, .window])
        #expect(AiContextTag.mentioned(in: "email@window.com").isEmpty)
        #expect(AiContextChips.toggled(.window, in: "Summarize") == "Summarize @window ")
        #expect(AiContextChips.toggled(.window, in: "Summarize @window") == "Summarize")
    }

    @Test func settingsOpensOnBrowserExtensionPage() {
        let model = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil,
            proxyReader: SystemProxyReader(copySettings: { [:] }))
        model.focus(.browserExtension)
        #expect(model.page == .browserExtension)
        #expect(SettingsSidebar.extensionPages.contains(.browserExtension))
        model.detach()
    }
}
