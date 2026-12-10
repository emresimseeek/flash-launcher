import AppKit
import FlashCore
import Observation
import SwiftUI
import Synchronization
import Testing

@testable import FlashKit

@Suite("Appearance, Curated Themes, Accent Palette & Window Sizes")
@MainActor
struct AppearanceThemeTests {
    private static func rgb(_ color: NSColor, _ name: NSAppearance.Name) throws -> UInt32 {
        let appearance = try #require(NSAppearance(named: name))
        var out: NSColor?
        appearance.performAsCurrentDrawingAppearance { out = color.usingColorSpace(.sRGB) }
        let resolved = try #require(out)
        let channel = { (value: CGFloat) in UInt32((value * 255).rounded()) }
        return channel(resolved.redComponent) << 16 | channel(resolved.greenComponent) << 8
            | channel(resolved.blueComponent)
    }

    @Test("Window size presets match design tokens and panelFrame clamps on narrow screens")
    func windowSizesAndFrames() {
        #expect(FlashLauncherSize.compact.panelWidth == CGFloat(FlashTokens.LauncherSize.compactWidth))
        #expect(FlashLauncherSize.compact.panelHeight == CGFloat(FlashTokens.LauncherSize.compactHeight))
        #expect(FlashLauncherSize.default.panelWidth == CGFloat(FlashTokens.LauncherSize.standardWidth))
        #expect(FlashLauncherSize.default.panelHeight == CGFloat(FlashTokens.LauncherSize.standardHeight))
        #expect(FlashLauncherSize.large.panelWidth == CGFloat(FlashTokens.LauncherSize.largeWidth))
        #expect(FlashLauncherSize.large.panelHeight == CGFloat(FlashTokens.LauncherSize.largeHeight))
        #expect(FlashLauncherSize.compact.emojiColumns == Int(FlashTokens.Emoji.compactColumns))
        #expect(FlashLauncherSize.default.emojiColumns == Int(FlashTokens.Emoji.columns))
        #expect(FlashLauncherSize.large.emojiColumns == Int(FlashTokens.Emoji.largeColumns))

        let screen = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
            visibleFrame: CGRect(x: 0, y: 0, width: 1440, height: 875))
        let compact = panelFrame(
            on: screen, size: .compact, height: panelHeight(for: .compact, compact: false, grown: true))
        let standard = panelFrame(
            on: screen, size: .default, height: panelHeight(for: .default, compact: false, grown: true))
        let large = panelFrame(
            on: screen, size: .large, height: panelHeight(for: .large, compact: false, grown: true))

        #expect(compact.size == CGSize(width: 640, height: 400))
        #expect(standard.size == CGSize(width: 750, height: 475))
        #expect(large.size == CGSize(width: 900, height: 580))

