import AppKit
import CoreGraphics
import Foundation

/// Full-screen borderless `.screenSaver`-level `NSPanel` hosting `QuickCaptureOverlayView`.
/// Handles all QuickCapture keyboard shortcuts (`Esc`, `Enter`, `⌘C`, `⌘S`, `⌘P`, `⌘O`, `⌘Z`, `⌘⇧Z`,
/// `1..7`, `A`, `[`, `]`, and arrow-key selection nudge).
@MainActor
public final class QuickCaptureOverlayPanel: NSPanel {
    public let canvasView: QuickCaptureOverlayView
    private let ordersOnScreen: Bool
    public private(set) var isShown = false

    public var onSelectFullScreen: (@MainActor () -> Void)?
    public var onNudgeSelection: (@MainActor (CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (QuickCaptureTool) -> Void)?
    public var onCycleInk: (@MainActor () -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onRedo: (@MainActor () -> Void)?
    public var onAction: (@MainActor (QuickCaptureActionButton) -> Void)?

    public init(contentRect: NSRect, frozenImage: CGImage?, snapshot: QuickCaptureSnapshot, ordersOnScreen: Bool = true)
    {
        self.ordersOnScreen = ordersOnScreen
        self.canvasView = QuickCaptureOverlayView(
            frame: NSRect(origin: .zero, size: contentRect.size),
            frozenImage: frozenImage,
            snapshot: snapshot
        )
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .screenSaver
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = QuickCaptureMetrics.overlayClearBackground
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.quickcapture.overlay")
        setAccessibilityLabel("Flash Screenshot & Annotation Overlay")
        contentView = canvasView
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public override func cancelOperation(_ sender: Any?) {
        if canvasView.isEditingInlineText {
            canvasView.cancelInlineText()
        } else {
            onAction?(.close)
        }
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if !canvasView.isEditingInlineText,
            event.modifierFlags.contains(.command),
            handleShortcut(event: event)
        {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func keyDown(with event: NSEvent) {
        if handleShortcut(event: event) {
            return
        }
        super.keyDown(with: event)
    }

    @discardableResult
    public func handleShortcut(event: NSEvent) -> Bool {
        if canvasView.isEditingInlineText {
            return false
        }
        if event.keyCode == QuickCaptureMetrics.escKeyCode {
            onAction?(.close)
            return true
        }
        if event.keyCode == QuickCaptureMetrics.returnKeyCode || event.keyCode == QuickCaptureMetrics.enterKeyCode {
            onAction?(.copy)
            return true
        }

        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""

        // Arrow key selection nudge (1pt, or 10pt with Shift).
        if !flags.contains(.command), !flags.contains(.control), !flags.contains(.option) {
            let step = flags.contains(.shift) ? QuickCaptureMetrics.nudgeLargePt : QuickCaptureMetrics.nudgeSmallPt
            switch event.keyCode {
            case QuickCaptureMetrics.leftArrowKeyCode:
                onNudgeSelection?(CGPoint(x: -step, y: 0))
                return true
            case QuickCaptureMetrics.rightArrowKeyCode:
                onNudgeSelection?(CGPoint(x: step, y: 0))
                return true
            case QuickCaptureMetrics.upArrowKeyCode:
                onNudgeSelection?(CGPoint(x: 0, y: step))
                return true
            case QuickCaptureMetrics.downArrowKeyCode:
                onNudgeSelection?(CGPoint(x: 0, y: -step))
                return true
            default:
                break
            }
        }

        if flags.contains(.command) {
            switch chars {
            case "c":
                onAction?(.copy)
                return true
            case "s":
                onAction?(.save)
                return true
            case "p":
                onAction?(.pin)
                return true
            case "o":
                onAction?(.ocr)
                return true
            case "a":
                onSelectFullScreen?()
                return true
            case "z":
                if flags.contains(.shift) {
                    onRedo?()
                } else {
                    onUndo?()
                }
                return true
            default:
                return false
            }
        }

        if !flags.contains(.control), !flags.contains(.option) {
            switch chars {
            case "1", "p":
                onSelectTool?(.pen)
                return true
            case "2", "l":
                onSelectTool?(.line)
                return true
            case "3":
                onSelectTool?(.arrow)
                return true
            case "4", "r":
                onSelectTool?(.rectangle)
                return true
            case "5", "h":
                onSelectTool?(.marker)
                return true
            case "6", "t":
                onSelectTool?(.text)
                return true
            case "7", "b":
                onSelectTool?(.blur)
                return true
            case "a":
                onSelectFullScreen?()
                return true
            case "v":
                onSelectTool?(.select)
                return true
            case "c":
                onCycleInk?()
                return true
            case "[":
                onAdjustThickness?(-QuickCaptureMetrics.thicknessStep)
                return true
            case "]":
                onAdjustThickness?(QuickCaptureMetrics.thicknessStep)
                return true
            default:
                return false
            }
        }
        return false
    }

    public func present(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        canvasView.update(frozenImage: frozenImage, snapshot: snapshot)
        if !isShown {
            isShown = true
            if ordersOnScreen {
                makeKeyAndOrderFront(nil)
                makeFirstResponder(canvasView)
                NSCursor.crosshair.set()
            }
        }
    }

    public func refresh(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        canvasView.update(frozenImage: frozenImage, snapshot: snapshot)
    }

    public func tearDown() {
        isShown = false
        canvasView.cancelInlineText()
        onSelectFullScreen = nil
        onNudgeSelection = nil
        onSelectTool = nil
        onCycleInk = nil
        onAdjustThickness = nil
        onUndo = nil
        onRedo = nil
        onAction = nil
        orderOut(nil)
        close()
    }
}
