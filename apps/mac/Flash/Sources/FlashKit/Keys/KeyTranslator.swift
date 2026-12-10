// The TIS constants are imported as mutable globals, which strict concurrency refuses to read. The
// framework writes them once and never changes them, so this file reads them without the check.
@preconcurrency import Carbon.HIToolbox
import Foundation
import Synchronization

/// One keyboard layout's `uchr` data, copied on the main thread.
public final class KeyboardLayoutBytes: Sendable {
    /// Maximum UTF-16 code units a single `UCKeyTranslate` call reads into its inline buffer.
    public static let maxTranslatedUnits = 4

    public let bytes: Data
    public let keyboardType: UInt32

    public init(bytes: Data, keyboardType: UInt32) {
        self.bytes = bytes
        self.keyboardType = keyboardType
    }

    /// The current keyboard layout, read on main: "If you are a UI application, you must call
    /// TextInputSources API on the main thread."
    @MainActor
    public static func current() -> KeyboardLayoutBytes? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
            let raw = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(raw).takeUnretainedValue() as Data
        return KeyboardLayoutBytes(bytes: data, keyboardType: UInt32(LMGetKbdType()))
    }

    /// Translates `keyCode` through this layout's `uchr` bytes into inline UTF-16 units.
    public func translate(
        keyCode: UInt16, action: UInt16, modifierState: UInt32, options: OptionBits, deadKeys: inout UInt32
    ) -> KeyUnits {
        var length = 0
        var buffer: (UniChar, UniChar, UniChar, UniChar) = (0, 0, 0, 0)
        var units = KeyUnits()
        let status = bytes.withUnsafeBytes { rawBytes -> OSStatus in
            guard let data = rawBytes.baseAddress?.assumingMemoryBound(to: UCKeyboardLayout.self) else {
                return OSStatus(paramErr)
            }
            return withUnsafeMutablePointer(to: &buffer) { pointer in
                pointer.withMemoryRebound(to: UniChar.self, capacity: Self.maxTranslatedUnits) { rebound in
                    let result = UCKeyTranslate(
                        data, keyCode, action, modifierState, keyboardType, options, &deadKeys,
                        Self.maxTranslatedUnits, &length, rebound)
                    if result == noErr, length > 0 {
                        units = KeyUnits(copying: rebound, count: min(length, Self.maxTranslatedUnits))
                    }
                    return result
                }
            }
        }
        guard status == noErr else { return KeyUnits() }
        return units
    }
}

/// The layout the key thread translates with when an event carries no string. Main publishes on every
/// re-read (each app activation too); the key thread loads it with one atomic read and no lock.
/// Published layouts are kept for the life of the process, so a pointer the key thread loaded stays
/// valid; a re-read equal to a kept layout re-uses that one, so memory grows with the distinct layouts
/// used (a few kilobytes each), not with app switches. Unchecked Sendable: `kept` is touched on main
/// only.
public final class LayoutSlot: @unchecked Sendable {
    private let current = Atomic<UInt>(0)
    private var kept: [KeyboardLayoutBytes] = []

    public init() {}

    @MainActor
    var keptCount: Int { kept.count }

    @MainActor
    public func publish(_ layout: KeyboardLayoutBytes?) {
        guard let fresh = layout else { return }
        // A byte compare of a few kilobytes against the few layouts a person uses, on main only.
        let layout: KeyboardLayoutBytes
        if let same = kept.first(where: { $0.keyboardType == fresh.keyboardType && $0.bytes == fresh.bytes }) {
            layout = same
        } else {
            kept.append(fresh)
            layout = fresh
        }
        current.store(UInt(bitPattern: Unmanaged.passUnretained(layout).toOpaque()), ordering: .releasing)
    }

    public func load() -> KeyboardLayoutBytes? {
        let bits = current.load(ordering: .acquiring)
        guard bits != 0, let pointer = UnsafeRawPointer(bitPattern: bits) else { return nil }
        return Unmanaged<KeyboardLayoutBytes>.fromOpaque(pointer).takeUnretainedValue()
    }
}

/// Turns a key code and its flags into the characters the layout types, keeping the dead-key state
/// between keys, for events whose string the system left empty (keys another program posted reach
/// a tap without one). `UCKeyTranslate` works on the copied layout data alone, so it runs on the
/// key thread; only reading the data is main-thread work. Unchecked Sendable: `deadKeys` is touched
/// on the key thread only.
public final class KeyTranslator: @unchecked Sendable {
    private let slot: LayoutSlot
    private var deadKeys: UInt32 = 0

    public init(slot: LayoutSlot) {
        self.slot = slot
    }

    /// The header's "modifierKeyState = ((EventRecord.modifiers) >> 8) & 0xFF".
    static func modifierState(_ flags: CGEventFlags) -> UInt32 {
        var modifiers = 0
        if flags.contains(.maskShift) { modifiers |= shiftKey }
        if flags.contains(.maskAlternate) { modifiers |= optionKey }
        if flags.contains(.maskAlphaShift) { modifiers |= alphaLock }
        return UInt32((modifiers >> 8) & 0xFF)
    }

    /// The characters `keyCode` types under `flags`; empty for a dead key, whose accent arrives with
    /// the next key.
    public func translate(keyCode: UInt16, flags: CGEventFlags) -> KeyUnits {
        guard let layout = slot.load() else { return KeyUnits() }
        return layout.translate(
            keyCode: keyCode, action: UInt16(kUCKeyActionDown), modifierState: Self.modifierState(flags), options: 0,
            deadKeys: &deadKeys)
    }

    /// A word ended: an accent waiting for its letter is dropped.
    public func reset() { deadKeys = 0 }
}