        let narrow = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 800, height: 500),
            visibleFrame: CGRect(x: 0, y: 0, width: 800, height: 500))
        let clampedLarge = panelFrame(
            on: narrow, size: .large, height: panelHeight(for: .large, compact: false, grown: true))
        #expect(clampedLarge.width == 800 - 2 * PanelMetrics.screenMargin)
        #expect(clampedLarge.height == 500)
    }

    @Test("LauncherController applies window size changes cleanly when shown")
    func launcherControllerResizesToWindowSizePreset() {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let f = ControllerFixture()
        let visible = CGRect(x: 0, y: 0, width: 1440, height: 875)
        f.controller.screenProvider = { _ in
            ScreenFrames(
                frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
                visibleFrame: visible)
        }
        f.controller.show()
        f.controller.applyAppearanceAndWindowSize(.compact)
        #expect(f.controller.panel.frame.size == responsivePresetSize(for: visible, size: .compact))
        #expect(f.controller.content.emojiGrid.model.columns == Int(FlashTokens.Emoji.compactColumns))

        f.controller.applyAppearanceAndWindowSize(.large)
        #expect(f.controller.panel.frame.size == responsivePresetSize(for: visible, size: .large))
        #expect(f.controller.content.emojiGrid.model.columns == Int(FlashTokens.Emoji.largeColumns))
    }

    @Test("Single Space Black theme and all 9 accents resolve exact dark tokenized colors")
    func curatedThemesAndAccentsResolveTokenColors() throws {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let store = FlashThemeStore.shared

        for (appearance, legacyTheme) in [
            ("light", "default"), ("dark", "midnight"), ("light", "nord"),
            ("dark", "warm_paper"), ("system", "high_contrast"),
        ] {
            store.apply(appearance: appearance, theme: legacyTheme, accent: "default", windowSize: "default")
            #expect(store.theme == .default)
            #expect(store.preferredNSAppearance?.name == .darkAqua)
            #expect(try Self.rgb(FlashColor.bgWindow, .aqua) == FlashTokens.Color.Bg.window.dark)
            #expect(try Self.rgb(FlashColor.bgWindow, .darkAqua) == FlashTokens.Color.Bg.window.dark)
            #expect(try Self.rgb(FlashColor.textPrimary, .aqua) == FlashTokens.Color.Text.primary.dark)
            #expect(try Self.rgb(FlashColor.textPrimary, .darkAqua) == FlashTokens.Color.Text.primary.dark)
        }

        let expectedAccents: [(FlashAccentChoice, FlashThemedColor)] = [
            (.default, FlashTokens.Color.AccentPalette.Ember.fill),
            (.blue, FlashTokens.Color.AccentPalette.Blue.fill),
            (.purple, FlashTokens.Color.AccentPalette.Purple.fill),
            (.pink, FlashTokens.Color.AccentPalette.Pink.fill),
            (.red, FlashTokens.Color.AccentPalette.Red.fill),
            (.orange, FlashTokens.Color.AccentPalette.Orange.fill),
            (.yellow, FlashTokens.Color.AccentPalette.Yellow.fill),
            (.green, FlashTokens.Color.AccentPalette.Green.fill),
            (.graphite, FlashTokens.Color.AccentPalette.Graphite.fill),
        ]
        for (choice, token) in expectedAccents {
            store.apply(appearance: "system", theme: "default", accent: choice.rawValue, windowSize: "default")
            #expect(try Self.rgb(FlashColor.accentFill, .aqua) == token.dark)
            #expect(try Self.rgb(FlashColor.accentFill, .darkAqua) == token.dark)
            #expect(try Self.rgb(FlashColor.strokeFocus, .darkAqua) == token.dark)
        }
    }

    @Test("SettingsModel writes and reloads theme, accent, windowSize, and emojiSkinTone")
    func settingsModelRoundTripAndOnAppearanceCallback() {
        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        var appearanceCallbacks: [String] = []
        model.onAppearance = { appearanceCallbacks.append($0) }

        #expect(model.theme == "default")
        #expect(model.accent == "default")
        #expect(model.windowSize == "default")
        #expect(model.emojiSkinTone == "default")

        model.setTheme("nord")
        model.setAccent("purple")
        model.setWindowSize("large")
        model.setEmojiSkinTone("medium")

        #expect(model.theme == "nord")
        #expect(model.accent == "purple")
        #expect(model.windowSize == "large")
        #expect(model.emojiSkinTone == "medium")
        #expect(appearanceCallbacks == ["nord", "purple", "large"])

        let writes = core.state.withLock { $0.setSettings }
        #expect(writes.contains { $0.0 == "ui.theme" && $0.1 == "\"nord\"" })
        #expect(writes.contains { $0.0 == "ui.accent" && $0.1 == "\"purple\"" })
        #expect(writes.contains { $0.0 == "ui.window_size" && $0.1 == "\"large\"" })
        #expect(writes.contains { $0.0 == "emoji.skin_tone" && $0.1 == "\"medium\"" })

        model.reloadAll()
        #expect(model.theme == "nord")
        #expect(model.accent == "purple")
        #expect(model.windowSize == "large")
        #expect(model.emojiSkinTone == "medium")
    }

    @Test("Accent changes yield distinct FlashStyle colors and notify observation while staying Space Black")
    func swiftUIStyleColorsRepaintOnSamePolarityAndAccentChanges() {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let store = FlashThemeStore.shared
        let env = EnvironmentValues()

        store.apply(appearance: "dark", theme: "default", accent: "default", windowSize: "default")
        let revStart = store.revision
        let defaultAccentFill = FlashStyle.accentFill
        let defaultAccentText = FlashStyle.accentText

        let accentObserved = Mutex(false)
        withObservationTracking {
            _ = FlashStyle.accentFill
        } onChange: {
            accentObserved.withLock { $0 = true }
        }

        store.apply(appearance: "dark", theme: "default", accent: "blue", windowSize: "default")
        #expect(store.revision == revStart &+ 1)
        #expect(accentObserved.withLock { $0 })
        let blueAccentFill = FlashStyle.accentFill
        let blueAccentText = FlashStyle.accentText
        #expect(defaultAccentFill != blueAccentFill)
        #expect(defaultAccentText != blueAccentText)
        #expect(defaultAccentFill.resolve(in: env) != blueAccentFill.resolve(in: env))

        store.apply(appearance: "dark", theme: "default", accent: "green", windowSize: "default")
        #expect(store.revision == revStart &+ 2)
        let greenAccentFill = FlashStyle.accentFill
        let greenAccentText = FlashStyle.accentText
        #expect(blueAccentFill != greenAccentFill)
        #expect(blueAccentText != greenAccentText)
        #expect(greenAccentFill != defaultAccentFill)
        #expect(greenAccentText != defaultAccentText)
        #expect(blueAccentFill.resolve(in: env) != greenAccentFill.resolve(in: env))

        // Verify swatchColor remains locked to Space Black even if "light" is passed.
        store.apply(appearance: "light", theme: "warm_paper", accent: "blue", windowSize: "default")
        let afterLightCall = store.swatchColor(for: .blue)
        store.apply(appearance: "dark", theme: "default", accent: "blue", windowSize: "default")
        let afterDarkCall = store.swatchColor(for: .blue)
        #expect(afterLightCall == afterDarkCall)
        #expect(store.previewBackground(for: .default) == FlashStyle.bgWindow)
    }
}
