import AppKit
import Foundation

/// Transparent full-screen annotation `NSPanel` covering one `NSScreen` at `.screenSaver` level.
/// Renders live `NSBezierPath` strokes and handles keyboard shortcuts (`Esc`, `⌘Z`, `1..4`, `C`).
@MainActor
public final class ScreenDrawCanvasPanel: NSPanel {
    public let isPrimaryScreen: Bool
    private let ordersOnScreen: Bool
    private let canvasView: ScreenDrawCanvasView
    public private(set) var surfaceFrame: NSRect
    public private(set) var isShown = false
    /// Counts the times the panel decided to order itself front, so tests can prove that drag events never
    /// reorder the window or take key status back.
    public private(set) var orderFrontCount = 0

    public var onBeginStroke: (@MainActor (CGPoint) -> Void)? {
        get { canvasView.onBeginStroke }
        set { canvasView.onBeginStroke = newValue }
    }

    public var onContinueStroke: (@MainActor (CGPoint) -> Void)? {
        get { canvasView.onContinueStroke }
        set { canvasView.onContinueStroke = newValue }
    }

    public var onEndStroke: (@MainActor (CGPoint) -> Void)? {
        get { canvasView.onEndStroke }
        set { canvasView.onEndStroke = newValue }
    }

    public var onSelectTool: (@MainActor (DrawTool) -> Void)? {
        didSet { canvasView.onSelectTool = onSelectTool }
    }

    public var onSelectInk: (@MainActor (DrawInk) -> Void)? {
        didSet { canvasView.onSelectInk = onSelectInk }
    }

    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?

    public var onUndo: (@MainActor () -> Void)? {
        didSet { canvasView.onUndo = onUndo }
    }

    public var onClear: (@MainActor () -> Void)? {
        didSet { canvasView.onClear = onClear }
    }

    public var onClose: (@MainActor () -> Void)? {
        didSet { canvasView.onClose = onClose }
    }

    public init(contentRect: NSRect, isPrimaryScreen: Bool, ordersOnScreen: Bool = true) {
        self.isPrimaryScreen = isPrimaryScreen
        self.ordersOnScreen = ordersOnScreen
        self.surfaceFrame = contentRect
        self.canvasView = ScreenDrawCanvasView(
            frame: NSRect(origin: .zero, size: contentRect.size),
            screenOrigin: contentRect.origin,
            showsToolbar: isPrimaryScreen
        )
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .screenSaver
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = ScreenDrawMetrics.canvasCaptureColor
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier(
            isPrimaryScreen ? "flash.screendraw.primary" : "flash.screendraw.secondary"
        )
        setAccessibilityLabel("Live Screen Annotation Canvas")
        contentView = canvasView
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public override func cancelOperation(_ sender: Any?) {
        onClose?()
    }

    public override func keyDown(with event: NSEvent) {
        if handleShortcut(event: event) {
            return
        }
        super.keyDown(with: event)
    }

    /// Handles annotation keyboard shortcuts (`Esc`, `⌘Z`, `1..4`, `C`, `[`, `]`).
    @discardableResult
    public func handleShortcut(event: NSEvent) -> Bool {
        if event.keyCode == ScreenDrawMetrics.escKeyCode {
            onClose?()
            return true
        }
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""
        if flags.contains(.command), chars == "z" {
            onUndo?()
            return true
        }
        if !flags.contains(.command), !flags.contains(.control), !flags.contains(.option) {
            switch chars {
            case "1":
                onSelectTool?(.freehand)
                return true
            case "2":
                onSelectTool?(.arrow)
                return true
            case "3":
                onSelectTool?(.rectangle)
                return true
            case "4":
                onSelectTool?(.highlight)
                return true
            case "c":
                onClear?()
                return true
            case "[":
                onAdjustThickness?(-ScreenDrawMetrics.thicknessStepPt)
                return true
            case "]":
                onAdjustThickness?(ScreenDrawMetrics.thicknessStepPt)
                return true
            default:
                break
            }
        }
        return false
    }

    public func render(snapshot: ScreenDrawSnapshot, frame newFrame: NSRect) {
        surfaceFrame = newFrame
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
        canvasView.frame = NSRect(origin: .zero, size: newFrame.size)
        canvasView.update(snapshot: snapshot, screenOrigin: newFrame.origin)
        if !isShown {
            orderFrontCount += 1
            if ordersOnScreen {
                if isPrimaryScreen {
                    makeKeyAndOrderFront(nil)
                } else {
                    orderFrontRegardless()
                }
            }
        }
        isShown = true
    }

    /// Redraws strokes and the toolbar only; the frame and the window order change only through
    /// `render(snapshot:frame:)` on start and on a display change.
    public func refreshContent(snapshot: ScreenDrawSnapshot) {
        canvasView.update(snapshot: snapshot, screenOrigin: surfaceFrame.origin)
    }

    public func tearDown() {
        isShown = false
        onBeginStroke = nil
        onContinueStroke = nil
        onEndStroke = nil
        onSelectTool = nil
        onSelectInk = nil
        onAdjustThickness = nil
        onUndo = nil
        onClear = nil
        onClose = nil
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }
}

/// Compact top-center Space Black Matte floating annotation toolbar.
@MainActor
private final class ScreenDrawToolbarView: NSView {
    private let penButton = NSButton()
    private let arrowButton = NSButton()
    private let boxButton = NSButton()
    private let highlightButton = NSButton()
    private var inkButtons: [(ink: DrawInk, button: NSButton)] = []
    private let undoButton = NSButton()
    private let clearButton = NSButton()
    private let doneButton = NSButton()

