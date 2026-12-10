import Foundation

/// Coordinates `AutoThemeModel`, atomic JSON `AutoThemeStore`, and `AutoThemeDriver`.
/// Privacy: never logs wallpaper paths or user folder names; logs `enabled`, `mode`, `target`,
/// and `hasWallpapers` counts only.
@MainActor
public final class AutoThemeController {
    public let model: AutoThemeModel
    private let store: any AutoThemeStore
    private let driver: any AutoThemeDriver
    private let pickWallpaperURL: @MainActor (AutoThemeAppearance) -> URL?
    private let fileExists: @MainActor (String) -> Bool
    private let now: @MainActor () -> Date
    private let timeZone: @MainActor () -> TimeZone
    private let log: LogSink?

    /// Invoked whenever visibility, schedule config, or active appearance updates.
    public var onStateChange: (@MainActor (AutoThemeSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains file paths).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isEnabled: Bool {
        model.config.isEnabled && model.config.mode != .manual
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        store: any AutoThemeStore = InMemoryAutoThemeStore(),
        driver: any AutoThemeDriver,
        pickWallpaperURL: @escaping @MainActor (AutoThemeAppearance) -> URL? = { _ in nil },
        fileExists: @escaping @MainActor (String) -> Bool = { path in
            var isDir: ObjCBool = false
            return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
        },
        now: @escaping @MainActor () -> Date = { Date() },
        timeZone: @escaping @MainActor () -> TimeZone = { .current },
        log: LogSink? = nil
    ) {
        self.store = store
        self.model = AutoThemeModel(config: store.load())
        self.driver = driver
        self.pickWallpaperURL = pickWallpaperURL
        self.fileExists = fileExists
        self.now = now
        self.timeZone = timeZone
        self.log = log

        driver.onSelectMode = { [weak self] mode in self?.selectMode(mode) }
        driver.onCycleCity = { [weak self] in _ = self?.cycleCity() }
        driver.onPickWallpaper = { [weak self] appearance in _ = self?.pickWallpaper(for: appearance) }
        driver.onClearWallpaper = { [weak self] appearance in self?.clearWallpaper(for: appearance) }
        driver.onApplyNow = { [weak self] appearance in _ = self?.applyNow(appearance) }
        driver.onScheduleTick = { [weak self] in self?.handleScheduleTick() }
        driver.onClose = { [weak self] in self?.hide() }

        // Only arm a schedule timer at startup if persisted config explicitly enabled scheduling.
        rescheduleTimerIfNeeded()
    }

    /// Toggles the Auto Theme control HUD visibility.
    @discardableResult
    public func togglePanel() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the Auto Theme control HUD.
    public func show() {
        let snap = buildSnapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the Auto Theme control HUD (leaves background schedule timer untouched if enabled).
    public func hide() {
        driver.hide()
        let snap = buildSnapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Toggles automatic day/night scheduling on or off.
    @discardableResult
    public func toggleEnabled() -> Bool {
        let enabled = model.toggleEnabled()
        persistAndReconcile(applyIfEnabled: enabled)
        onStatus?(enabled ? model.summaryText : "Auto Theme Off")
        return enabled
    }

    /// Switches between `.solar`, `.fixed`, and `.manual` (`Off`) modes.
    public func selectMode(_ mode: AutoThemeScheduleMode) {
        model.selectMode(mode)
        persistAndReconcile(applyIfEnabled: mode != .manual)
        onStatus?("Auto Theme: \(mode.title)")
    }

    /// Cycles through the 8 built-in solar city presets.
    @discardableResult
    public func cycleCity() -> SolarCityPreset {
        let next = model.cycleCity()
        persistAndReconcile(applyIfEnabled: isEnabled)
        onStatus?("Solar City: \(next.title)")
        return next
    }

    /// Opens the wallpaper file picker for `.light` or `.dark` and persists validated selection.
    @discardableResult
    public func pickWallpaper(for appearance: AutoThemeAppearance) -> Bool {
        guard let url = pickWallpaperURL(appearance) else { return false }
        return setWallpaperPath(url.path(percentEncoded: false), for: appearance)
    }

    /// Validates and persists a wallpaper path for `.light` or `.dark`.
    @discardableResult
    public func setWallpaperPath(_ path: String?, for appearance: AutoThemeAppearance) -> Bool {
        let ok = model.setWallpaperPath(path, for: appearance, fileExists: fileExists)
        guard ok else {
            onStatus?("Selected file is not a valid image")
            return false
        }
        store.save(model.config)
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        if path != nil {
            onStatus?("Saved \(appearance.title) wallpaper")
        }
        return true
    }

    /// Clears the configured wallpaper for `.light` or `.dark`.
    public func clearWallpaper(for appearance: AutoThemeAppearance) {
        _ = setWallpaperPath(nil, for: appearance)
        onStatus?("Cleared \(appearance.title) wallpaper")
    }

    /// Applies the requested `.light` or `.dark` slot immediately (including wallpaper if configured).
    @discardableResult
    public func applyNow(_ appearance: AutoThemeAppearance) -> Bool {
        model.recordApplied(appearance)
        var wallpaperApplied = false
        if let rawPath = model.wallpaperPath(for: appearance),
            let url = AutoThemeModel.validateWallpaperPath(rawPath, fileExists: fileExists)
        {
            wallpaperApplied = driver.applyDesktopWallpaper(url: url)
        }
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?(wallpaperApplied ? "Applied \(appearance.title) & wallpaper" : "Applied \(appearance.title)")
        return true
    }

    /// Evaluates the schedule on timer wakeup, applying any newly due appearance and re-arming timer.
    public func handleScheduleTick() {
        guard isEnabled else {
            driver.scheduleTimer(intervalSeconds: nil)
            return
        }
        let target = model.desiredAppearance(at: now(), timeZone: timeZone())
        if model.lastAppliedAppearance != target {
            _ = applyNow(target)
        }
        rescheduleTimerIfNeeded()
    }

    /// Stops any active schedule timer, destroys panel, and clears callbacks on app shutdown.
    public func shutdown() {
        driver.onSelectMode = nil
        driver.onCycleCity = nil
        driver.onPickWallpaper = nil
        driver.onClearWallpaper = nil
        driver.onApplyNow = nil
        driver.onScheduleTick = nil
        driver.onClose = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func persistAndReconcile(applyIfEnabled: Bool) {
        store.save(model.config)
        if applyIfEnabled, isEnabled {
            let target = model.desiredAppearance(at: now(), timeZone: timeZone())
            _ = applyNow(target)
        } else {
            let snap = buildSnapshot(isShown: driver.isShown)
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            logState(snap)
            onStateChange?(snap)
        }
        rescheduleTimerIfNeeded()
    }

    private func rescheduleTimerIfNeeded() {
        guard isEnabled else {
            driver.scheduleTimer(intervalSeconds: nil)
            return
        }
        let next = model.nextTransition(after: now(), timeZone: timeZone())
        let clamped = min(
            max(next.secondsUntil, AutoThemeMetrics.minScheduleCheckIntervalSeconds),
            AutoThemeMetrics.maxScheduleCheckIntervalSeconds
        )
        driver.scheduleTimer(intervalSeconds: clamped)
    }

    private func buildSnapshot(isShown: Bool) -> AutoThemeSnapshot {
        model.snapshot(isShown: isShown, now: now(), timeZone: timeZone())
    }

    private func logState(_ snap: AutoThemeSnapshot) {
        let enabledFlag = isEnabled ? 1 : 0
        let wallpaperCount = (snap.hasLightWallpaper ? 1 : 0) + (snap.hasDarkWallpaper ? 1 : 0)
        log?.write(
            .info,
            "auto_theme enabled=\(enabledFlag) mode=\(snap.config.mode.rawValue) target=\(snap.activeAppearance.rawValue) hasWallpapers=\(wallpaperCount)"
        )
    }
}
