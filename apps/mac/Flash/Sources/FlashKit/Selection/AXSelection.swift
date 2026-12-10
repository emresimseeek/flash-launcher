@preconcurrency import ApplicationServices
import Carbon.HIToolbox
import FlashCore
import Foundation

/// Outcome of one synchronous off-main AX query on a target app's focused element.
public enum AXSelectionQueryResult: Equatable, Sendable {
    case text(String, editable: Bool?)
    case miss(SelectionMiss)
}

/// Low-level Accessibility selection reader; faked in unit tests so no live IPC runs.
public protocol AXSelectionSource: Sendable {
    func readSelection(pid: pid_t, timeoutSeconds: Float, maxBytes: Int) -> AXSelectionQueryResult
}

/// Production Accessibility selection reader using ApplicationServices `AXUIElement*` APIs.
public final class SystemAXSelectionSource: AXSelectionSource {
    private static let maxUTF8BytesPerUTF16Unit = 3

    public init() {}

    public func readSelection(pid: pid_t, timeoutSeconds: Float, maxBytes: Int) -> AXSelectionQueryResult {
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeoutSeconds)

        var focusedRef: CFTypeRef?
        let focusErr = AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute as CFString, &focusedRef)
        guard focusErr == .success, let focusedRef, CFGetTypeID(focusedRef) == AXUIElementGetTypeID() else {
            return .miss(.unavailable)
        }
        // CoreFoundation type ID verified above.
        let focused = unsafeDowncast(focusedRef, to: AXUIElement.self)
        AXUIElementSetMessagingTimeout(focused, timeoutSeconds)

        // Fetch subrole, multi-range list, and selected range in one IPC round-trip so huge or
        // secure selections are rejected before reading `kAXSelectedTextAttribute`.
        let metaAttrs: CFArray =
            [
                kAXSubroleAttribute as CFString,
                kAXSelectedTextRangesAttribute as CFString,
                kAXSelectedTextRangeAttribute as CFString,
            ] as CFArray
        var metaRef: CFArray?
        if AXUIElementCopyMultipleAttributeValues(focused, metaAttrs, [], &metaRef) == .success,
            let values = metaRef as? [AnyObject],
            values.count == 3
        {
            if let subrole = values[0] as? String, subrole == (kAXSecureTextFieldSubrole as String) {
                return .miss(.secure)
            }
            if let ranges = values[1] as? [Any], ranges.count > 1 {
                return .miss(.multiple)
            }
            let rangeRef: CFTypeRef = values[2]
            if CFGetTypeID(rangeRef) == AXValueGetTypeID() {
                let axValue = unsafeDowncast(rangeRef, to: AXValue.self)
                var cfRange = CFRange(location: 0, length: 0)
                if AXValueGetValue(axValue, .cfRange, &cfRange) {
                    if cfRange.length == 0 {
                        return .miss(.nothingSelected)
                    }
                    // `kAXSelectedTextRangeAttribute` counts UTF-16 code units; since every UTF-16
                    // unit produces at least 1 UTF-8 byte (surrogate pairs are 2 units -> 4 bytes),
                    // length past `maxBytes` guarantees UTF-8 byte length is over the cap.
                    if cfRange.length > maxBytes {
                        return .miss(.tooLong)
                    }
                }
            }
        }

        var textRef: CFTypeRef?
        let textErr = AXUIElementCopyAttributeValue(focused, kAXSelectedTextAttribute as CFString, &textRef)
        guard textErr == .success, let text = textRef as? String else {
            return .miss(.unavailable)
        }
        if text.isEmpty {
            return .miss(.nothingSelected)
        }
        // Every UTF-16 code unit encodes to at most 3 UTF-8 bytes, so only scan UTF-8 when the
        // string is large enough to possibly exceed `maxBytes`.
        if text.utf16.count &* Self.maxUTF8BytesPerUTF16Unit > maxBytes, text.utf8.count > maxBytes {
            return .miss(.tooLong)
        }

        var settable: DarwinBoolean = false
        let editErr = AXUIElementIsAttributeSettable(focused, kAXValueAttribute as CFString, &settable)
        let editable: Bool? = editErr == .success ? settable.boolValue : nil
        var contiguous = text
        contiguous.makeContiguousUTF8()
        return .text(contiguous, editable: editable)
    }
}

/// Reads the focused element's selected text via Accessibility on a dedicated serial queue.
@MainActor
public final class AXSelectionReader {
    /// Per-call IPC timeout on the target app and focused element so a hung app cannot stall the
    /// hotkey.
    public static let axMessagingTimeout: Float = 0.1

    private let source: AXSelectionSource
    private let ownPid: () -> pid_t
    private let isTrusted: () -> Bool
    private let isSecureInput: () -> Bool
    private let queue: DispatchQueue

    public init(
        source: AXSelectionSource = SystemAXSelectionSource(),
        ownPid: @escaping () -> pid_t = { ProcessInfo.processInfo.processIdentifier },
        isTrusted: @escaping () -> Bool = { AXIsProcessTrusted() },
        isSecureInput: @escaping () -> Bool = { IsSecureEventInputEnabled() },
        queue: DispatchQueue = DispatchQueue(label: "flash.selection", qos: .userInteractive)
    ) {
        self.source = source
        self.ownPid = ownPid
        self.isTrusted = isTrusted
        self.isSecureInput = isSecureInput
        self.queue = queue
    }

    public func read(front: FrontApp, done: @escaping @MainActor (SelectionRead) -> Void) {
        if front.pid == ownPid() {
            done(.miss(.ownApp))
            return
        }
        guard isTrusted() else {
            done(.miss(.noAccess))
            return
        }
        if isSecureInput() {
            done(.miss(.secure))
            return
        }
        let pid = front.pid
        let source = self.source
        let timeout = Self.axMessagingTimeout
        let maxBytes = CoreLimits.textInputMaxBytes
        queue.async {
            let queryResult = source.readSelection(pid: pid, timeoutSeconds: timeout, maxBytes: maxBytes)
            let read: SelectionRead =
                switch queryResult {
                case .text(let text, let editable):
                    .text(text, route: .ax, editable: editable)
                case .miss(let miss):
                    .miss(miss)
                }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    done(read)
                }
            }
        }
    }
}
