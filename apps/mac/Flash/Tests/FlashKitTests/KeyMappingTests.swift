import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// A key down as a tap would see it, built from a real `CGEvent`.
func keyEvent(
    _ code: Int, _ text: String? = nil, flags: CGEventFlags = [], units: [UInt16]? = nil, autorepeat: Bool = false
) -> ObservedEvent {
    let event = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(code), keyDown: true)
    let chars = units ?? text.map { Array($0.utf16) } ?? []
    chars.withUnsafeBufferPointer {
        event?.keyboardSetUnicodeString(stringLength: $0.count, unicodeString: $0.baseAddress)
    }
    event?.flags = flags
    if autorepeat { event?.setIntegerValueField(.keyboardEventAutorepeat, value: 1) }
    // An event made in this process carries this pid, which the own-event filter drops; a typed key
    // comes from elsewhere.
    event?.setIntegerValueField(.eventSourceUnixProcessID, value: 0)
    guard let event else { return ObservedEvent(kind: .keyDown, keyCode: UInt16(code)) }
    return ObservedEvent(kind: .keyDown, event: event)
}

func mapped(_ event: ObservedEvent, _ state: MapperState = MapperState()) -> [String] {
    var out: [String] = []
    KeyMapper.map(event, state: state) { key in
        switch key {
        case .character(let scalar): out.append(String(scalar))
        case .backspace: out.append("⌫")
        case .enter: out.append("⏎")
        case .other: out.append("OTHER")
        }
    }
    return out
}

@Suite struct KeyMappingTests {
    @Test func keyMappingTable() {
        #expect(mapped(keyEvent(kVK_ANSI_C, "c", flags: .maskCommand)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_C, "c", flags: .maskControl)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_Delete)) == ["⌫"])
        #expect(mapped(keyEvent(kVK_Delete, flags: .maskAlternate)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_Return, "\r")) == ["⏎"])
        #expect(mapped(keyEvent(kVK_ANSI_KeypadEnter, "\u{3}")) == ["⏎"])
        for code in [
            kVK_Tab, kVK_Escape, kVK_LeftArrow, kVK_RightArrow, kVK_UpArrow, kVK_DownArrow, kVK_Home, kVK_End,
            kVK_PageUp, kVK_PageDown, kVK_ForwardDelete, kVK_Help, kVK_F1, kVK_F12, kVK_F20,
        ] {
            #expect(mapped(keyEvent(code, "x")) == ["OTHER"], "key code \(code)")
        }
        #expect(mapped(keyEvent(kVK_ANSI_A, "a")) == ["a"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "ab")) == ["a", "b"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "\u{1}")) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_E, "")) == [])
        #expect(mapped(keyEvent(kVK_ANSI_A, "a", autorepeat: true)) == ["a"])
        #expect(mapped(ObservedEvent(kind: .mouseDown)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "a"), MapperState(isInputMethodActive: true)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "a"), MapperState(isFlashWindowKey: true)) == ["OTHER"])
    }

    @Test func optionCharactersStayCharacters() {
        #expect(mapped(keyEvent(kVK_ANSI_Q, "@", flags: .maskAlternate)) == ["@"])
    }

    @Test func commandOrControlChordIsOther() {
        #expect(mapped(keyEvent(kVK_ANSI_V, "v", flags: [.maskCommand, .maskShift])) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "a", flags: .maskControl)) == ["OTHER"])
    }

    @Test func controlScalarIsOther() {
        #expect(mapped(keyEvent(kVK_ANSI_A, "a\u{7F}")) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_A, "\u{1F}")) == ["OTHER"])
    }

    @Test func surrogatePairIsOneScalar() {
        #expect(mapped(keyEvent(kVK_ANSI_A, "😀")) == ["😀"])
    }

    @Test func loneSurrogateIsOther() {
        #expect(mapped(keyEvent(kVK_ANSI_A, units: [0xD83D])) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_ANSI_A, units: [0x61, 0xDE00])) == ["OTHER"])
    }

    @Test func emptyStringDeadKeySendsNothing() {
        #expect(mapped(keyEvent(kVK_ANSI_E, "", flags: .maskAlternate)) == [])
        #expect(mapped(keyEvent(kVK_ANSI_E, "é")) == ["é"])
    }

    @Test func autorepeatIsMappedLikeAKey() {
        let event = keyEvent(kVK_ANSI_K, "k", autorepeat: true)
        #expect(event.autorepeat)
        #expect(mapped(event) == ["k"])
    }

    @Test func mouseDownIsOther() {
        #expect(mapped(ObservedEvent(kind: .mouseDown)) == ["OTHER"])
        #expect(mapped(ObservedEvent(kind: .tapDisabledByTimeout)) == [])
    }

    @Test func optionDeleteIsOther() {
        #expect(mapped(keyEvent(kVK_Delete, flags: .maskAlternate)) == ["OTHER"])
        #expect(mapped(keyEvent(kVK_Delete, flags: .maskShift)) == ["⌫"])
    }

    @Test func maskIsBuiltWithoutTheCMacro() {
        let expected: CGEventMask = (1 << 10) | (1 << 1) | (1 << 3) | (1 << 25)
        #expect(observedEventMask == expected)
        #expect(keyDownBit == 1 << 10)
    }

    @Test func observedEventReadsTagAndPid() {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: true)
        event?.setIntegerValueField(.eventSourceUserData, value: OwnEventTag.userData)
        event?.setIntegerValueField(.eventSourceUnixProcessID, value: 4242)
        let observed = event.map { ObservedEvent(kind: .keyDown, event: $0) }
        #expect(observed?.userData == OwnEventTag.userData)
        #expect(observed?.sourcePID == 4242)
    }
}

@MainActor
@Suite struct LayoutSlotTests {
    func layout(_ byte: UInt8) -> KeyboardLayoutBytes {
        KeyboardLayoutBytes(bytes: Data(repeating: byte, count: 5032), keyboardType: 40)
    }

    @Test func activationsWithTheSameLayoutKeepOneCopy() {
        let lane = KeyLane()
        let state = InputSourceState(lane: lane, read: { true }, readLayout: { self.layout(1) }, center: nil)
        let first = lane.layout.load()
        for _ in 0..<1000 { state.reread() }
        #expect(lane.layout.load() === first, "an app switch with the same layout publishes nothing new")
        #expect(lane.layout.keptCount == 1)
    }

    @Test func switchingBetweenTwoLayoutsKeepsTwo() {
        let slot = LayoutSlot()
        let abc = layout(1)
        let turkish = layout(2)
        slot.publish(abc)
        slot.publish(turkish)
        for _ in 0..<100 {
            slot.publish(layout(1))
            slot.publish(layout(2))
        }
        #expect(slot.load() === turkish)
        #expect(slot.keptCount == 2)
        slot.publish(KeyboardLayoutBytes(bytes: abc.bytes, keyboardType: 41))
        #expect(slot.keptCount == 3, "the same bytes under another keyboard type translate differently")
    }
}
