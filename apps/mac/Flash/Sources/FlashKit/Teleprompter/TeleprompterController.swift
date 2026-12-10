import Foundation

/// Coordinates `TeleprompterModel`, `TeleprompterDriver`, and concealed-safe clipboard loading.
/// Privacy: never logs script text or clipboard content; logs `shown`, `playing`, `words`, and `speed` only.
@MainActor
public final class TeleprompterController {
    public let model: TeleprompterModel
    private let driver: any TeleprompterDriver
    private let readClipboard: @MainActor () -> (text: String?, types: [String])
    private let nowMs: @MainActor () -> Int64
    private let log: LogSink?

    /// Invoked whenever panel visibility, playback state, speed, font, or scroll offset changes.
    public var onStateChange: (@MainActor (TeleprompterSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains script text).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isPlaying: Bool {
        model.isPlaying
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: TeleprompterModel = TeleprompterModel(),
        driver: any TeleprompterDriver,
        readClipboard: @escaping @MainActor () -> (text: String?, types: [String]) = { (nil, []) },
        nowMs: @escaping @MainActor () -> Int64 = {
            Int64((ProcessInfo.processInfo.systemUptime * TeleprompterMetrics.msPerSecondDouble).rounded())
        },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.readClipboard = readClipboard
        self.nowMs = nowMs
        self.log = log

        driver.onTick = { [weak self] in _ = self?.tick() }
        driver.onTogglePlayPause = { [weak self] in _ = self?.togglePlayPause() }
        driver.onAdjustSpeed = { [weak self] delta in _ = self?.adjustSpeed(delta: delta) }
        driver.onAdjustFontSize = { [weak self] delta in _ = self?.adjustFontSize(delta: delta) }
        driver.onReset = { [weak self] in self?.resetToTop() }
        driver.onPasteScript = { [weak self] in _ = self?.pasteScriptFromClipboard() }
        driver.onClose = { [weak self] in self?.hide() }
        driver.onMetricsChanged = { [weak self] contentH, viewportH in
            self?.model.setViewportMetrics(contentHeightPt: contentH, viewportHeightPt: viewportH)
        }
    }

    /// Toggles the Floating Teleprompter panel visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the Floating Teleprompter panel docked top-center beneath the webcam.
    public func show() {
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the Floating Teleprompter panel and pauses scrolling so zero timers run.
    public func hide() {
        model.setPlaying(false, nowMs: nowMs())
        driver.hide()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Toggles smooth auto-scrolling on or off; shows the panel if hidden when starting playback.
    @discardableResult
    public func togglePlayPause() -> Bool {
        let playing = model.togglePlayPause(nowMs: nowMs())
        let shouldShow = driver.isShown || playing
        let snap = model.snapshot(isShown: shouldShow)
        if shouldShow {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?(playing ? "Teleprompter playing" : "Teleprompter paused")
        return playing
    }

    /// Resets scrolling to the top of the script and pauses playback.
    public func resetToTop() {
        model.resetToTop()
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    /// Adjusts scrolling speed by `delta` (`20...200 pt/s`).
    @discardableResult
    public func adjustSpeed(delta: CGFloat) -> CGFloat {
        let speed = model.adjustSpeed(delta: delta)
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        return speed
    }

    /// Adjusts script font size by `delta` (`14...32 pt`).
    @discardableResult
    public func adjustFontSize(delta: CGFloat) -> CGFloat {
        let size = model.adjustFontSize(delta: delta)
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        return size
    }

    /// Loads `script` directly into the teleprompter, resets scroll to top, and reveals the panel.
    public func loadScript(_ script: String) {
        model.loadScript(script)
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
        onStatus?("Loaded \(snap.wordCount) word(s) into Teleprompter")
    }

    /// Loads plain text from the clipboard while strictly blocking concealed/password-manager items.
    @discardableResult
    public func pasteScriptFromClipboard() -> Bool {
        let (text, types) = readClipboard()
        if TeleprompterModel.isConcealedPasteboard(types: types) {
            onStatus?("Clipboard item is concealed and was not loaded")
            return false
        }
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            onStatus?("Clipboard has no text to load")
            return false
        }
        loadScript(text)
        return true
    }

    /// Advances smooth scrolling from monotonic uptime; stops timer automatically upon reaching the bottom.
    @discardableResult
    public func tick() -> TeleprompterSnapshot {
        guard model.isPlaying else {
            return model.snapshot(isShown: driver.isShown, justFinished: false)
        }
        let snap = model.tick(nowMs: nowMs(), isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        if snap.justFinished {
            logState(snap)
            onStatus?("Teleprompter reached end of script")
        }
        onStateChange?(snap)
        return snap
    }

    /// Stops timers, hides and tears down the panel, and clears all callbacks on app shutdown.
    public func shutdown() {
        driver.onTick = nil
        driver.onTogglePlayPause = nil
        driver.onAdjustSpeed = nil
        driver.onAdjustFontSize = nil
        driver.onReset = nil
        driver.onPasteScript = nil
        driver.onClose = nil
        driver.onMetricsChanged = nil
        model.setPlaying(false, nowMs: nowMs())
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func logState(_ snap: TeleprompterSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        let playingFlag = snap.isPlaying ? 1 : 0
        let speedInt = Int(snap.speedPtPerSec.rounded())
        log?.write(
            .info,
            "teleprompter shown=\(shownFlag) playing=\(playingFlag) words=\(snap.wordCount) speed=\(speedInt)"
        )
    }
}
