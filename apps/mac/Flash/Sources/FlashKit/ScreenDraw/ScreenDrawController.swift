import Foundation

/// Coordinates `ScreenDrawModel` and `ScreenDrawDriver` with privacy-safe logging
/// (logs `active`, `tool`, and `strokeCount` only).
@MainActor
public final class ScreenDrawController {
    public let model: ScreenDrawModel
    private let driver: any ScreenDrawDriver
    private let log: LogSink?

    /// Invoked whenever active state, tool, ink, thickness, or strokes change.
    public var onStateChange: (@MainActor (ScreenDrawSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isActive: Bool {
        model.isActive
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: ScreenDrawModel = ScreenDrawModel(),
        driver: any ScreenDrawDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onBeginStroke = { [weak self] pt in self?.beginStroke(at: pt) }
        driver.onContinueStroke = { [weak self] pt in self?.continueStroke(to: pt) }
        driver.onEndStroke = { [weak self] pt in self?.endStroke(at: pt) }
        driver.onSelectTool = { [weak self] tool in self?.selectTool(tool) }
        driver.onSelectInk = { [weak self] ink in self?.selectInk(ink) }
        driver.onAdjustThickness = { [weak self] delta in _ = self?.adjustThickness(delta: delta) }
        driver.onUndo = { [weak self] in _ = self?.undo() }
        driver.onClear = { [weak self] in self?.clear() }
        driver.onClose = { [weak self] in self?.stop() }
    }

    /// Toggles the Live Screen Annotation overlay on or off.
    @discardableResult
    public func toggle() -> Bool {
        if model.isActive {
            stop()
            return false
        }
        start()
        return true
    }

    /// Activates the transparent full-screen annotation overlay across all attached screens.
    public func start() {
        model.setActive(true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
        onStatus?("Screen Draw active (Esc to finish)")
    }

    /// Immediately clears annotations, closes all overlay canvases, and releases observers.
    public func stop() {
        model.setActive(false)
        driver.tearDown()
        let snap = model.snapshot()
        logState(snap)
        onStateChange?(snap)
    }

    /// Selects a specific annotation tool and refreshes the overlay if active.
    public func selectTool(_ tool: DrawTool) {
        model.selectTool(tool)
        pushUpdateIfActive(logChange: true)
    }

    /// Cycles annotation tool (`.freehand -> .arrow -> .rectangle -> .highlight`).
    @discardableResult
    public func cycleTool() -> DrawTool {
        let next = model.cycleTool()
        pushUpdateIfActive(logChange: true)
        return next
    }

    /// Selects a studio ink colour and refreshes the overlay if active.
    public func selectInk(_ ink: DrawInk) {
        model.selectInk(ink)
        pushUpdateIfActive(logChange: false)
    }

    /// Cycles studio ink colour (`.champagne -> .amber -> .crimson -> .emerald`).
    @discardableResult
    public func cycleInk() -> DrawInk {
        let next = model.cycleInk()
        pushUpdateIfActive(logChange: false)
        return next
    }

    /// Adjusts stroke thickness by `delta` (`2...12 pt`).
    @discardableResult
    public func adjustThickness(delta: CGFloat) -> CGFloat {
        let width = model.adjustThickness(delta: delta)
        pushUpdateIfActive(logChange: false)
        return width
    }

    public func beginStroke(at point: CGPoint) {
        model.beginStroke(at: point)
        pushUpdateIfActive(logChange: false)
    }

    public func continueStroke(to point: CGPoint) {
        model.continueStroke(to: point)
        pushUpdateIfActive(logChange: false)
    }

    public func endStroke(at point: CGPoint? = nil) {
        model.endStroke(at: point)
        pushUpdateIfActive(logChange: true)
    }

    @discardableResult
    public func undo() -> Bool {
        let removed = model.undo()
        if removed {
            pushUpdateIfActive(logChange: true)
        }
        return removed
    }

    public func clear() {
        model.clear()
        pushUpdateIfActive(logChange: true)
    }

    /// Tears down all overlays, monitors, observers, and callbacks cleanly on app shutdown.
    public func shutdown() {
        driver.onBeginStroke = nil
        driver.onContinueStroke = nil
        driver.onEndStroke = nil
        driver.onSelectTool = nil
        driver.onSelectInk = nil
        driver.onAdjustThickness = nil
        driver.onUndo = nil
        driver.onClear = nil
        driver.onClose = nil
        model.setActive(false)
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func pushUpdateIfActive(logChange: Bool) {
        let snap = model.snapshot()
        if snap.isActive {
            driver.showOrUpdate(snapshot: snap)
        }
        if logChange {
            logState(snap)
        }
        onStateChange?(snap)
    }

    private func logState(_ snap: ScreenDrawSnapshot) {
        let activeFlag = snap.isActive ? 1 : 0
        log?.write(
            .info,
            "screen_draw active=\(activeFlag) tool=\(snap.tool.rawValue) strokeCount=\(snap.strokes.count)"
        )
    }
}
