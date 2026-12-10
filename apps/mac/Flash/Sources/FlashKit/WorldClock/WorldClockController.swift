import Foundation

/// Coordinates `WorldClockModel` and `WorldClockDriver` with real IANA timezone evaluation,
/// meeting time scrubbing, clipboard formatting, and privacy-safe logging (logs `shown`, `preset`,
/// `cityCount`, and `scrubMinutes` only).
@MainActor
public final class WorldClockController {
    public let model: WorldClockModel
    private let driver: any WorldClockDriver
    private let now: @MainActor () -> Date
    private let referenceTimeZone: @MainActor () -> TimeZone
    private let copyText: @MainActor (String) -> Void
    private let log: LogSink?

    /// Invoked whenever visibility, preset, city list, scrub offset, format, or live clock tick updates.
    public var onStateChange: (@MainActor (WorldClockSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: WorldClockModel = WorldClockModel(),
        driver: any WorldClockDriver,
        now: @escaping @MainActor () -> Date = { Date() },
        referenceTimeZone: @escaping @MainActor () -> TimeZone = { .current },
        copyText: @escaping @MainActor (String) -> Void = { _ in },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.now = now
        self.referenceTimeZone = referenceTimeZone
        self.copyText = copyText
        self.log = log

        driver.onScrubMinutes = { [weak self] minutes in
            self?.scrub(minutes: minutes, snapToStep: true)
        }
        driver.onResetScrub = { [weak self] in
            self?.resetScrub()
        }
        driver.onToggle24Hour = { [weak self] in
            _ = self?.toggle24Hour()
        }
        driver.onCyclePreset = { [weak self] in
            _ = self?.cyclePreset()
        }
        driver.onCopyTimes = { [weak self] in
            _ = self?.copyTimes()
        }
        driver.onRefreshTick = { [weak self] in
            self?.refreshTick()
        }
        driver.onClose = { [weak self] in
            self?.hide()
        }
    }

    /// Toggles the Floating World Clock Strip HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the strip HUD and starts the active-only refresh timer.
    public func show() {
        let snap = buildSnapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the strip HUD and stops the refresh timer immediately (zero idle CPU).
    public func hide() {
        driver.hide()
        let snap = buildSnapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Scrubs the meeting preview offset within `-720...720` minutes.
    public func scrub(minutes: Int, snapToStep: Bool = true) {
        _ = model.setScrubOffsetMinutes(minutes, snapToStep: snapToStep)
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        onStateChange?(snap)
    }

    /// Resets the meeting scrubber back to live current time (`Now`).
    public func resetScrub() {
        model.resetScrub()
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    /// Switches between 24-hour and 12-hour clock display.
    @discardableResult
    public func toggle24Hour() -> Bool {
        let is24 = model.toggle24Hour()
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        onStateChange?(snap)
        return is24
    }

    /// Selects one of the 3 team timezone presets.
    public func selectPreset(_ preset: WorldClockPreset) {
        model.selectPreset(preset)
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Preset: \(preset.title)")
    }

    /// Cycles to the next team timezone preset.
    @discardableResult
    public func cyclePreset() -> WorldClockPreset {
        let next = model.cyclePreset()
        let snap = buildSnapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Preset: \(next.title)")
        return next
    }

    /// Formats the current (or scrubbed) team timezone summary and copies it to the clipboard.
    @discardableResult
    public func copyTimes() -> String {
        let snap = buildSnapshot(isShown: driver.isShown)
        let text = WorldClockModel.formatClipboardSummary(snap)
        copyText(text)
        onStatus?("Copied team times (\(snap.scrubLabel))")
        return text
    }

    /// Refreshes displayed city clocks while the strip is visible.
    public func refreshTick() {
        guard driver.isShown else { return }
        let snap = buildSnapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap)
    }

    /// Unconditionally invalidates the refresh timer, closes the panel, and clears callbacks.
    public func shutdown() {
        driver.onScrubMinutes = nil
        driver.onResetScrub = nil
        driver.onToggle24Hour = nil
        driver.onCyclePreset = nil
        driver.onCopyTimes = nil
        driver.onRefreshTick = nil
        driver.onClose = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func buildSnapshot(isShown: Bool) -> WorldClockSnapshot {
        model.snapshot(
            isShown: isShown,
            now: now(),
            referenceTimeZone: referenceTimeZone()
        )
    }

    private func logState(_ snap: WorldClockSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        log?.write(
            .info,
            "world_clock shown=\(shownFlag) preset=\(snap.preset.rawValue) cityCount=\(snap.cities.count) scrubMinutes=\(snap.scrubOffsetMinutes)"
        )
    }
}
