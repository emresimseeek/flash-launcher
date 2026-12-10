// The TIS constants are imported as mutable globals, which strict concurrency refuses to read. The
// framework writes them once and never changes them, so this file reads them without the check.
@preconcurrency import Carbon.HIToolbox
import Foundation

/// Whether the current input source is a plain keyboard layout. Anything else (Japanese, Chinese or
/// Korean input modes, the character palette) composes marked text that never matches a keyword.
/// "TextInputSources API is not thread safe. If you are a UI application, you must call
/// TextInputSources API on the main thread", so it is read on main only.
@MainActor
public func currentInputIsKeyboardLayout() -> Bool {
    guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue(),
        let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceType)
    else { return true }
    let type = Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue()
    return CFEqual(type, kTISTypeKeyboardLayout)
}

/// Follows the selected input source. The change notice is a distributed notification, and
/// "NSApplication automatically suspends distributed notification delivery when the application is
/// not active", which Flash almost never is, so it asks for immediate delivery; it also reads again
/// on every app activation as a second line.
@MainActor
public final class InputSourceState: NSObject {
    private let lane: KeyLane
    private let read: @MainActor () -> Bool
    private let readLayout: @MainActor () -> KeyboardLayoutBytes?
    private let center: DistributedNotificationCenter?
    /// Called after each re-read with whether an input method is active.
    public var onChange: (@MainActor (Bool) -> Void)?
    /// Called after each change notice was applied (the layout the key thread translates with is new).
    public var onSourceChanged: (@MainActor () -> Void)?

    public init(
        lane: KeyLane, read: @escaping @MainActor () -> Bool = currentInputIsKeyboardLayout,
        readLayout: @escaping @MainActor () -> KeyboardLayoutBytes? = KeyboardLayoutBytes.current,
        center: DistributedNotificationCenter? = .default()
    ) {
        self.lane = lane
        self.read = read
        self.readLayout = readLayout
        self.center = center
        super.init()
        reread(notify: false)
        center?.addObserver(
            self, selector: #selector(sourceChanged(_:)),
            name: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String), object: nil,
            suspensionBehavior: .deliverImmediately)
    }

    public func stop() {
        center?.removeObserver(self)
    }

    @objc private func sourceChanged(_ notification: Notification) {
        MainActor.assumeIsolated {
            reread(notify: true)
            onSourceChanged?()
        }
    }

    /// Reads the type again; a change ends the current word.
    public func reread(notify: Bool = true) {
        let method = !read()
        lane.layout.publish(readLayout())
        let was = lane.isInputMethodActive.exchange(method, ordering: .relaxed)
        if notify {
            lane.bumpOther()
        }
        if was != method { onChange?(method) }
    }
}
