import AppKit

/// The settings and release-notes windows: Flash has no main menu, so the window answers its own
/// ⌘W, Esc, and edit keys, including when presented borderless without `.closable`.
@MainActor
public final class HostedWindow: NSWindow {
    /// Optional handler invoked on Esc (`cancelOperation`). Return `true` to consume Esc without
    /// closing the window (for example, while cancelling a shortcut recording).
    public var onCancel: (@MainActor () -> Bool)?

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { true }

    /// Borderless windows do not carry `.closable`, which makes `NSWindow.performClose(_:)` beep
    /// and refuse to close; close them directly so Done, Esc, and ⌘W always work.
    public override func performClose(_ sender: Any?) {
        if styleMask.contains(.closable) {
            super.performClose(sender)
        } else {
            close()
        }
    }

    public override func cancelOperation(_ sender: Any?) {
        if attachedSheet != nil {
            super.cancelOperation(sender)
            return
        }
        if onCancel?() == true {
            return
        }
        close()
    }

    /// Called when ⌘W closes it.
    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard
            let command = PanelCommand.forKey(
                characters: event.charactersIgnoringModifiers, modifiers: event.modifierFlags)
        else { return super.performKeyEquivalent(with: event) }
        return perform(command)
    }

    /// Runs `command` as the window's key equivalents do.
    @discardableResult
    public func perform(_ command: PanelCommand) -> Bool {
        switch command {
        case .hide:
            performClose(nil)
            return true
        case .ignore:
            return true
        case .cut, .copy, .paste, .selectAll, .undo, .redo:
            guard let selector = command.selector else { return false }
            if let responder = firstResponder, responder.tryToPerform(selector, with: self) {
                return true
            }
            return tryToPerform(selector, with: self)
        default:
            return false
        }
    }
}
