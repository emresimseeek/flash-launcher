@preconcurrency import ApplicationServices
import Foundation

/// What the front app's Accessibility tree said about the field that takes the next key (never logged).
public enum KeyVisualizerFocusReading: Equatable, Sendable {
    /// Every read answered; a nil title means the focused window has none or there is no window.
    case readable(isSecureField: Bool, windowTitle: String?)
    /// A read failed or timed out, so the field may be a password field nobody could see.
    case unreadable
}

/// Asks the front app which field has focus, off the main thread; faked in tests so no live IPC runs.
@MainActor
public protocol KeyVisualizerFocusReader: AnyObject {
    /// Calls `done` exactly once, on the main actor.
    func read(pid: pid_t, done: @escaping @MainActor (KeyVisualizerFocusReading) -> Void)
}

/// Reads the focused element and focused window through Accessibility on its own serial queue, because a
/// stuck app can hold an AX call until its messaging timeout and the main thread must never wait on it.
@MainActor
public final class SystemKeyVisualizerFocusReader: KeyVisualizerFocusReader {
    private let queue = DispatchQueue(label: "flash.keyvisualizer.focus", qos: .userInteractive)

    public init() {}

    public func read(pid: pid_t, done: @escaping @MainActor (KeyVisualizerFocusReading) -> Void) {
        let timeout = AXSelectionReader.axMessagingTimeout
        queue.async {
            let reading = KeyVisualizerFocusProbe.read(pid: pid, timeoutSeconds: timeout)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    done(reading)
                }
            }
        }
    }
}

/// The blocking Accessibility calls behind `SystemKeyVisualizerFocusReader`; call only off the main thread.
enum KeyVisualizerFocusProbe {
    static func read(pid: pid_t, timeoutSeconds: Float) -> KeyVisualizerFocusReading {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeoutSeconds)
        guard let isSecureField = readIsSecureField(app: app, timeoutSeconds: timeoutSeconds) else {
            return .unreadable
        }
        if isSecureField {
            // The shield is up whatever the title says, so the window is not worth another round trip.
            return .readable(isSecureField: true, windowTitle: nil)
        }

        var windowRef: CFTypeRef?
        switch AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &windowRef) {
        case .success:
            break
        case .noValue, .attributeUnsupported:
            return .readable(isSecureField: false, windowTitle: nil)
        default:
            return .unreadable
        }
        guard let windowRef, CFGetTypeID(windowRef) == AXUIElementGetTypeID() else {
            return .unreadable
        }
        // CoreFoundation type ID verified above.
        let window = unsafeDowncast(windowRef, to: AXUIElement.self)
        AXUIElementSetMessagingTimeout(window, timeoutSeconds)
        var titleRef: CFTypeRef?
        switch AXUIElementCopyAttributeValue(window, kAXTitleAttribute as CFString, &titleRef) {
        case .success:
            return .readable(isSecureField: false, windowTitle: titleRef as? String)
        case .noValue, .attributeUnsupported:
            return .readable(isSecureField: false, windowTitle: nil)
        default:
            return .unreadable
        }
    }

    /// nil when the focused element could not be read. No focused element at all means no field can take
    /// a password; an app that does not answer the question at all stays unknown.
    private static func readIsSecureField(app: AXUIElement, timeoutSeconds: Float) -> Bool? {
        var focusedRef: CFTypeRef?
        switch AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute as CFString, &focusedRef) {
        case .success:
            break
        case .noValue:
            return false
        default:
            return nil
        }
        guard let focusedRef, CFGetTypeID(focusedRef) == AXUIElementGetTypeID() else {
            return nil
        }
        // CoreFoundation type ID verified above.
        let focused = unsafeDowncast(focusedRef, to: AXUIElement.self)
        AXUIElementSetMessagingTimeout(focused, timeoutSeconds)
        var subroleRef: CFTypeRef?
        switch AXUIElementCopyAttributeValue(focused, kAXSubroleAttribute as CFString, &subroleRef) {
        case .success:
            return (subroleRef as? String) == (kAXSecureTextFieldSubrole as String)
        case .noValue, .attributeUnsupported:
            // Every secure text field carries its subrole, so an element without one is not a password field.
            return false
        default:
            return nil
        }
    }
}
