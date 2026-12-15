import AppKit
import Carbon.HIToolbox
import FlashCore
import Quartz

/// Shared borderless, non-activating floating panel configuration for the launcher and action list.
@MainActor
open class FloatingPanel: NSPanel {
    public init(contentRect: NSRect, defer flag: Bool, accessibilityIdentifier: String) {
        super.init(
            contentRect: contentRect, styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: flag)
        isFloatingPanel = true
        appearance = FlashThemeStore.shared.preferredNSAppearance
        level = .floating
        // Panels hide on deactivate by default, but Flash is never the active app in mode A.
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        // An order-in animation would delay the first visible frame (the shortcut budget).
        animationBehavior = .none
        setAccessibilityIdentifier(accessibilityIdentifier)
    }

    // A borderless window "can't become key ... unless the value of canBecomeKey is true".
    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    // Fields of the panel edit through the window's one field editor, so the caret stays crisp
    // and monochrome in Space Black.
    public override func fieldEditor(_ createFlag: Bool, for object: Any?) -> NSText? {
        let editor = super.fieldEditor(createFlag, for: object)
        if let textView = editor as? NSTextView, textView.insertionPointColor !== FlashColor.textPrimary {
            textView.insertionPointColor = FlashColor.textPrimary
        }
        return editor
    }
}

/// The launcher window: a borderless, non-activating floating panel, created once at launch and
/// kept hidden, so showing it never creates anything.
@MainActor
public final class LauncherPanel: FloatingPanel {
    /// Cmd+W / Cmd+H.
    public var onHideCommand: (() -> Void)?
    /// Every command that is not an edit command: the controller runs it.
    public var onCommand: (@MainActor (PanelCommand) -> Void)?
    /// Runs a shortcut from the selected row's action list; returns false to leave the key to the field.
    public var onRowShortcut: (@MainActor (Shortcut) -> Bool)?
    /// Whether ⌘P opens the clipboard kind filter menu (true in the clipboard scope only).
    public var canOpenKindFilter: (@MainActor () -> Bool)?
    /// The preview's controller while the launcher is shown; nil while it is hidden.
    public var previewController: (@MainActor () -> QuickLookController?)?
    /// True when `[launcher] navigation_keys = "vim"`, enabling ⌃J / ⌃K selection moves.
    public var vimNavigationKeys = false
    /// Intercepts Flash-owned key events before a hosted web view or page script can swallow them.
    public var onWebPanelEvent: (@MainActor (NSEvent) -> Bool)?
    /// Observes modifier flag transitions (`⌥⌘`) for opt-in Root Search widget shortcut badges.
    public var onModifierFlagsChanged: (@MainActor (NSEvent.ModifierFlags) -> Void)?
    /// Handles Escape (`cancelOperation(_:)`) bubbling from hosted SwiftUI pages/forms.
    public var onCancelOperation: (@MainActor () -> Bool)?

    // The preview looks for its controller only when the key or main window changes, so the answer
    // never depends on the selection: whenever the launcher is shown it controls the preview.
    // The preview calls these on the main thread, as AppKit calls every responder.
    public override nonisolated func acceptsPreviewPanelControl(_ panel: QLPreviewPanel!) -> Bool {
        MainActor.assumeIsolated { previewController?() != nil }
    }

    public override nonisolated func beginPreviewPanelControl(_ panel: QLPreviewPanel!) {
        guard let panel else { return }
        MainActor.assumeIsolated { previewController?()?.begin(panel) }
    }

    public override nonisolated func endPreviewPanelControl(_ panel: QLPreviewPanel!) {
        guard let panel else { return }
        MainActor.assumeIsolated { previewController?()?.end(panel) }
    }
    /// One undo manager for the field, cleared on every hide.
    public let fieldUndoManager = UndoManager()

    public init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.searchRowHeight),
            defer: false, accessibilityIdentifier: "flash.panel")
    }

    public override func sendEvent(_ event: NSEvent) {
        if event.type == .flagsChanged {
            onModifierFlagsChanged?(event.modifierFlags)
        }
        if event.type == .keyDown, onWebPanelEvent?(event) == true {
            return
        }
        super.sendEvent(event)
    }

    public override func cancelOperation(_ sender: Any?) {
        if onCancelOperation?() == true {
            return
        }
        super.cancelOperation(sender)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard
            let command = PanelCommand.forKey(
                characters: event.charactersIgnoringModifiers, modifiers: event.modifierFlags, keyCode: event.keyCode,
                vimKeys: vimNavigationKeys)
        else { return super.performKeyEquivalent(with: event) }
        return perform(command)
    }

    /// Runs `command`. Edit commands walk the responder chain from the first responder (the field
    /// editor) up to this window and its delegate, the same chain `sendAction(_:to: nil, from:)`
    /// walks for the key window, but without depending on the panel being key.
    @discardableResult
    public func perform(_ command: PanelCommand) -> Bool {
        switch command {
        case .hide:
            onHideCommand?()
            return true
        case .ignore:
            return true
        case .actions, .settings, .alternate, .openRow, .sectionUp, .sectionDown, .selectNext, .selectPrevious:
            onCommand?(command)
            return true
        case .kindFilter:
            guard canOpenKindFilter?() == true else { return false }
            onCommand?(command)
            return true
        case .rowShortcut(let shortcut):
            return onRowShortcut?(shortcut) ?? false
        default:
            guard let selector = command.selector else { return false }
            if let responder = firstResponder, responder.tryToPerform(selector, with: self) {
                return true
            }
            return tryToPerform(selector, with: self)
        }
    }
}

