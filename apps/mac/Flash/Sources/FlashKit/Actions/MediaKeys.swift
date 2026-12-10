import AppKit
import CoreGraphics
import Foundation

/// A synthetic media key event (`NX_SUBTYPE_AUX_CONTROL_BUTTONS = 8`), tagged with
/// `OwnEventTag.userData` before posting.
public struct PostedMediaKey: Equatable, Sendable {
    /// `NX_SUBTYPE_AUX_CONTROL_BUTTONS` from `IOKit/hidsystem/IOLLEvent.h`.
    public static let auxControlSubtype: Int16 = 8
    /// `NX_KEYTYPE_PLAY`, `NX_KEYTYPE_NEXT`, `NX_KEYTYPE_PREVIOUS` from `IOKit/hidsystem/ev_keymap.h`.
    public static let playKeyType: Int32 = 16
    public static let nextKeyType: Int32 = 17
    public static let previousKeyType: Int32 = 18
    /// Key-down and key-up state bits packed into `data1`.
    public static let keyDownState: Int32 = 0x0A
    public static let keyUpState: Int32 = 0x0B

    public var keyType: Int32
    public var keyDown: Bool
    public var tap: CGEventTapLocation
    public var userData: Int64

    public init(
        keyType: Int32, keyDown: Bool, tap: CGEventTapLocation, userData: Int64 = OwnEventTag.userData
    ) {
        self.keyType = keyType
        self.keyDown = keyDown
        self.tap = tap
        self.userData = userData
    }

    public var data1: Int {
        let state = keyDown ? Self.keyDownState : Self.keyUpState
        return Int((keyType << 16) | (state << 8))
    }

    /// Builds the down/up pair for one media key press.
    public static func press(
        keyType: Int32, tap: CGEventTapLocation = MediaKeys.postTap, userData: Int64 = OwnEventTag.userData
    ) -> [PostedMediaKey] {
        [
            PostedMediaKey(keyType: keyType, keyDown: true, tap: tap, userData: userData),
            PostedMediaKey(keyType: keyType, keyDown: false, tap: tap, userData: userData),
        ]
    }

    /// Builds the `NSEvent` and tags its underlying `CGEvent` without posting it.
    @MainActor
    public func makeCGEvent() -> CGEvent? {
        let flags = NSEvent.ModifierFlags(rawValue: UInt(keyDown ? 0x0A00 : 0x0B00))
        guard
            let event = NSEvent.otherEvent(
                with: .systemDefined, location: .zero, modifierFlags: flags, timestamp: 0,
                windowNumber: 0, context: nil, subtype: Self.auxControlSubtype, data1: data1, data2: -1),
            let cgEvent = event.cgEvent
        else { return nil }
        cgEvent.setIntegerValueField(.eventSourceUserData, value: userData)
        return cgEvent
    }
}

/// Posts synthetic media key events behind the existing post-event gate.
@MainActor
public final class MediaKeys {
    /// Real media keys enter the window server at the HID tap; `.cgSessionEventTap` is the named
    /// alternative if a player does not hear the HID tap.
    public nonisolated static let postTap: CGEventTapLocation = .cghidEventTap

    private let gate: PostEventGate
    private let poster: EventPoster
    private let log: LogSink

    public init(gate: PostEventGate, poster: EventPoster, log: LogSink) {
        self.gate = gate
        self.poster = poster
        self.log = log
    }

    public func post(commandName: String) -> String? {
        let keyType: Int32
        switch commandName {
        case "play_pause": keyType = PostedMediaKey.playKeyType
        case "next_track": keyType = PostedMediaKey.nextKeyType
        case "previous_track": keyType = PostedMediaKey.previousKeyType
        default: return nil
        }
        guard gate.allow() else { return PostEventGate.missingText }
        for event in PostedMediaKey.press(keyType: keyType, tap: Self.postTap) {
            poster.post(event)
        }
        log.write(.info, "media key posted kind=\(commandName)")
        return nil
    }
}
