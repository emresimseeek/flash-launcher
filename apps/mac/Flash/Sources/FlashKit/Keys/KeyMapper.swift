import Carbon.HIToolbox
import CoreGraphics
import FlashCore

/// What kind of event the observer saw.
public enum ObservedKind: UInt8, Sendable {
    case keyDown
    case mouseDown
    /// The system turned the tap off because a callback took too long.
    case tapDisabledByTimeout
    /// The user (or the system for them) turned event taps off.
    case tapDisabledByUserInput
}

/// The UTF-16 string of one key, held inline: the key path allocates nothing.
public struct KeyUnits: Sendable, Equatable {
    public static let capacity = 8
    public private(set) var count = 0
    private var storage: (UInt16, UInt16, UInt16, UInt16, UInt16, UInt16, UInt16, UInt16) = (0, 0, 0, 0, 0, 0, 0, 0)

    public init() {}

    public init(_ units: some Sequence<UInt16>) {
        for unit in units where count < Self.capacity {
            append(unit)
        }
    }

    public init(copying pointer: UnsafePointer<UInt16>, count rawCount: Int) {
        let filled = min(max(0, rawCount), Self.capacity)
        for index in 0..<filled {
            append(pointer[index])
        }
    }

    public mutating func append(_ unit: UInt16) {
        guard count < Self.capacity else { return }
        withUnsafeMutableBytes(of: &storage) { $0.storeBytes(of: unit, toByteOffset: count * 2, as: UInt16.self) }
        count += 1
    }

    public subscript(index: Int) -> UInt16 {
        withUnsafeBytes(of: storage) { $0.load(fromByteOffset: index * 2, as: UInt16.self) }
    }

    public static func == (lhs: KeyUnits, rhs: KeyUnits) -> Bool {
        lhs.count == rhs.count && (0..<lhs.count).allSatisfy { lhs[$0] == rhs[$0] }
    }
}

/// One event as the mapper reads it. It holds the one key's string and nothing more, and is never
/// logged.
public struct ObservedEvent: Sendable, Equatable {
    public var kind: ObservedKind
    public var keyCode: UInt16
    public var flags: CGEventFlags
    public var units: KeyUnits
    public var sourcePID: Int64
    public var userData: Int64
    public var autorepeat: Bool

    public init(
        kind: ObservedKind, keyCode: UInt16 = 0, flags: CGEventFlags = [], units: KeyUnits = KeyUnits(),
        sourcePID: Int64 = 0, userData: Int64 = 0, autorepeat: Bool = false
    ) {
        self.kind = kind
        self.keyCode = keyCode
        self.flags = flags
        self.units = units
        self.sourcePID = sourcePID
        self.userData = userData
        self.autorepeat = autorepeat
    }

    /// Reads a tap's event: the key code, flags, string (`CGEventKeyboardGetUnicodeString`), the
    /// source pid (field 41) and user data (field 42).
    public init(kind: ObservedKind, event: CGEvent) {
        var units = KeyUnits()
        if kind == .keyDown {
            var length = 0
            var buffer: (UInt16, UInt16, UInt16, UInt16, UInt16, UInt16, UInt16, UInt16) = (0, 0, 0, 0, 0, 0, 0, 0)
            withUnsafeMutablePointer(to: &buffer) { pointer in
                pointer.withMemoryRebound(to: UniChar.self, capacity: KeyUnits.capacity) { rebound in
                    event.keyboardGetUnicodeString(
                        maxStringLength: KeyUnits.capacity, actualStringLength: &length, unicodeString: rebound)
                    units = KeyUnits(copying: rebound, count: length)
                }
            }
        }
        self.init(
            kind: kind, keyCode: UInt16(truncatingIfNeeded: event.getIntegerValueField(.keyboardEventKeycode)),
            flags: event.flags, units: units, sourcePID: event.getIntegerValueField(.eventSourceUnixProcessID),
            userData: event.getIntegerValueField(.eventSourceUserData),
            autorepeat: event.getIntegerValueField(.keyboardEventAutorepeat) != 0)
    }
}

/// The main-thread facts the mapper applies to every key.
public struct MapperState: Sendable, Equatable {
    public var isInputMethodActive: Bool
    public var isFlashWindowKey: Bool
    public var isUnlockFieldFocused: Bool

    public init(
        isInputMethodActive: Bool = false, isFlashWindowKey: Bool = false, isUnlockFieldFocused: Bool = false
    ) {
        self.isInputMethodActive = isInputMethodActive
        self.isFlashWindowKey = isFlashWindowKey
        self.isUnlockFieldFocused = isUnlockFieldFocused
    }
}