    var onSelectTool: (@MainActor (DrawTool) -> Void)?
    var onSelectInk: (@MainActor (DrawInk) -> Void)?
    var onUndo: (@MainActor () -> Void)?
    var onClear: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ScreenDrawMetrics.toolbarCornerRadius
        layer?.borderWidth = ScreenDrawMetrics.borderWidth
        layer?.backgroundColor = ScreenDrawMetrics.toolbarBackground(for: self)
        layer?.borderColor = ScreenDrawMetrics.toolbarBorder(for: self)

        configureToolButton(penButton, title: "Pen", action: #selector(handlePen))
        configureToolButton(arrowButton, title: "Arrow", action: #selector(handleArrow))
        configureToolButton(boxButton, title: "Box", action: #selector(handleBox))
        configureToolButton(highlightButton, title: "Highlight", action: #selector(handleHighlight))

        for (index, ink) in DrawInk.allCases.enumerated() {
            let swatch = NSButton()
            swatch.isBordered = false
            swatch.title = ""
            swatch.tag = index
            swatch.wantsLayer = true
            swatch.layer?.cornerRadius = ScreenDrawMetrics.inkSwatchRadius
            swatch.layer?.backgroundColor = ScreenDrawMetrics.inkColor(for: ink).cgColor
            swatch.target = self
            swatch.action = #selector(handleInk(_:))
            swatch.setAccessibilityLabel("Ink \(ink.title)")
            addSubview(swatch)
            inkButtons.append((ink: ink, button: swatch))
        }

        configureToolButton(undoButton, title: "Undo", action: #selector(handleUndo))
        configureToolButton(clearButton, title: "Clear", action: #selector(handleClear))
        configureToolButton(doneButton, title: "Done (Esc)", action: #selector(handleClose))

        addSubview(penButton)
        addSubview(arrowButton)
        addSubview(boxButton)
        addSubview(highlightButton)
        addSubview(undoButton)
        addSubview(clearButton)
        addSubview(doneButton)
        layoutControls()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func update(tool: DrawTool, ink: DrawInk) {
        applyToolStyle(penButton, title: "Pen", selected: tool == .freehand)
        applyToolStyle(arrowButton, title: "Arrow", selected: tool == .arrow)
        applyToolStyle(boxButton, title: "Box", selected: tool == .rectangle)
        applyToolStyle(highlightButton, title: "Highlight", selected: tool == .highlight)

        for entry in inkButtons {
            let selected = entry.ink == ink
            entry.button.layer?.borderWidth =
                selected ? ScreenDrawMetrics.inkSelectedBorderWidth : ScreenDrawMetrics.borderWidth
            entry.button.layer?.borderColor =
                selected
                ? ScreenDrawMetrics.selectedSwatchBorder
                : ScreenDrawMetrics.toolbarBorder(for: self)
        }
    }

    override func layout() {
        super.layout()
        layoutControls()
    }

    private func configureToolButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = ScreenDrawMetrics.buttonCornerRadius
        button.layer?.backgroundColor = ScreenDrawMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
        applyToolStyle(button, title: title, selected: false)
    }

    private func applyToolStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? ScreenDrawMetrics.selectedToolBackground(for: self)
            : ScreenDrawMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? ScreenDrawMetrics.selectedControlFont : ScreenDrawMetrics.controlFont,
                .foregroundColor: selected
                    ? ScreenDrawMetrics.accentTextColor
                    : ScreenDrawMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutControls() {
        let gap = ScreenDrawMetrics.toolbarGap
        let btnH = ScreenDrawMetrics.buttonHeight
        let btnY = ((bounds.height - btnH) / ScreenDrawMetrics.halfDivisor).rounded()
        let swatchSize = ScreenDrawMetrics.inkSwatchSize
        let swatchY = ((bounds.height - swatchSize) / ScreenDrawMetrics.halfDivisor).rounded()

        var x = ScreenDrawMetrics.toolbarPadX
        penButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.penButtonWidth, height: btnH)
        x += ScreenDrawMetrics.penButtonWidth + gap
        arrowButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.arrowButtonWidth, height: btnH)
        x += ScreenDrawMetrics.arrowButtonWidth + gap
        boxButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.boxButtonWidth, height: btnH)
        x += ScreenDrawMetrics.boxButtonWidth + gap
        highlightButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.highlightButtonWidth, height: btnH)
        x += ScreenDrawMetrics.highlightButtonWidth + ScreenDrawMetrics.toolbarPadX

        for entry in inkButtons {
            entry.button.frame = NSRect(x: x, y: swatchY, width: swatchSize, height: swatchSize)
            x += swatchSize + gap
        }
        x += ScreenDrawMetrics.toolbarPadX - gap

        undoButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.actionButtonWidth, height: btnH)
        x += ScreenDrawMetrics.actionButtonWidth + gap
        clearButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.actionButtonWidth, height: btnH)
        x += ScreenDrawMetrics.actionButtonWidth + gap
        doneButton.frame = NSRect(x: x, y: btnY, width: ScreenDrawMetrics.doneButtonWidth, height: btnH)
    }

