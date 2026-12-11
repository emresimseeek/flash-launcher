import AppKit
import FlashCore

extension AppDelegate {
    /// Applies `[ui]` visual tokens (`appearance`, `theme`, `accent`, `window_mode`, `window_size`)
    /// to `NSApp`, `FlashThemeStore`, the launcher controller, and any open Settings window.
    func applyAppearanceAndLayoutSettings() {
        guard let core else { return }
        let mode = core.stringSetting("ui.window_mode") ?? "expanded"
        let appearance = core.stringSetting("ui.appearance") ?? "system"
        let theme = core.stringSetting("ui.theme") ?? "default"
        let accent = core.stringSetting("ui.accent") ?? "default"
        let windowSize = core.stringSetting("ui.window_size") ?? "default"

        let themeStore = FlashThemeStore.shared
        themeStore.apply(appearance: appearance, theme: theme, accent: accent, windowSize: windowSize)

        controller?.session.isExpanded = mode != "compact"
        NSApp.appearance = themeStore.preferredNSAppearance
        // Flash's panels (launcher, Actions) and hosted windows (Settings, Calendar, What's New) pin their own
        // appearance, so they take the theme's too; a dynamic colour is resolved again only on a
        // new draw, hence the repaint.
        for window in NSApp.windows where window is FloatingPanel || window is HostedWindow {
            window.appearance = themeStore.preferredNSAppearance
            window.contentView?.needsDisplay = true
            window.invalidateShadow()
        }

        controller?.applyAppearanceAndWindowSize(themeStore.windowSize)
        settingsWindow?.window?.viewsNeedDisplay = true
        settingsWindow?.window?.contentView?.needsDisplay = true
        localeFeed?.sendPluginEnv()

        // Keep the existing timing prefix first so existing real-app probes match, while
        // reporting theme, accent, and window_size alongside it.
        probe.write(
            "ui window_mode=\(mode) appearance=\(appearance) theme=\(theme) accent=\(accent) window_size=\(windowSize)"
        )
    }
}
