import CoreGraphics
import Foundation

/// Scheduling mode for Auto Day/Night Theme & Wallpaper switching.
public enum AutoThemeScheduleMode: String, Equatable, Sendable, Codable, CaseIterable {
    case solar
    case fixed
    case manual

    public var title: String {
        switch self {
        case .solar: "Solar"
        case .fixed: "Fixed"
        case .manual: "Off"
        }
    }
}

/// Target day (light) or night (dark) appearance slot.
public enum AutoThemeAppearance: String, Equatable, Sendable, Codable, CaseIterable {
    case light
    case dark

    public var title: String {
        switch self {
        case .light: "Day / Light"
        case .dark: "Night / Dark"
        }
    }

    public var badgeTitle: String {
        switch self {
        case .light: "Daytime"
        case .dark: "Night"
        }
    }
}

/// Persisted configuration for Auto Day/Night Theme & Wallpaper switching.
public struct AutoThemeConfig: Equatable, Sendable, Codable {
    public var isEnabled: Bool
    public var mode: AutoThemeScheduleMode
    public var cityPreset: SolarCityPreset
    public var lightStartMinute: Int
    public var darkStartMinute: Int
    public var lightWallpaperPath: String?
    public var darkWallpaperPath: String?

    public init(
        isEnabled: Bool = false,
        mode: AutoThemeScheduleMode = .solar,
        cityPreset: SolarCityPreset = .istanbul,
        lightStartMinute: Int = AutoThemeMetrics.defaultLightStartMinute,
        darkStartMinute: Int = AutoThemeMetrics.defaultDarkStartMinute,
        lightWallpaperPath: String? = nil,
        darkWallpaperPath: String? = nil
    ) {
        self.isEnabled = isEnabled
        self.mode = mode
        self.cityPreset = cityPreset
        self.lightStartMinute = SolarCalculator.wrapMinuteOfDay(lightStartMinute)
        self.darkStartMinute = SolarCalculator.wrapMinuteOfDay(darkStartMinute)
        self.lightWallpaperPath = lightWallpaperPath
        self.darkWallpaperPath = darkWallpaperPath
    }
}

/// Next scheduled light/dark transition computed from solar or fixed schedule times.
public struct AutoThemeTransition: Equatable, Sendable {
    public let date: Date
    public let targetAppearance: AutoThemeAppearance
    public let secondsUntil: TimeInterval

    public init(date: Date, targetAppearance: AutoThemeAppearance, secondsUntil: TimeInterval) {
        self.date = date
        self.targetAppearance = targetAppearance
        self.secondsUntil = secondsUntil
    }
}

/// Immutable snapshot rendered by `AutoThemeOverlayPanel` and synced to `AppModel`.
/// Never carries raw filesystem paths into UI labels or logs.
public struct AutoThemeSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let config: AutoThemeConfig
    public let activeAppearance: AutoThemeAppearance
    public let lightStartMinute: Int
    public let darkStartMinute: Int
    public let scheduleText: String
    public let nextTransitionText: String
    public let hasLightWallpaper: Bool
    public let hasDarkWallpaper: Bool

    public init(
        isShown: Bool,
        config: AutoThemeConfig,
        activeAppearance: AutoThemeAppearance,
        lightStartMinute: Int,
        darkStartMinute: Int,
        scheduleText: String,
        nextTransitionText: String,
        hasLightWallpaper: Bool,
        hasDarkWallpaper: Bool
    ) {
        self.isShown = isShown
        self.config = config
        self.activeAppearance = activeAppearance
        self.lightStartMinute = lightStartMinute
        self.darkStartMinute = darkStartMinute
        self.scheduleText = scheduleText
        self.nextTransitionText = nextTransitionText
        self.hasLightWallpaper = hasLightWallpaper
        self.hasDarkWallpaper = hasDarkWallpaper
    }
}

/// Persistence seam for atomic JSON AutoTheme config storage.
@MainActor
public protocol AutoThemeStore: AnyObject {
    func load() -> AutoThemeConfig
    func save(_ config: AutoThemeConfig)
}

/// In-memory config store for headless tests and `--settings-store memory`.
@MainActor
public final class InMemoryAutoThemeStore: AutoThemeStore {
    public private(set) var storedConfig: AutoThemeConfig
    public private(set) var saveCount = 0

