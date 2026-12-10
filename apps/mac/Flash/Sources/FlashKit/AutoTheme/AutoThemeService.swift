import AppKit
import Foundation

/// Live driver owning lazy `AutoThemeOverlayPanel`, `NSWorkspace.shared.setDesktopImageURL`,
/// and an active-only one-shot schedule `Timer`.
/// Holds `panel == nil`, `scheduleTimer == nil`, and zero CPU while hidden and disabled.
@MainActor
public final class LiveAutoThemeDriver: AutoThemeDriver {
    public private(set) var panel: AutoThemeOverlayPanel?
    private var timer: Timer?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let appliesSystemWallpaper: Bool
    private let startsTimer: Bool

    public var onSelectMode: (@MainActor (AutoThemeScheduleMode) -> Void)?
    public var onCycleCity: (@MainActor () -> Void)?
    public var onPickWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onClearWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onApplyNow: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onScheduleTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var hasScheduleTimer: Bool {
        timer != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        appliesSystemWallpaper: Bool = true,
        startsTimer: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.appliesSystemWallpaper = appliesSystemWallpaper
        self.startsTimer = startsTimer
    }

    public func showOrUpdate(snapshot: AutoThemeSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        ensurePanel().showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        panel?.tearDown()
        panel = nil
    }

    @discardableResult
    public func applyDesktopWallpaper(url: URL) -> Bool {
        guard appliesSystemWallpaper else { return true }
        let screens = NSScreen.screens
        guard !screens.isEmpty else { return false }
        var appliedAny = false
        for screen in screens {
            do {
                try NSWorkspace.shared.setDesktopImageURL(url, for: screen, options: [:])
                appliedAny = true
            } catch {
                continue
            }
        }
        return appliedAny
    }

    public func scheduleTimer(intervalSeconds: TimeInterval?) {
        stopTimer()
        guard startsTimer, let rawInterval = intervalSeconds else { return }
        let clamped = min(
            max(rawInterval, AutoThemeMetrics.minScheduleCheckIntervalSeconds),
            AutoThemeMetrics.maxScheduleCheckIntervalSeconds
        )
        timer = Timer.scheduledTimer(withTimeInterval: clamped, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.timer = nil
                self?.onScheduleTick?()
            }
        }
    }

    public func tearDown() {
        stopTimer()
        hide()
    }

    private func ensurePanel() -> AutoThemeOverlayPanel {
        if let panel {
            return panel
        }
        let created = AutoThemeOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onSelectMode = { [weak self] mode in self?.onSelectMode?(mode) }
        created.onCycleCity = { [weak self] in self?.onCycleCity?() }
        created.onPickWallpaper = { [weak self] appearance in self?.onPickWallpaper?(appearance) }
        created.onClearWallpaper = { [weak self] appearance in self?.onClearWallpaper?(appearance) }
        created.onApplyNow = { [weak self] appearance in self?.onApplyNow?(appearance) }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private func stopTimer() {
        timer?.invalidate()
        timer = nil
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
/// Never touches real desktop wallpapers or creates windows/timers.
@MainActor
public final class RecordingAutoThemeDriver: AutoThemeDriver {
    public private(set) var isShown = false
    public private(set) var hasScheduleTimer = false
    public private(set) var lastScheduledInterval: TimeInterval?
    public private(set) var appliedWallpaperCount = 0
    public private(set) var lastAppliedWallpaperURL: URL?
    public private(set) var updateCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: AutoThemeSnapshot?

    public var onSelectMode: (@MainActor (AutoThemeScheduleMode) -> Void)?
    public var onCycleCity: (@MainActor () -> Void)?
    public var onPickWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onClearWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onApplyNow: (@MainActor (AutoThemeAppearance) -> Void)?
    public var onScheduleTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: AutoThemeSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        isShown = false
    }

    @discardableResult
    public func applyDesktopWallpaper(url: URL) -> Bool {
        appliedWallpaperCount += 1
        lastAppliedWallpaperURL = url
        return true
    }

    public func scheduleTimer(intervalSeconds: TimeInterval?) {
        lastScheduledInterval = intervalSeconds
        hasScheduleTimer = intervalSeconds != nil
    }

    public func tearDown() {
        isShown = false
        hasScheduleTimer = false
        lastScheduledInterval = nil
        tearDownCount += 1
    }
}
