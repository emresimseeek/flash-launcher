import AppKit
import Foundation
import UniformTypeIdentifiers

extension AppDelegate {
    /// Exposes the Auto Day/Night Theme & Wallpaper Switcher controller stored on `model`.
    public var autoTheme: AutoThemeController? {
        get { model.autoTheme }
        set { model.autoTheme = newValue }
    }

    /// Wires Auto Day/Night Theme & Wallpaper Switcher into `AppDelegate` with zero timers while disabled.
    func wireAutoTheme(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any AutoThemeStore
        if usesMemoryStore || isRecordMode {
            store = InMemoryAutoThemeStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileAutoThemeStore(
                fileURL: dataFolder.appending(path: AutoThemeMetrics.storeFileName)
            )
        } else {
            store = InMemoryAutoThemeStore()
        }

        let driver: any AutoThemeDriver
        if isRecordMode {
            driver = RecordingAutoThemeDriver()
        } else {
            driver = LiveAutoThemeDriver()
        }

        let switcher = AutoThemeController(
            store: store,
            driver: driver,
            pickWallpaperURL: { appearance in
                guard !isRecordMode else { return nil }
                let panel = NSOpenPanel()
                panel.title = "Choose \(appearance.title) Wallpaper"
                panel.allowedContentTypes = [.image]
                panel.canChooseFiles = true
                panel.canChooseDirectories = false
                panel.allowsMultipleSelection = false
                return panel.runModal() == .OK ? panel.url : nil
            },
            log: services.log
        )
        switcher.onStateChange = { [weak self] snapshot in
            self?.model.isAutoThemeVisible = snapshot.isShown
            self?.model.isAutoThemeEnabled = snapshot.config.isEnabled && snapshot.config.mode != .manual
            self?.model.autoThemeSummary = self?.autoTheme?.summaryText ?? AutoThemeModel().summaryText
            if isRecordMode {
                let enabledFlag = (snapshot.config.isEnabled && snapshot.config.mode != .manual) ? 1 : 0
                let wallpaperCount = (snapshot.hasLightWallpaper ? 1 : 0) + (snapshot.hasDarkWallpaper ? 1 : 0)
                self?.probe.write(
                    "auto_theme enabled=\(enabledFlag) mode=\(snapshot.config.mode.rawValue) target=\(snapshot.activeAppearance.rawValue) hasWallpapers=\(wallpaperCount)"
                )
            }
        }
        switcher.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        autoTheme = switcher
        model.isAutoThemeVisible = switcher.isShown
        model.isAutoThemeEnabled = switcher.isEnabled
        model.autoThemeSummary = switcher.summaryText
    }

    /// Toggles the Auto Theme & Wallpaper Switcher HUD visibility.
    public func toggleAutoThemePanel() {
        _ = autoTheme?.togglePanel()
    }

    /// Toggles automatic day/night theme & wallpaper scheduling on or off.
    public func toggleAutoThemeSchedule() {
        _ = autoTheme?.toggleEnabled()
    }

    /// Immediately applies the daytime (light) slot and configured light wallpaper.
    public func applyAutoThemeLight() {
        _ = autoTheme?.applyNow(.light)
    }

    /// Immediately applies the nighttime (dark) slot and configured dark wallpaper.
    public func applyAutoThemeDark() {
        _ = autoTheme?.applyNow(.dark)
    }

    /// Stops any active schedule timer, destroys panel, and clears references on app shutdown.
    func shutdownAutoTheme() {
        autoTheme?.shutdown()
        autoTheme = nil
        model.isAutoThemeVisible = false
        model.isAutoThemeEnabled = false
        model.autoThemeSummary = AutoThemeModel().summaryText
    }
}
