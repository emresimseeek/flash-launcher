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

    @Test("Curated themes resolve their palettes, retired values fall back to Flash Dark, accents override")
    func curatedThemesAndAccentsResolveTokenColors() throws {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let store = FlashThemeStore.shared

        for (appearance, retired) in [
            ("light", "default"), ("dark", "nord"), ("light", "warm_paper"), ("system", "high_contrast"),
            ("dark", "no_such_theme"),
        ] {
            store.apply(appearance: appearance, theme: retired, accent: "default", windowSize: "default")
            #expect(store.theme == .default)
            #expect(store.isDarkTheme)
            #expect(store.preferredNSAppearance?.name == .darkAqua)
            #expect(try Self.rgb(FlashColor.bgWindow, .aqua) == FlashTokens.Color.Bg.window.dark)
            #expect(try Self.rgb(FlashColor.bgWindow, .darkAqua) == FlashTokens.Color.Bg.window.dark)
            #expect(try Self.rgb(FlashColor.textPrimary, .darkAqua) == FlashTokens.Color.Text.primary.dark)
        }

        typealias P = FlashTokens.Color.ThemePalette
        let curated:
            [(String, FlashThemeMode, NSAppearance.Name, FlashThemedColor, FlashThemedColor, FlashThemedColor)] = [
                (
                    "flash_classic", .flashClassic, .darkAqua, P.FlashClassic.bgWindow, P.FlashClassic.textPrimary,
                    P.FlashClassic.accentFill
                ),
                ("midnight", .midnight, .darkAqua, P.Midnight.bgWindow, P.Midnight.textPrimary, P.Midnight.accentFill),
                ("sunset", .sunset, .darkAqua, P.Sunset.bgWindow, P.Sunset.textPrimary, P.Sunset.accentFill),
                (
                    "light", .light, .aqua, P.RaycastLight.bgWindow, P.RaycastLight.textPrimary,
                    P.RaycastLight.accentFill
                ),
            ]
        for (raw, mode, appearance, bg, text, accent) in curated {
            store.apply(theme: raw, accent: "default")
            #expect(store.theme == mode)
            #expect(store.isDarkTheme == (mode != .light))
            #expect(store.preferredNSAppearance?.name == appearance)
            // Dynamic role colours.
            #expect(try Self.rgb(FlashColor.bgWindow, .darkAqua) == bg.dark)
            #expect(try Self.rgb(FlashColor.textPrimary, .darkAqua) == text.dark)
            #expect(try Self.rgb(FlashColor.accentFill, .darkAqua) == accent.dark)
            #expect(try Self.rgb(FlashColor.strokeFocus, .darkAqua) == accent.dark)
            // Helpers in Design/ that read a base role token directly follow the theme too.
            #expect(try Self.rgb(FlashTokens.Color.Bg.window.nsColor(dark: true), .darkAqua) == bg.dark)
            #expect(try Self.rgb(FlashTokens.Color.Accent.fill.nsColor, .darkAqua) == accent.dark)
            // Tokens outside the roles keep their own value, in the theme's polarity.
            let highlight = FlashTokens.Color.Chrome.highlight
            #expect(
                try Self.rgb(highlight.nsColor(dark: true), .darkAqua)
                    == (mode == .light ? highlight.light : highlight.dark))
        }

        // A non-default accent wins over the theme's own accent.
        store.apply(theme: "flash_classic", accent: "blue")
        #expect(try Self.rgb(FlashColor.accentFill, .darkAqua) == FlashTokens.Color.AccentPalette.Blue.fill.dark)
        #expect(try Self.rgb(FlashColor.bgWindow, .darkAqua) == P.FlashClassic.bgWindow.dark)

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
            #expect(store.theme == .default)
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

        model.setTheme("flash_classic")
        model.setAccent("purple")
        model.setWindowSize("large")
        model.setEmojiSkinTone("medium")

        #expect(model.theme == "flash_classic")
        #expect(model.accent == "purple")
        #expect(model.windowSize == "large")
        #expect(model.emojiSkinTone == "medium")
        #expect(appearanceCallbacks == ["flash_classic", "purple", "large"])

        let writes = core.state.withLock { $0.setSettings }
        #expect(writes.contains { $0.0 == "ui.theme" && $0.1 == "\"flash_classic\"" })
        #expect(writes.contains { $0.0 == "ui.accent" && $0.1 == "\"purple\"" })
        #expect(writes.contains { $0.0 == "ui.window_size" && $0.1 == "\"large\"" })
        #expect(writes.contains { $0.0 == "emoji.skin_tone" && $0.1 == "\"medium\"" })

        model.reloadAll()
        #expect(model.theme == "flash_classic")
        #expect(model.accent == "purple")
        #expect(model.windowSize == "large")
        #expect(model.emojiSkinTone == "medium")
    }

    @Test("Accent and theme changes yield distinct FlashStyle colors and notify observation")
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

        // The appearance setting no longer decides polarity; only the theme does.
        store.apply(appearance: "light", theme: "warm_paper", accent: "blue", windowSize: "default")
        let afterLightCall = store.swatchColor(for: .blue)
        store.apply(appearance: "dark", theme: "default", accent: "blue", windowSize: "default")
        let afterDarkCall = store.swatchColor(for: .blue)
        #expect(afterLightCall == afterDarkCall)
        #expect(store.previewBackground(for: .default) == FlashStyle.bgWindow)

        // A theme switch notifies SwiftUI and changes the identity every themed window root uses.
        let idBefore = store.paletteID
        let themeObserved = Mutex(false)
        withObservationTracking {
            _ = store.paletteID
        } onChange: {
            themeObserved.withLock { $0 = true }
        }
        store.apply(theme: "midnight")
        #expect(themeObserved.withLock { $0 })
        #expect(store.paletteID != idBefore)
        #expect(store.colorScheme == .dark)
        store.apply(theme: "light")
        #expect(store.colorScheme == .light)
    }

    @Test("An open launcher repaints its layer colours when the theme changes between two dark themes")
    func launcherLayersRepaintOnDarkToDarkThemeSwitch() throws {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let store = FlashThemeStore.shared
        store.apply(theme: "default", accent: "default")
        let content = PanelContentView(appIcon: { nil })
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height),
            styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = store.preferredNSAppearance
        window.contentView = content
        content.layoutSubtreeIfNeeded()
        // Driven by hand rather than a run-loop turn, which would let other main-actor tests flip
        // the process-wide palette mid-test.
        content.body.updateLayer()
        func tint() throws -> UInt32 {
            // The theme colour lives in the fill inside the glass; the clip layer itself stays clear.
            let color = try #require(content.body.glassView.resolvedFill.flatMap { NSColor(cgColor: $0) })
            return try Self.rgb(color.withAlphaComponent(1), .darkAqua)
        }
        // Flash Dark's glass base is pure black, whatever its window colour.
        #expect(try tint() == 0x000000)

        // Same `.darkAqua` appearance on both sides, so only the theme refresh can repaint.
        store.apply(theme: "sunset")
        content.body.needsDisplay = false
        content.refreshThemeColors()
        #expect(content.body.needsDisplay)
        content.body.updateLayer()
        let sunset = try Self.rgb(LauncherGlass.base(for: content.body.glassView), .darkAqua)
        #expect(sunset != 0x000000, "Sunset keeps a share of its own warmth")
        #expect(try tint() == sunset)
        window.close()
    }
}