/// A top-down container, so the layout reads like the component sheet.
@MainActor
final class FlippedView: NSView {
    override var isFlipped: Bool { true }
}

/// A keycap: the key's monospaced glyph centred on a subtle or elevated obsidian/cream pill.
@MainActor
public final class KeycapView: NSView {
    let label = NSTextField(labelWithString: "")
    private var cachedFittingWidth: CGFloat?
    public var isElevated: Bool {
        didSet {
            guard isElevated != oldValue else { return }
            label.textColor = isElevated ? FlashColor.textSecondary : FlashColor.restingKeycapText
            needsDisplay = true
        }
    }

    public init(_ glyph: String, elevated: Bool = true) {
        self.isElevated = elevated
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        label.font = FlashFont.keycap
        label.textColor = elevated ? FlashColor.textSecondary : FlashColor.restingKeycapText
        label.alignment = .center
        label.stringValue = glyph
        addSubview(label)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public var glyph: String {
        get { label.stringValue }
        set {
            guard newValue != label.stringValue else { return }
            label.stringValue = newValue
            cachedFittingWidth = nil
            needsLayout = true
        }
    }

    public override var isFlipped: Bool { true }
    public override var wantsUpdateLayer: Bool { true }

    public override func updateLayer() {
        guard let layer else { return }
        layer.backgroundColor = FlashColor.keycapBackground(elevated: isElevated, for: self)
        layer.borderColor = FlashColor.keycapBorder(elevated: isElevated, for: self)
        layer.borderWidth = PanelMetrics.dividerWidth
        layer.cornerRadius = CGFloat(FlashTokens.Radius.keycap)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    /// At least the minimum width, else the glyph and the padding on both sides. The label spans
    /// the whole keycap, so its own text padding fits inside that padding.
    public var fittingWidth: CGFloat {
        if let cachedFittingWidth { return cachedFittingWidth }
        let width = max(
            CGFloat(FlashTokens.Launcher.keycapMinWidth),
            label.attributedStringValue.size().width.rounded(.up) + 2 * CGFloat(FlashTokens.Space.xs))
        cachedFittingWidth = width
        return width
    }

    public override func layout() {
        super.layout()
        let line = FlashFont.lineHeight(FlashFont.keycap)
        label.frame = NSRect(x: 0, y: RowLayout.centred(line, in: bounds.height), width: bounds.width, height: line)
    }
}

/// A footer button inside the floating Action Capsule: pill-shaped, clear at rest, subtle fill on
/// hover/press or while its popover is active.
@MainActor
final class FooterButton: NSView {
    var onClick: (@MainActor () -> Void)?
    /// Hovered, pressed or active: the labels take the highlighted roles.
    var onHighlight: (@MainActor (Bool) -> Void)?
    private(set) var isHovered = false
    private(set) var isPressed = false
    var isActive = false {
        didSet {
            guard isActive != oldValue else { return }
            resolveColors()
            onHighlight?(isHovered || isPressed || isActive)
        }
    }

    override var isFlipped: Bool { true }

    init(identifier: String, label: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = PanelMetrics.footerButtonHeight / 2
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier(identifier)
        setAccessibilityLabel(label)
        addTrackingArea(
            NSTrackingArea(
                rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self,
                userInfo: nil))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    // The labels inside are display only: the whole button takes the pointer.
    override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isHidden, frame.contains(point) else { return nil }
        return self
    }

    override func mouseEntered(with event: NSEvent) { setState(hovered: true, pressed: isPressed) }
    override func mouseExited(with event: NSEvent) { setState(hovered: false, pressed: false) }

    override func mouseDown(with event: NSEvent) {
        setState(hovered: isHovered, pressed: true)
    }

    override func mouseUp(with event: NSEvent) {
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        setState(hovered: inside, pressed: false)
        if inside { onClick?() }
    }

    override func accessibilityPerformPress() -> Bool {
        onClick?()
        return true
    }

    /// The pointer state; the tests set it the way the tracking area and the clicks do.
    func setState(hovered: Bool, pressed: Bool) {
        isHovered = hovered
        isPressed = pressed
        resolveColors()
        onHighlight?(hovered || pressed || isActive)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    func resolveColors() {
        if isPressed {
            layer?.backgroundColor = FlashColor.cgColor(FlashColor.fillSelected, for: self)
        } else if isActive {
            layer?.backgroundColor = FlashColor.actionsActivePillBackground(for: self)
        } else if isHovered {
            layer?.backgroundColor = FlashColor.cgColor(FlashColor.fillHover, for: self)
        } else {
            layer?.backgroundColor = nil
        }
    }
}