    public init(initialConfig: AutoThemeConfig = AutoThemeConfig()) {
        self.storedConfig = initialConfig
    }

    public func load() -> AutoThemeConfig {
        storedConfig
    }

    public func save(_ config: AutoThemeConfig) {
        storedConfig = config
        saveCount += 1
    }
}

/// Atomic JSON config store persisted inside Flash's data directory (`auto-theme.json`).
@MainActor
public final class FileAutoThemeStore: AutoThemeStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public func load() -> AutoThemeConfig {
        guard let data = try? Data(contentsOf: fileURL) else { return AutoThemeConfig() }
        guard let decoded = try? JSONDecoder().decode(AutoThemeConfig.self, from: data) else {
            return AutoThemeConfig()
        }
        return decoded
    }

    public func save(_ config: AutoThemeConfig) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(config) else { return }
        let dir = fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? data.write(to: fileURL, options: [.atomic])
    }
}

/// Platform driver seam for the floating control HUD, desktop wallpaper switcher, and active-only timer.
@MainActor
public protocol AutoThemeDriver: AnyObject {
    var isShown: Bool { get }
    var hasScheduleTimer: Bool { get }
    var onSelectMode: (@MainActor (AutoThemeScheduleMode) -> Void)? { get set }
    var onCycleCity: (@MainActor () -> Void)? { get set }
    var onPickWallpaper: (@MainActor (AutoThemeAppearance) -> Void)? { get set }
    var onClearWallpaper: (@MainActor (AutoThemeAppearance) -> Void)? { get set }
    var onApplyNow: (@MainActor (AutoThemeAppearance) -> Void)? { get set }
    var onScheduleTick: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: AutoThemeSnapshot)
    func hide()
    @discardableResult
    func applyDesktopWallpaper(url: URL) -> Bool
    func scheduleTimer(intervalSeconds: TimeInterval?)
    func tearDown()
}

/// Pure Swift Auto Day/Night Theme & Wallpaper state engine with NOAA solar scheduling and safe path validation.
@MainActor
public final class AutoThemeModel {
    private nonisolated static let allowedImageExtensions: Set<String> = [
        "png", "jpg", "jpeg", "heic", "heif", "tiff", "tif", "webp", "bmp",
    ]

    public private(set) var config: AutoThemeConfig
    public private(set) var lastAppliedAppearance: AutoThemeAppearance?

    public init(config: AutoThemeConfig = AutoThemeConfig()) {
        self.config = config
    }

    /// Concise privacy-safe summary for the menu bar (never includes file paths).
    public var summaryText: String {
        guard config.isEnabled, config.mode != .manual else {
            return "Auto Theme \u{00B7} Off"
        }
        switch config.mode {
        case .solar:
            return "Auto Theme \u{00B7} Solar (\(config.cityPreset.title))"
        case .fixed:
            let light = SolarCalculator.formatMinuteOfDay(config.lightStartMinute)
            let dark = SolarCalculator.formatMinuteOfDay(config.darkStartMinute)
            return "Auto Theme \u{00B7} \(light)-\(dark)"
        case .manual:
            return "Auto Theme \u{00B7} Off"
        }
    }

    /// Validates that `rawPath` is a clean absolute image file path with no traversal segments and exists on disk.
    public nonisolated static func validateWallpaperPath(
        _ rawPath: String?,
        fileExists: (String) -> Bool = { path in
            var isDir: ObjCBool = false
            return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
        }
    ) -> URL? {
        guard let rawPath else { return nil }
        let trimmed = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.hasPrefix("/") else { return nil }
        let components = trimmed.split(separator: "/")
        guard !components.contains("..") else { return nil }
        let url = URL(filePath: trimmed).standardizedFileURL
        let ext = url.pathExtension.lowercased()
        guard allowedImageExtensions.contains(ext) else { return nil }
        guard fileExists(url.path(percentEncoded: false)) else { return nil }
        return url
    }