/// Turns one OS event into the keys the core hears. Pure, so every row of the table is tested
/// without a tap or a permission.
public enum KeyMapper {
    /// Keys that move the caret or leave the text: each ends the word.
    static let wordEnders: Set<UInt16> = [
        UInt16(kVK_Tab), UInt16(kVK_Escape), UInt16(kVK_LeftArrow), UInt16(kVK_RightArrow), UInt16(kVK_DownArrow),
        UInt16(kVK_UpArrow), UInt16(kVK_Home), UInt16(kVK_End), UInt16(kVK_PageUp), UInt16(kVK_PageDown),
        UInt16(kVK_ForwardDelete), UInt16(kVK_Help), UInt16(kVK_F1), UInt16(kVK_F2), UInt16(kVK_F3), UInt16(kVK_F4),
        UInt16(kVK_F5), UInt16(kVK_F6), UInt16(kVK_F7), UInt16(kVK_F8), UInt16(kVK_F9), UInt16(kVK_F10),
        UInt16(kVK_F11), UInt16(kVK_F12), UInt16(kVK_F13), UInt16(kVK_F14), UInt16(kVK_F15), UInt16(kVK_F16),
        UInt16(kVK_F17), UInt16(kVK_F18), UInt16(kVK_F19), UInt16(kVK_F20),
    ]

    /// True when the event ends the word before any text is read (an input method, a key Flash
    /// window, or a Command/Control chord).
    public static func endsWordBeforeText(event: ObservedEvent, state: MapperState) -> Bool {
        state.isInputMethodActive || state.isFlashWindowKey || state.isUnlockFieldFocused
            || !event.flags.intersection([.maskCommand, .maskControl]).isEmpty
    }

    /// Calls `emit` for each key `event` stands for, in order; a dead key's empty string calls it
    /// zero times, so the composed letter of the next key arrives whole.
    public static func map(_ event: ObservedEvent, state: MapperState, _ emit: (KeyEvent) -> Void) {
        switch event.kind {
        case .mouseDown:
            emit(.other)
            return
        case .tapDisabledByTimeout, .tapDisabledByUserInput:
            return
        case .keyDown:
            break
        }
        // Marked text of an input method never matches a keyword, and nothing expands inside Flash.
        if endsWordBeforeText(event: event, state: state) {
            emit(.other)
            return
        }
        switch event.keyCode {
        case UInt16(kVK_Delete):
            // Option+Delete removes a whole word in most apps, so the core's count would be wrong.
            emit(event.flags.contains(.maskAlternate) ? .other : .backspace)
            return
        case UInt16(kVK_Return), UInt16(kVK_ANSI_KeypadEnter):
            emit(.enter)
            return
        case let code where wordEnders.contains(code):
            emit(.other)
            return
        default:
            break
        }
        guard event.units.count > 0 else { return }
        // Scalars are checked first: a control scalar or a lone surrogate anywhere makes the whole
        // key one OTHER, and nothing is sent before that is known.
        var valid = true
        forEachScalar(event.units) { scalar in
            if scalar == nil || scalar.map({ $0.value < 0x20 || $0.value == 0x7F }) == true {
                valid = false
            }
        }
        guard valid else {
            emit(.other)
            return
        }
        forEachScalar(event.units) { scalar in
            if let scalar { emit(.character(scalar)) }
        }
    }

    /// Joins surrogate pairs; nil for a lone surrogate, which no `Unicode.Scalar` can hold.
    static func forEachScalar(_ units: KeyUnits, _ body: (Unicode.Scalar?) -> Void) {
        var index = 0
        while index < units.count {
            let unit = units[index]
            if UTF16.isLeadSurrogate(unit), index + 1 < units.count, UTF16.isTrailSurrogate(units[index + 1]) {
                var pair = UnitPair(first: unit, second: units[index + 1])
                var decoder = UTF16()
                if case .scalarValue(let scalar) = decoder.decode(&pair) {
                    body(scalar)
                } else {
                    body(nil)
                }
                index += 2
            } else if UTF16.isLeadSurrogate(unit) || UTF16.isTrailSurrogate(unit) {
                body(nil)
                index += 1
            } else {
                body(Unicode.Scalar(unit))
                index += 1
            }
        }
    }
}

/// Two UTF-16 units as an iterator for the standard decoder, without an array to allocate.
struct UnitPair: IteratorProtocol {
    var first: UInt16?
    var second: UInt16?

    mutating func next() -> UInt16? {
        if let unit = first {
            first = nil
            return unit
        }
        defer { second = nil }
        return second
    }
}
