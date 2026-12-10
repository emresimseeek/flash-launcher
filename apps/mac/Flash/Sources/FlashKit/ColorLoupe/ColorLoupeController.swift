import Foundation

/// Coordinates `ColorLoupeModel`, the zero-permission `NSColorSampler` driver, and clipboard copying.
/// Logs state, format, history count, and WCAG grade only.
@MainActor
public final class ColorLoupeController {
    public let model: ColorLoupeModel
    private let driver: any ColorLoupeDriver
    private let copyText: @MainActor (String) -> Void
    private let log: LogSink?

    /// Invoked whenever panel visibility, active colour, format, or WCAG contrast changes.
    public var onStateChange: (@MainActor (ColorLoupeSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: ColorLoupeModel = ColorLoupeModel(),
        driver: any ColorLoupeDriver,
        copyText: @escaping @MainActor (String) -> Void = { _ in },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.copyText = copyText
        self.log = log

        driver.onPickTarget = { [weak self] target in self?.pick(target: target) }
        driver.onCopyActive = { [weak self] in self?.copyActiveColor() }
        driver.onCycleFormat = { [weak self] in _ = self?.cycleFormat() }
        driver.onSwapPair = { [weak self] in self?.swapContrastPair() }
        driver.onSelectHistory = { [weak self] color in self?.selectHistoryColor(color) }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Screen Color Loupe & Contrast panel visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the Screen Color Loupe & Contrast panel.
    public func show() {
        let snap = model.snapshot(isShown: true)
        driver.show(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the Screen Color Loupe & Contrast panel cleanly.
    public func hide() {
        driver.hide()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Launches the zero-permission `NSColorSampler` magnifier for `target` (`active`, `foreground`, or `background`).
    public func pick(target: ColorLoupePickTarget = .active) {
        driver.sampleScreenColor { [weak self] sampled in
            guard let self, let sampled else { return }
            self.applySampledColor(sampled, target: target)
        }
    }

    /// Applies a sampled colour to `target`, copies its formatted value, and refreshes the floating panel.
    public func applySampledColor(_ color: RgbColor, target: ColorLoupePickTarget = .active) {
        model.pickColor(color, target: target)
        let formatted = model.formattedActiveColor
        copyText(formatted)
        let snap = model.snapshot(isShown: true)
        if driver.isShown {
            driver.update(snapshot: snap)
        } else {
            driver.show(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Copied \(formatted) \u{00B7} \(snap.contrast.formatLine())")
    }

    /// Copies the currently formatted active colour to the clipboard.
    public func copyActiveColor() {
        let formatted = model.formattedActiveColor
        copyText(formatted)
        onStatus?("Copied \(formatted)")
    }

    /// Cycles display/copy format between `HEX`, `RGB`, and `HSL`.
    @discardableResult
    public func cycleFormat() -> ColorLoupeFormat {
        let nextFormat = model.cycleFormat()
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.update(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Format \(nextFormat.label) \u{00B7} \(snap.formattedActiveColor)")
        return nextFormat
    }

    /// Swaps pinned Foreground and Background contrast colours.
    public func swapContrastPair() {
        model.swapContrastPair()
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.update(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Swapped FG/BG \u{00B7} \(snap.contrast.formatLine())")
    }

    /// Selects a colour from the recent 8-colour RAM history and copies it.
    public func selectHistoryColor(_ color: RgbColor) {
        applySampledColor(color, target: .active)
    }

    /// Hides the panel and releases callbacks on app shutdown.
    public func shutdown() {
        driver.onPickTarget = nil
        driver.onCopyActive = nil
        driver.onCycleFormat = nil
        driver.onSwapPair = nil
        driver.onSelectHistory = nil
        driver.onClose = nil
        driver.hide()
        onStateChange = nil
        onStatus = nil
    }

    private func logState(_ snap: ColorLoupeSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        let fmt = snap.format.rawValue
        let wcag = snap.contrast.level.rawValue
        log?.write(.info, "color_loupe shown=\(shownFlag) format=\(fmt) history=\(snap.history.count) wcag=\(wcag)")
    }
}