    /// Evaluates whether `minuteOfDay` (`0..<1440`) falls inside the daytime window `[lightStart, darkStart)`.
    /// Supports both standard (`07:00..<19:00`) and midnight-wrapping (`22:00..<06:00`) schedules.
    public nonisolated static func desiredAppearance(
        minuteOfDay: Int,
        lightStartMinute: Int,
        darkStartMinute: Int
    ) -> AutoThemeAppearance {
        let minute = SolarCalculator.wrapMinuteOfDay(minuteOfDay)
        let lightStart = SolarCalculator.wrapMinuteOfDay(lightStartMinute)
        let darkStart = SolarCalculator.wrapMinuteOfDay(darkStartMinute)
        if lightStart == darkStart {
            return .dark
        }
        if lightStart < darkStart {
            return (minute >= lightStart && minute < darkStart) ? .light : .dark
        }
        return (minute >= lightStart || minute < darkStart) ? .light : .dark
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = AutoThemeMetrics.panelWidth
        let height = AutoThemeMetrics.panelHeight
        let x = (visibleFrame.maxX - width - AutoThemeMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - AutoThemeMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    /// Resolves active `(lightStartMinute, darkStartMinute)` for `date` under the current schedule mode.
    public func scheduleWindow(at date: Date, timeZone: TimeZone) -> (lightStart: Int, darkStart: Int) {
        switch config.mode {
        case .solar:
            let times = SolarCalculator.solarTimes(for: date, city: config.cityPreset, timeZone: timeZone)
            return (times.sunriseMinute, times.sunsetMinute)
        case .fixed, .manual:
            return (config.lightStartMinute, config.darkStartMinute)
        }
    }

    /// Evaluates the target light/dark appearance at `date` in `timeZone`.
    public func desiredAppearance(at date: Date, timeZone: TimeZone) -> AutoThemeAppearance {
        let window = scheduleWindow(at: date, timeZone: timeZone)
        let minute = Self.minuteOfDay(for: date, timeZone: timeZone)
        return Self.desiredAppearance(
            minuteOfDay: minute,
            lightStartMinute: window.lightStart,
            darkStartMinute: window.darkStart
        )
    }

    /// Computes the next upcoming appearance transition strictly after `date` (including next-day rollover).
    public func nextTransition(after date: Date, timeZone: TimeZone) -> AutoThemeTransition {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        let startOfToday = cal.startOfDay(for: date)
        let todayWindow = scheduleWindow(at: date, timeZone: timeZone)

        var candidates: [(date: Date, appearance: AutoThemeAppearance)] = []
        if let todayLight = cal.date(byAdding: .minute, value: todayWindow.lightStart, to: startOfToday),
            todayLight > date
        {
            candidates.append((todayLight, .light))
        }
        if let todayDark = cal.date(byAdding: .minute, value: todayWindow.darkStart, to: startOfToday),
            todayDark > date
        {
            candidates.append((todayDark, .dark))
        }

        if let tomorrowStart = cal.date(byAdding: .day, value: 1, to: startOfToday) {
            let tomorrowWindow = scheduleWindow(at: tomorrowStart, timeZone: timeZone)
            if let nextLight = cal.date(byAdding: .minute, value: tomorrowWindow.lightStart, to: tomorrowStart) {
                candidates.append((nextLight, .light))
            }
            if let nextDark = cal.date(byAdding: .minute, value: tomorrowWindow.darkStart, to: tomorrowStart) {
                candidates.append((nextDark, .dark))
            }
        }

        let earliest =
            candidates.min(by: { $0.date < $1.date })
            ?? (date.addingTimeInterval(AutoThemeMetrics.maxScheduleCheckIntervalSeconds), .dark)
        let seconds = max(AutoThemeMetrics.minScheduleCheckIntervalSeconds, earliest.date.timeIntervalSince(date))
        return AutoThemeTransition(
            date: earliest.date,
            targetAppearance: earliest.appearance,
            secondsUntil: seconds
        )
    }

    /// Updates schedule mode and enables/disables automatic scheduling accordingly.
    public func selectMode(_ mode: AutoThemeScheduleMode) {
        config.mode = mode
        config.isEnabled = (mode != .manual)
    }

    /// Toggles automatic scheduling on or off (defaults to `.solar` when re-enabling from `.manual`).
    @discardableResult
    public func toggleEnabled() -> Bool {
        if config.isEnabled {
            config.isEnabled = false
            config.mode = .manual
        } else {
            config.isEnabled = true
            if config.mode == .manual {
                config.mode = .solar
            }
        }
        return config.isEnabled
    }

    /// Selects a solar city preset.
    public func selectCity(_ city: SolarCityPreset) {
        config.cityPreset = city
    }

    /// Cycles through the 8 built-in solar city presets.
    @discardableResult
    public func cycleCity() -> SolarCityPreset {
        let all = SolarCityPreset.allCases
        let nextIndex = ((all.firstIndex(of: config.cityPreset) ?? 0) + 1) % all.count
        config.cityPreset = all[nextIndex]
        return config.cityPreset
    }

    /// Updates fixed schedule minutes wrapped into `0..<1440`.
    public func setFixedHours(lightStartMinute: Int, darkStartMinute: Int) {
        config.lightStartMinute = SolarCalculator.wrapMinuteOfDay(lightStartMinute)
        config.darkStartMinute = SolarCalculator.wrapMinuteOfDay(darkStartMinute)
    }

    /// Stores a validated wallpaper path for light or dark slot (or clears it when `nil`).
    @discardableResult
    public func setWallpaperPath(
        _ path: String?,
        for appearance: AutoThemeAppearance,
        fileExists: (String) -> Bool = { path in
            var isDir: ObjCBool = false
            return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
        }
    ) -> Bool {
        if path == nil {
            switch appearance {
            case .light: config.lightWallpaperPath = nil
            case .dark: config.darkWallpaperPath = nil
            }
            return true
        }
        guard let validated = Self.validateWallpaperPath(path, fileExists: fileExists) else {
            return false
        }
        let cleanPath = validated.path(percentEncoded: false)
        switch appearance {
        case .light: config.lightWallpaperPath = cleanPath
        case .dark: config.darkWallpaperPath = cleanPath
        }
        return true
    }

    /// Records the most recently applied appearance.
    public func recordApplied(_ appearance: AutoThemeAppearance) {
        lastAppliedAppearance = appearance
    }

    /// Returns the configured wallpaper path for `appearance`, if any.
    public func wallpaperPath(for appearance: AutoThemeAppearance) -> String? {
        switch appearance {
        case .light: config.lightWallpaperPath
        case .dark: config.darkWallpaperPath
        }
    }

    /// Builds an immutable `AutoThemeSnapshot` evaluated at `now` in `timeZone`.
    public func snapshot(
        isShown: Bool,
        now: Date = Date(),
        timeZone: TimeZone = .current
    ) -> AutoThemeSnapshot {
        let window = scheduleWindow(at: now, timeZone: timeZone)
        let active = lastAppliedAppearance ?? desiredAppearance(at: now, timeZone: timeZone)
        let lightLabel = SolarCalculator.formatMinuteOfDay(window.lightStart)
        let darkLabel = SolarCalculator.formatMinuteOfDay(window.darkStart)
        let scheduleText: String
        switch config.mode {
        case .solar:
            scheduleText = "Sunrise \(lightLabel) \u{00B7} Sunset \(darkLabel)"
        case .fixed, .manual:
            scheduleText = "Light \(lightLabel) \u{00B7} Dark \(darkLabel)"
        }
        let nextText: String
        if config.isEnabled, config.mode != .manual {
            let next = nextTransition(after: now, timeZone: timeZone)
            let nextMin = Self.minuteOfDay(for: next.date, timeZone: timeZone)
            let targetWord = next.targetAppearance == .light ? "Light" : "Dark"
            nextText = "Next: \(targetWord) \(SolarCalculator.formatMinuteOfDay(nextMin))"
        } else {
            nextText = "Schedule Off"
        }
        return AutoThemeSnapshot(
            isShown: isShown,
            config: config,
            activeAppearance: active,
            lightStartMinute: window.lightStart,
            darkStartMinute: window.darkStart,
            scheduleText: scheduleText,
            nextTransitionText: nextText,
            hasLightWallpaper: config.lightWallpaperPath != nil,
            hasDarkWallpaper: config.darkWallpaperPath != nil
        )
    }

    private nonisolated static func minuteOfDay(for date: Date, timeZone: TimeZone) -> Int {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        let comps = cal.dateComponents([.hour, .minute], from: date)
        return (comps.hour ?? 0) * AutoThemeMetrics.minutesPerHour + (comps.minute ?? 0)
    }
}