    @objc private func handlePen() { onSelectTool?(.freehand) }
    @objc private func handleArrow() { onSelectTool?(.arrow) }
    @objc private func handleBox() { onSelectTool?(.rectangle) }
    @objc private func handleHighlight() { onSelectTool?(.highlight) }
    @objc private func handleUndo() { onUndo?() }
    @objc private func handleClear() { onClear?() }
    @objc private func handleClose() { onClose?() }

    @objc private func handleInk(_ sender: NSButton) {
        let all = DrawInk.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectInk?(all[sender.tag])
    }
}

/// Transparent full-screen `NSBezierPath` drawing canvas translating global screen coordinates cleanly.
@MainActor
private final class ScreenDrawCanvasView: NSView {
    private var snapshot = ScreenDrawSnapshot(
        isActive: false,
        tool: .freehand,
        ink: .champagne,
        thicknessPt: ScreenDrawMetrics.defaultThicknessPt,
        strokes: [],
        activeStroke: nil
    )
    private var screenOrigin: CGPoint
    private let toolbar: ScreenDrawToolbarView?

    var onBeginStroke: (@MainActor (CGPoint) -> Void)?
    var onContinueStroke: (@MainActor (CGPoint) -> Void)?
    var onEndStroke: (@MainActor (CGPoint) -> Void)?

    var onSelectTool: (@MainActor (DrawTool) -> Void)? {
        get { toolbar?.onSelectTool }
        set { toolbar?.onSelectTool = newValue }
    }

    var onSelectInk: (@MainActor (DrawInk) -> Void)? {
        get { toolbar?.onSelectInk }
        set { toolbar?.onSelectInk = newValue }
    }

    var onUndo: (@MainActor () -> Void)? {
        didSet { toolbar?.onUndo = onUndo }
    }

    var onClear: (@MainActor () -> Void)? {
        get { toolbar?.onClear }
        set { toolbar?.onClear = newValue }
    }

    var onClose: (@MainActor () -> Void)? {
        get { toolbar?.onClose }
        set { toolbar?.onClose = newValue }
    }

    override var isOpaque: Bool { false }

