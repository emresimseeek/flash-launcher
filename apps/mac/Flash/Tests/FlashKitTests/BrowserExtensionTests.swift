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

    init(_ name: String) throws {
        scratch = Scratch(name)
        let dataDir = scratch.url.appending(path: "data")
        // Seed a legacy host launcher to prove startup still never auto-starts the bridge.
        let browserDir = dataDir.appending(path: "browser")
        try FileManager.default.createDirectory(at: browserDir, withIntermediateDirectories: true)
        try "#!/bin/sh\nexit 0\n".write(
            to: browserDir.appending(path: "flash-browser-host.sh"), atomically: true, encoding: .utf8)

        core = try Core(
            dataDirectory: dataDir, decimalSeparator: .dot,
            features: [.snippetTemplates, .calendar],
            randomKey: [UInt8](repeating: 0x42, count: 32),
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { _ in }
    }
}

@MainActor
@Suite struct BrowserExtensionTests {
    @Test func settingsSidebarAndPagesExcludeBrowserExtension() {
        #expect(!SettingsPage.allCases.map(\.rawValue).contains("Browser Extension"))
        #expect(!SettingsPage.allCases.map(\.axName).contains("browser-extension"))
        #expect(!SettingsSidebar.extensionPages.map(\.rawValue).contains("Browser Extension"))
    }

    @Test func commandSymbolsExcludeRemovedBrowserExtensionAndScrollCapture() {
        let removed = [
            "tool.scroll_stitcher",
            "browser.extension_settings",
            "browser.copy_active_tab_url",
            "browser.copy_active_tab_markdown",
            "browser.ask_ai_about_tab",
            "browser.install_native_host",
        ]
        for key in removed {
            #expect(CommandSymbols.ownSymbol(forIconKey: key) == nil, "\(key) should not have an own symbol")
        }
    }

    @Test func realCoreDoesNotAutoStartBridgeAndHidesRetiredCommands() throws {
        let f = try BrowserCoreFixture("browser-bridge-retired")

        let rawState = try f.core.browserStateJSON()
        let state = try #require(BrowserExtensionJSON.decode(BrowserExtensionState.self, rawState))
        #expect(!state.running, "native messaging bridge must never auto-start on startup")
        #expect(state.port == 0)
        #expect(!rawState.contains("token"))

        let commands = try f.core.commandList()
        let keys = Set(commands.map(\.itemKey))
        for retiredKey in [
            "commands:tool.scroll_stitcher",
            "commands:browser.extension_settings",
            "commands:browser.copy_active_tab_url",
            "commands:browser.copy_active_tab_markdown",
            "commands:browser.ask_ai_about_tab",
            "commands:browser.install_native_host",
        ] {
            #expect(!keys.contains(retiredKey), "\(retiredKey) must not appear in core command list")
        }
        for cmd in commands {
            let lower = cmd.title.lowercased()
            #expect(!lower.contains("scroll capture"), "unexpected command: \(cmd.title)")
            #expect(!lower.contains("scroll stitcher"), "unexpected command: \(cmd.title)")
            #expect(!lower.contains("browser extension"), "unexpected command: \(cmd.title)")
            #expect(!lower.contains("outlook"), "unexpected command: \(cmd.title)")
        }
    }

    @Test func quicklinkOpensDirectlyWithoutBrowserExtensionBridge() {
        let scratch = Scratch("browser-quicklink-direct")
        let harness = DelegateHarness(scratch: scratch)
        let performer = FakePerformer()
        harness.services.performer = performer
        harness.core.state.withLock {
            $0.renderedQuicklinks[1] = RenderedQuicklink(
                link: "https://github.com/issues", launch: "", kind: .url, opensInFlash: false,
                preferExistingTab: true)
        }
        let app = AppDelegate(services: harness.services)
        app.start()
        defer { app.shutdown() }

        app.executor?.perform(.openQuicklink(id: 1, inlineArg: "", alternate: false), row: nil, origin: .hotkey)
        #expect(performer.urls.map(\.absoluteString) == ["https://github.com/issues"])
        #expect(harness.core.browserCommands(op: "focus_or_open_tab").isEmpty)
        app.handle(.browserBridgeChanged)
    }

    @Test func menuBarCaptureSectionExcludesScrollCapture() {
        let model = AppModel()
        let actions = MenuActions(open: {}, openLogFolder: {}, quit: {})
        let controller = MainMenuBarController(model: model) { actions }
        let menu = NSMenu()
        controller.populateRootMenu(menu, actions: actions)

        func collectTitles(_ m: NSMenu) -> [String] {
            var out: [String] = []
            for item in m.items {
                if !item.title.isEmpty { out.append(item.title) }
                if let sub = item.submenu { out.append(contentsOf: collectTitles(sub)) }
            }
            return out
        }

        let titles = collectTitles(menu).map { $0.lowercased() }
        #expect(!titles.contains { $0.contains("scroll") && ($0.contains("capture") || $0.contains("stitcher")) })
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
}
