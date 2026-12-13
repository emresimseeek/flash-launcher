import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Real `Core` in a hermetic temporary `Scratch` folder with an in-memory Keychain secret store;
/// never touches user data or macOS login Keychain.
@MainActor
private final class StudioCoreFixture {
    let scratch: Scratch
    let core: Core
    var studioEvents = 0

    init(_ name: String) throws {
        scratch = Scratch(name)
        let box = StudioEventBox()
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.snippetTemplates, .notes],
            randomKey: [UInt8](repeating: 0x5A, count: 32),
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { event in
            if case .studioChanged = event { box.fire?() }
        }
        box.fire = { [weak self] in
            self?.studioEvents += 1
        }
    }
}

@MainActor
private final class StudioEventBox {
    var fire: (@MainActor () -> Void)?
}

@MainActor
@Suite(.serialized) struct StudioM7Tests {
    @Test("All 3 studio.* commands have valid macOS SF Symbols, namespace fallback, and violet tone")
    func studioCommandsAndSymbols() throws {
        let expected: [(key: String, symbol: String)] = [
            ("studio.theme_studio", "paintpalette"),
            ("studio.widgets", "square.grid.2x2"),
            ("studio.e2ee_settings", "key.icloud"),
        ]
        for entry in expected {
            #expect(CommandSymbols.ownSymbol(forIconKey: entry.key) == entry.symbol)
            #expect(
                NSImage(systemSymbolName: entry.symbol, accessibilityDescription: nil) != nil,
                "Missing macOS SF Symbol \(entry.symbol) for \(entry.key)")
            let row = ResultRow(title: entry.key, iconKey: entry.key, kind: ResultRow.commandKind)
            #expect(FlashIconTone.forResultRow(row) == .violet)
        }
        #expect(CommandSymbols.ownSymbol(forIconKey: "studio.backup_now") == nil)
        #expect(CommandSymbols.ownSymbol(forIconKey: "studio.byo_sync_now") == nil)
        #expect(CommandSymbols.symbol(forIconKey: "studio.future_command") == "paintpalette")
        #expect(FlashIconTone.forSettingsPage(.themeStudio) == .violet)
        #expect(FlashIconTone.forSettingsPage(.widgets) == .violet)