    init(frame frameRect: NSRect, screenOrigin: CGPoint, showsToolbar: Bool) {
        self.screenOrigin = screenOrigin
        if showsToolbar {
            self.toolbar = ScreenDrawToolbarView(frame: ScreenDrawModel.toolbarFrame(in: frameRect))
        } else {
            self.toolbar = nil
        }
        super.init(frame: frameRect)
        if let toolbar {
            addSubview(toolbar)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func update(snapshot: ScreenDrawSnapshot, screenOrigin: CGPoint) {
        self.snapshot = snapshot
        self.screenOrigin = screenOrigin
        toolbar?.update(tool: snapshot.tool, ink: snapshot.ink)
        needsDisplay = true
    }

    override func layout() {
        super.layout()
        toolbar?.frame = ScreenDrawModel.toolbarFrame(in: bounds)
    }

    override func mouseDown(with event: NSEvent) {
        let local = convert(event.locationInWindow, from: nil)
        if let toolbar, toolbar.frame.contains(local) {
            return
        }
        onBeginStroke?(toGlobal(local))
    }

    override func mouseDragged(with event: NSEvent) {
        let local = convert(event.locationInWindow, from: nil)
        onContinueStroke?(toGlobal(local))
    }

    override func mouseUp(with event: NSEvent) {
        let local = convert(event.locationInWindow, from: nil)
        onEndStroke?(toGlobal(local))
    }

    override func rightMouseDown(with event: NSEvent) {
        onUndo?()
    }

    override func draw(_ dirtyRect: NSRect) {
        for stroke in snapshot.strokes {
            drawStroke(stroke)
        }
        if let active = snapshot.activeStroke {
            drawStroke(active)
        }
    }

    private func toGlobal(_ local: CGPoint) -> CGPoint {
        CGPoint(x: screenOrigin.x + local.x, y: screenOrigin.y + local.y)
    }

    private func toLocal(_ global: CGPoint) -> CGPoint {
        CGPoint(x: global.x - screenOrigin.x, y: global.y - screenOrigin.y)
    }

    private func drawStroke(_ stroke: DrawStroke) {
        guard !stroke.points.isEmpty else { return }
        let isHighlight = stroke.tool == .highlight
        let color = ScreenDrawMetrics.inkColor(for: stroke.ink, isHighlight: isHighlight)
        color.setStroke()

        switch stroke.tool {
        case .freehand, .highlight:
            let path = NSBezierPath()
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            path.lineWidth =
                isHighlight
                ? stroke.thicknessPt * ScreenDrawMetrics.highlightWidthMultiplier
                : stroke.thicknessPt
            let first = toLocal(stroke.points[0])
            path.move(to: first)
            if stroke.points.count == 1 {
                path.line(to: first)
            } else {
                for pt in stroke.points.dropFirst() {
                    path.line(to: toLocal(pt))
                }
            }
            path.stroke()

        case .arrow:
            guard let startGlobal = stroke.startPoint, let endGlobal = stroke.endPoint else { return }
            let start = toLocal(startGlobal)
            let end = toLocal(endGlobal)
            let path = NSBezierPath()
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            path.lineWidth = stroke.thicknessPt
            path.move(to: start)
            path.line(to: end)
            if let head = ScreenDrawModel.computeArrowHead(
                from: start,
                to: end,
                thicknessPt: stroke.thicknessPt
            ) {
                path.move(to: head.leftWing)
                path.line(to: head.tip)
                path.line(to: head.rightWing)
            }
            path.stroke()

        case .rectangle:
            let globalRect = stroke.shapeRect
            let localRect = CGRect(
                x: globalRect.origin.x - screenOrigin.x,
                y: globalRect.origin.y - screenOrigin.y,
                width: globalRect.width,
                height: globalRect.height
            )
            let path = NSBezierPath(
                roundedRect: localRect,
                xRadius: ScreenDrawMetrics.rectCornerRadius,
                yRadius: ScreenDrawMetrics.rectCornerRadius
            )
            path.lineWidth = stroke.thicknessPt
            path.stroke()
        }
    }
}

/// Multi-monitor live annotation driver owning one `ScreenDrawCanvasPanel` per attached display,
/// observing `NSApplication.didChangeScreenParametersNotification` and local `Esc` ONLY while active.
/// Holds zero panels, zero timers, zero monitors, and zero observers while inactive.
@MainActor
public final class MultiScreenDrawDriver: ScreenDrawDriver {
    public private(set) var windows: [ScreenDrawCanvasPanel] = []
    private let screenFramesProvider: @MainActor () -> [NSRect]
    private let notificationCenter: NotificationCenter
    private let ordersOnScreen: Bool
    private let installsKeyMonitor: Bool
    private var localKeyMonitor: Any?
    private var screenObserver: NSObjectProtocol?
    private var lastSnapshot: ScreenDrawSnapshot?

    public var onBeginStroke: (@MainActor (CGPoint) -> Void)?
    public var onContinueStroke: (@MainActor (CGPoint) -> Void)?
    public var onEndStroke: (@MainActor (CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (DrawTool) -> Void)?
    public var onSelectInk: (@MainActor (DrawInk) -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onClear: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isActive: Bool {
        lastSnapshot?.isActive == true && !windows.isEmpty
    }

    public var overlayCount: Int {
        windows.count
    }

    public var hasScreenObserver: Bool {
        screenObserver != nil
    }

    public var hasKeyMonitor: Bool {
        localKeyMonitor != nil
    }

    public init(
        screenFramesProvider: (@MainActor () -> [NSRect])? = nil,
        notificationCenter: NotificationCenter = .default,
        ordersOnScreen: Bool = true,
        installsKeyMonitor: Bool = true
    ) {
        self.screenFramesProvider = screenFramesProvider ?? { NSScreen.screens.map(\.frame) }
        self.notificationCenter = notificationCenter
        self.ordersOnScreen = ordersOnScreen
        self.installsKeyMonitor = installsKeyMonitor
    }

    public func showOrUpdate(snapshot: ScreenDrawSnapshot) {
        guard snapshot.isActive else {
            tearDown()
            return
        }
        lastSnapshot = snapshot
        installScreenObserverIfNeeded()
        installKeyMonitorIfNeeded()
        // Displays change only through the screen-parameters observer, so drag events and tool changes skip
        // the screen query and the reorder and redraw content alone.
        if windows.isEmpty {
            reconcileWindows(snapshot: snapshot)
        } else {
            for window in windows {
                window.refreshContent(snapshot: snapshot)
            }
        }
    }

    public func tearDown() {
        lastSnapshot = nil
        if let localKeyMonitor {
            NSEvent.removeMonitor(localKeyMonitor)
            self.localKeyMonitor = nil
        }
        if let screenObserver {
            notificationCenter.removeObserver(screenObserver)
            self.screenObserver = nil
        }
        for window in windows {
            window.tearDown()
        }
        windows.removeAll()
    }

    public func syncScreens() {
        guard let snapshot = lastSnapshot, snapshot.isActive else { return }
        reconcileWindows(snapshot: snapshot)
    }

    private func reconcileWindows(snapshot: ScreenDrawSnapshot) {
        let frames = screenFramesProvider()
        while windows.count > frames.count {
            let extra = windows.removeLast()
            extra.tearDown()
        }
        while windows.count < frames.count {
            let idx = windows.count
            let panel = ScreenDrawCanvasPanel(
                contentRect: frames[idx],
                isPrimaryScreen: idx == 0,
                ordersOnScreen: ordersOnScreen
            )
            panel.onBeginStroke = { [weak self] pt in self?.onBeginStroke?(pt) }
            panel.onContinueStroke = { [weak self] pt in self?.onContinueStroke?(pt) }
            panel.onEndStroke = { [weak self] pt in self?.onEndStroke?(pt) }
            panel.onSelectTool = { [weak self] tool in self?.onSelectTool?(tool) }
            panel.onSelectInk = { [weak self] ink in self?.onSelectInk?(ink) }
            panel.onAdjustThickness = { [weak self] delta in self?.onAdjustThickness?(delta) }
            panel.onUndo = { [weak self] in self?.onUndo?() }
            panel.onClear = { [weak self] in self?.onClear?() }
            panel.onClose = { [weak self] in self?.onClose?() }
            windows.append(panel)
        }
        for (window, rect) in zip(windows, frames) {
            window.render(snapshot: snapshot, frame: rect)
        }
    }

    private func installKeyMonitorIfNeeded() {
        guard installsKeyMonitor, localKeyMonitor == nil else { return }
        localKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard event.keyCode == ScreenDrawMetrics.escKeyCode else {
                return event
            }
            MainActor.assumeIsolated {
                self?.onClose?()
            }
            return nil
        }
    }

    private func installScreenObserverIfNeeded() {
        guard screenObserver == nil else { return }
        screenObserver = notificationCenter.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    self?.syncScreens()
                }
            } else {
                Task { @MainActor [weak self] in
                    self?.syncScreens()
                }
            }
        }
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
@MainActor
public final class RecordingScreenDrawDriver: ScreenDrawDriver {
    public private(set) var isActive = false
    public private(set) var overlayCount = 0
    public private(set) var updateCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: ScreenDrawSnapshot?
    public var simulatedScreenCount = 1

    public var onBeginStroke: (@MainActor (CGPoint) -> Void)?
    public var onContinueStroke: (@MainActor (CGPoint) -> Void)?
    public var onEndStroke: (@MainActor (CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (DrawTool) -> Void)?
    public var onSelectInk: (@MainActor (DrawInk) -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onClear: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: ScreenDrawSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        if snapshot.isActive {
            isActive = true
            overlayCount = simulatedScreenCount
        } else {
            isActive = false
            overlayCount = 0
        }
    }

    public func tearDown() {
        isActive = false
        overlayCount = 0
        tearDownCount += 1
    }
}