        // Verify all widget semantic icon tokens resolve to real macOS SF Symbols too.
        for token in ["calendar", "music", "note", "sparkles", "puzzle", "unknown"] {
            let sym = WidgetMetrics.symbolName(for: token)
            #expect(NSImage(systemSymbolName: sym, accessibilityDescription: nil) != nil, "Widget symbol \(sym)")
        }
    }

    @Test("Theme Studio save, WCAG AA contrast, live preview, activate, export/import, and CustomThemeStore recoloring")
    func themeStudioEndToEnd() throws {
        defer {
            CustomThemeStore.shared.reset()
            FlashThemeStore.shared.resetToDefaults()
        }
        let fx = try StudioCoreFixture("m7-theme-studio")
        let model = ThemeStudioModel(core: fx.core)
        defer { model.detach() }

        // Draft high-contrast dark custom theme and evaluate WCAG 2.1 AA.
        model.draft = ThemeDocumentDTO(
            id: "obsidian-neon",
            name: "Obsidian Neon",
            author: "Studio Test",
            appearance: "dark",
            glass: ThemeGlassDTO(opacity: 0.84, tintAlpha: 0.22, blurStyle: "regular"),
            palette: ThemePaletteInputDTO(
                surface: "#101218",
                surfaceElevated: "#181C26",
                border: "#323A4E",
                textPrimary: "#F4F7FC",
                textSecondary: "#B8C4D8",
                accent: "#4F8BFF"
            )
        )
        model.evaluateDraftContrast(applyPreview: true)
        #expect(model.contrastReport?.passesAA == true)
        #expect(CustomThemeStore.shared.livePreviewPalette?.id == "obsidian-neon")
        #expect(FlashThemeStore.shared.customPalette?.id == "obsidian-neon")
        #expect(FlashThemeStore.activeGlassOpacity == CGFloat(0.84))
        #expect(FlashThemeStore.activeGlassTintAlpha == CGFloat(0.22))

        // Low-contrast draft flags WCAG AA failure without crashing.
        model.draft.palette.textPrimary = "#222633"
        model.evaluateDraftContrast(applyPreview: false)
        #expect(model.contrastReport?.passesAA == false)

        // Restore readable contrast, save & activate.
        model.draft.palette.textPrimary = "#F4F7FC"
        let saved = model.saveDraft(activate: true)
        #expect(saved?.id == "obsidian-neon")
        #expect(model.activeThemeId == "obsidian-neon")
        #expect(CustomThemeStore.shared.activePalette?.id == "obsidian-neon")
        #expect(CustomThemeStore.shared.livePreviewPalette == nil)
        #expect(FlashThemeStore.shared.paletteID.contains("custom.obsidian-neon"))

        // Verify resolved accent color in FlashThemeStore matches custom theme.
        let resolvedAccent = FlashThemeStore.shared.resolveNSColor(.accentFill)
        let packed = FlashColor.packSRGB(resolvedAccent)
        #expect(packed == 0x4F8B_FFFF)

        // Export and re-import under a new slug.
        let exported = try #require(model.exportTheme(id: "obsidian-neon"))
        #expect(exported.fileName == "obsidian-neon.flashtheme")
        #expect(exported.json.contains("\"flash-theme\""))
        let importedJSON = exported.json.replacingOccurrences(of: "\"obsidian-neon\"", with: "\"obsidian-imported\"")
        let imported = model.importTheme(json: importedJSON)
        #expect(imported?.id == "obsidian-imported")
        #expect(model.themes.count == 2)

        // Deactivate returns to built-in Flash theme.
        model.deactivateCustomTheme()
        #expect(model.activeThemeId.isEmpty)
        #expect(CustomThemeStore.shared.activePalette == nil)
        #expect(FlashThemeStore.shared.customPalette == nil)
    }

    @Test("Root Search Widgets stay strictly off/unmounted by default and activate via Option+Cmd+1 when enabled")
    func widgetsDefaultOffAndOptInShortcut() throws {
        let fx = try StudioCoreFixture("m7-widgets")
        let initial = try #require(StudioJSON.state(from: fx.core))
        #expect(initial.widgets.enabled == false)
        #expect(initial.widgets.cards.isEmpty)

        // Verify PanelCommand maps Option+Cmd+1..9 to .openWidget(slot) without affecting Cmd+1..9.
        #expect(
            PanelCommand.forKey(characters: "1", modifiers: [.command, .option], keyCode: UInt16(kVK_ANSI_1))
                == .openWidget(1))
        #expect(
            PanelCommand.forKey(characters: "1", modifiers: .command, keyCode: UInt16(kVK_ANSI_1))
                == .openRow(1))

        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: fx.core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler))
        controller.core = fx.core
        controller.wireWidgetStripCallbacks()
        controller.show()
        controller.refreshWidgets()

        // Default off: widget strip is hidden, unmounted, and 0 px.
        #expect(controller.content.showsWidgetStrip == false)
        #expect(controller.content.widgetStrip.isHidden == true)
        #expect(controller.content.widgetStrip.superview == nil)
        #expect(controller.content.widgetStrip.frame == .zero)

        // Opt in via ThemeStudioModel.
        let studioModel = ThemeStudioModel(core: fx.core)
        defer { studioModel.detach() }
        studioModel.setWidgetsEnabled(true)
        #expect(studioModel.widgetsEnabled == true)

        controller.refreshWidgets()
        controller.content.layoutSubtreeIfNeeded()
        #expect(controller.content.showsWidgetStrip == true)
        #expect(controller.content.widgetStrip.isHidden == false)
        #expect(controller.content.widgetStrip.superview != nil)
        #expect(controller.content.widgetStrip.frame.height == WidgetMetrics.stripHeight)
        #expect(!controller.content.widgetStrip.cards.isEmpty)

        // Option+Cmd+1 activates slot 1 and routes through Rust widgets_action.
        var receivedOutcome: WidgetActionOutcomeDTO?
        controller.onWidgetAction = { outcome in
            receivedOutcome = outcome
        }
        #expect(controller.activateWidget(slot: 1) == true)
        #expect(receivedOutcome != nil)
        #expect(receivedOutcome?.dispatch == "flash_command")
        #expect(receivedOutcome?.target == "calendar")

        // Typing a query hides the widget strip immediately.
        controller.content.field.stringValue = "settings"
        session.textChanged("settings")
        controller.refreshContent()
        #expect(controller.content.showsWidgetStrip == false)
    }

    @Test("Cloud Sync E2EE enables, reveals/copies Recovery Key transiently, unlocks, and disables")
    func cloudE2eeLifecycle() throws {
        let fx = try StudioCoreFixture("m7-cloud-e2ee")
        var copiedTransiently: String?
        let model = BackupSyncSettingsModel(core: fx.core) { text in
            copiedTransiently = text
        }
        defer { model.detach() }

        #expect(model.cloudE2ee?.enabled == false)
        let enabled = try #require(model.enableE2ee())
        #expect(enabled.enabled == true)
        #expect(enabled.recoveryKey.hasPrefix("FLSH-"))
        #expect(!enabled.keyFingerprint.isEmpty)
        #expect(model.revealedRecoveryKey == enabled.recoveryKey)

        model.copyRevealedRecoveryKey()
        #expect(copiedTransiently == enabled.recoveryKey)
        model.dismissRevealedRecoveryKey()
        #expect(model.revealedRecoveryKey == nil)

        // Export existing Recovery Key from Keychain.
        let exported = try #require(model.exportRecoveryKey())
        #expect(exported.recoveryKey == enabled.recoveryKey)

        // Disable & delete local key, then unlock using the Recovery Key.
        model.disableE2ee(deleteKey: true)
        #expect(model.cloudE2ee?.enabled == false)
        #expect(model.cloudE2ee?.hasLocalKey == false)

        let unlocked = try #require(model.unlockE2ee(recoveryKey: enabled.recoveryKey))
        #expect(unlocked.enabled == true)
        #expect(unlocked.hasLocalKey == true)
        #expect(unlocked.keyFingerprint == enabled.keyFingerprint)
    }

    @Test("SettingsModel navigates to Theme Studio and Import & Export targets cleanly")
    func settingsNavigationToThemeStudio() throws {
        let fx = try StudioCoreFixture("m7-settings-nav")
        let settings = SettingsModel(
            core: fx.core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        defer { settings.detach() }

        settings.focus(.themeStudio)
        #expect(settings.page == .themeStudio)
        #expect(SettingsPage.themeStudio.symbol == "paintpalette")
        #expect(SettingsPage.themeStudio.axName == "theme-studio")

        settings.focus(.widgets)
        #expect(settings.page == .widgets)
        #expect(SettingsPage.widgets.symbol == "square.grid.2x2")
        #expect(SettingsPage.widgets.axName == "widgets")

        settings.focus(.importExport)
        #expect(settings.page == .importExport)
    }
}
