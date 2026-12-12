import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
private final class FakeHyperTap: HyperKeyTap {
    var isRunning = false
    var starts = 0
    var stops = 0
    var failsToStart = false
    var lastMachine: HyperKeyStateMachine?
    var updates: [(HyperTapAction, Bool)] = []
    var onTapAction: (@Sendable (HyperTapAction) -> Void)?

    func start(
        machine: HyperKeyStateMachine, onTapAction: @escaping @Sendable (HyperTapAction) -> Void,
        onDisabled: @escaping @Sendable () -> Void
    ) throws(HyperKeyTapError) {
        starts += 1
        if failsToStart { throw .tapNotCreated }
        lastMachine = machine
        self.onTapAction = onTapAction
        isRunning = true
    }

    func update(tapAction: HyperTapAction, includeShift: Bool) {
        updates.append((tapAction, includeShift))
    }

    func stop() {
        if isRunning { stops += 1 }
        isRunning = false
    }
}

private final class FakeRemapper: HyperKeyRemapping, @unchecked Sendable {
    private let state = Mutex((result: HyperRemapResult.applied, applies: 0, removes: 0))
    var result: HyperRemapResult {
        get { state.withLock { $0.result } }
        set { state.withLock { $0.result = newValue } }
    }
    var applies: Int { state.withLock { $0.applies } }
    var removes: Int { state.withLock { $0.removes } }

    func apply() -> HyperRemapResult {
        state.withLock {
            $0.applies += 1
            return $0.result
        }
    }

    func remove() { state.withLock { $0.removes += 1 } }
}

private final class ActionRecorder: @unchecked Sendable {
    private let state = Mutex<[String]>([])
    var actions: [String] { state.withLock { $0 } }
    func record(_ name: String) { state.withLock { $0.append(name) } }
}

@MainActor
private struct HyperFixture {
    let tap = FakeHyperTap()
    let remapper = FakeRemapper()
    let recorder = ActionRecorder()
    var canListen = true
    var front: String? = "com.apple.TextEdit"

    func make(canListen: Bool = true, secure: Bool = false, karabiner: Bool = false) -> HyperKeyController {
        let recorder = self.recorder
        let front = self.front
        return HyperKeyController(
            tap: tap, remapper: remapper,
            environment: HyperKeyEnvironment(
                canListen: { canListen }, isSecureInput: { secure }, isKarabinerPresent: { karabiner },
                frontmost: { front }, postEscape: { recorder.record("escape") },
                toggleCapsLock: { recorder.record("caps") }),
            log: RecordingLogSink())
    }
}

@Suite("Hyper key state machine")
struct HyperKeyStateMachineTests {
    private let all: CGEventFlags = [.maskControl, .maskAlternate, .maskShift, .maskCommand]

    @Test func heldHyperAddsAllFourModifiersToAChord() {
        var machine = HyperKeyStateMachine()
        #expect(machine.handle(.hyperDown(at: 0, isRepeat: false)) == .suppress)
        #expect(machine.handle(.key(isDown: true)) == .addFlags(all))
        #expect(machine.handle(.key(isDown: false)) == .addFlags(all))
        #expect(machine.handle(.hyperUp(at: 50_000_000)) == .suppress, "a chord is never also a tap")
        #expect(machine.handle(.key(isDown: true)) == .pass, "released Hyper adds nothing")
    }

    @Test func withoutShiftTheChordGetsThreeModifiers() {
        var machine = HyperKeyStateMachine(tapAction: .escape, includeShift: false)
        _ = machine.handle(.hyperDown(at: 0, isRepeat: false))
        #expect(machine.handle(.key(isDown: true)) == .addFlags([.maskControl, .maskAlternate, .maskCommand]))
    }

    @Test func aQuickTapRunsTheTapAction() {
        for action in HyperTapAction.allCases {
            var machine = HyperKeyStateMachine(tapAction: action)
            _ = machine.handle(.hyperDown(at: 1_000, isRepeat: false))
            #expect(machine.handle(.hyperUp(at: 1_000 + 100_000_000)) == .tap(action))
        }
    }

    @Test func aLongHoldWithoutAChordIsNotATap() {
        var machine = HyperKeyStateMachine()
        _ = machine.handle(.hyperDown(at: 0, isRepeat: false))
        #expect(machine.handle(.hyperUp(at: HyperKeyStateMachine.tapWindowNanos + 1)) == .suppress)
    }

    @Test func autorepeatKeepsTheFirstPressTime() {
        var machine = HyperKeyStateMachine()
        _ = machine.handle(.hyperDown(at: 0, isRepeat: false))
        #expect(machine.handle(.hyperDown(at: 300_000_000, isRepeat: true)) == .suppress)
        #expect(machine.handle(.hyperUp(at: 500_000_000)) == .suppress, "timed from the first press")
    }

    @Test func keysWithoutHyperPassUntouched() {
        var machine = HyperKeyStateMachine()
        #expect(machine.handle(.key(isDown: true)) == .pass)
        #expect(machine.handle(.hyperUp(at: 0)) == .suppress, "a stray release is dropped")
    }

    @Test func resetForgetsAHeldKey() {
        var machine = HyperKeyStateMachine()
        _ = machine.handle(.hyperDown(at: 0, isRepeat: false))
        machine.reset()
        #expect(!machine.isHeld)
        #expect(machine.handle(.key(isDown: true)) == .pass)
    }

    @Test func tapActionSettingFallsBackToEscape() {
        #expect(HyperTapAction(setting: "caps_lock") == .capsLock)
        #expect(HyperTapAction(setting: "none") == HyperTapAction.none)
        #expect(HyperTapAction(setting: "bogus") == .escape)
        #expect(HyperTapAction(setting: nil) == .escape)
    }
}

@Suite("hidutil mapping output")
struct HIDUtilMappingParserTests {
    /// Output copied from `hidutil property --get UserKeyMapping` on macOS 27 after setting
    /// Flash's mapping (one block per keyboard service) and after clearing it.
    @Test func realOutputAfterSetAndAfterClear() {
        let afterSet = """
            RegistryID  Key                   Value
            10000079a   UserKeyMapping   (
                    {
                    HIDKeyboardModifierMappingDst = 30064771181;
                    HIDKeyboardModifierMappingSrc = 30064771129;
                }
            )
            100000416   UserKeyMapping   (
                    {
                    HIDKeyboardModifierMappingDst = 30064771181;
                    HIDKeyboardModifierMappingSrc = 30064771129;
                }
            )
            """
        #expect(HIDUtilMappingParser.pairs(in: afterSet).count == 2)
        #expect(HIDUtilMappingParser.isFreeForFlash(afterSet))
        let afterClear = "RegistryID  Key                   Value\n10000079a   UserKeyMapping   (\n)\n"
        #expect(HIDUtilMappingParser.pairs(in: afterClear).isEmpty)
        #expect(HIDUtilMappingParser.isFreeForFlash(afterClear))
    }

    @Test func nullMappingsAreFree() {
        let output = "RegistryID  Key                   Value\n10000079a   UserKeyMapping   (null)\n"
        #expect(HIDUtilMappingParser.pairs(in: output).isEmpty)
        #expect(HIDUtilMappingParser.isFreeForFlash(output))
    }

    @Test func flashsOwnMappingIsFreeAndOthersAreNot() {
        let ours = """
            10000079a   UserKeyMapping   (
                    {
                    HIDKeyboardModifierMappingDst = 30064771181;
                    HIDKeyboardModifierMappingSrc = 30064771129;
                }
            )
            """
        #expect(HIDUtilMappingParser.pairs(in: ours).count == 1)
        #expect(HIDUtilMappingParser.isFreeForFlash(ours))
        let other = ours.replacingOccurrences(of: "30064771181", with: "30064771113")
        #expect(!HIDUtilMappingParser.isFreeForFlash(other))
        let extraKey = ours.replacingOccurrences(
            of: "HIDKeyboardModifierMappingSrc = 30064771129;",
            with: "HIDKeyboardModifierMappingSrc = 30064771129;\n            HIDKeyboardModifierMappingOther = 1;")
        #expect(!HIDUtilMappingParser.isFreeForFlash(extraKey), "an unknown field fails closed")
        let unpaired = ours.replacingOccurrences(of: "HIDKeyboardModifierMappingDst = 30064771181;", with: "")
        #expect(!HIDUtilMappingParser.isFreeForFlash(unpaired))
        let hexValue = ours.replacingOccurrences(of: "= 30064771181", with: "= sixty")
        #expect(!HIDUtilMappingParser.isFreeForFlash(hexValue))
        #expect(HyperKeyCodes.capsLockUsage == 30_064_771_129)
        #expect(HyperKeyCodes.f18Usage == 30_064_771_181)
    }
}

@MainActor
@Suite("Hyper key controller")
struct HyperKeyControllerTests {
    @Test func offMeansNoRemapNoTapNoThread() {
        let fixture = HyperFixture()
        let controller = fixture.make()
        controller.apply(HyperKeySettings(isEnabled: false))
        #expect(fixture.tap.starts == 0)
        #expect(fixture.remapper.applies == 0)
        #expect(controller.hyperCarbonMask == nil)
        #expect(HyperKeyDisplay.hyperCarbonMask == nil)
    }

    @Test func enablingRemapsAndStartsTheTapThenDisablingUndoesBoth() {
        let fixture = HyperFixture()
        let controller = fixture.make()
        controller.apply(HyperKeySettings(isEnabled: true, tapAction: .capsLock, includeShift: false))
        #expect(fixture.remapper.applies == 1)
        #expect(fixture.tap.isRunning)
        #expect(fixture.tap.lastMachine?.tapAction == .capsLock)
        #expect(fixture.tap.lastMachine?.includeShift == false)
        #expect(controller.diagnostics.isEventTapActive)
        #expect(controller.diagnostics.problem == nil)
        #expect(controller.hyperCarbonMask == HyperModifiers.carbonMask(includeShift: false))
        fixture.tap.onTapAction?(.capsLock)
        fixture.tap.onTapAction?(.escape)
        #expect(fixture.recorder.actions == ["caps", "escape"])

        controller.apply(HyperKeySettings(isEnabled: false))
        #expect(!fixture.tap.isRunning)
        #expect(fixture.remapper.removes == 1)
        #expect(HyperKeyDisplay.hyperCarbonMask == nil)
    }

    @Test func pausesWhileSystemSettingsIsInFront() {
        let fixture = HyperFixture()
        let controller = fixture.make()
        controller.apply(HyperKeySettings(isEnabled: true))
        controller.activated(SnippetWatcher.systemSettingsID)
        #expect(!fixture.tap.isRunning)
        #expect(controller.diagnostics.isPausedForSystemSettings)
        #expect(fixture.remapper.removes == 1, "Caps Lock works normally while System Settings is in front")
        controller.activated("com.apple.TextEdit")
        #expect(fixture.tap.isRunning)
        #expect(fixture.tap.starts == 2)
        #expect(fixture.remapper.applies == 2)
        controller.apply(HyperKeySettings(isEnabled: false))
    }

    @Test func noAccessibilityMeansNoTapAndAClearProblem() {
        let fixture = HyperFixture()
        let controller = fixture.make(canListen: false)
        controller.apply(HyperKeySettings(isEnabled: true))
        #expect(!fixture.tap.isRunning)
        #expect(fixture.remapper.applies == 0)
        #expect(controller.diagnostics.problem?.contains("Accessibility") == true)
        controller.apply(HyperKeySettings(isEnabled: false))
    }

    @Test func anotherMappingIsLeftAloneAndReported() {
        let fixture = HyperFixture()
        fixture.remapper.result = .conflict
        let controller = fixture.make(karabiner: true)
        controller.apply(HyperKeySettings(isEnabled: true))
        #expect(!fixture.tap.isRunning)
        #expect(controller.diagnostics.remap == .conflict)
        #expect(controller.diagnostics.karabinerDetected)
        #expect(controller.diagnostics.problem?.contains("remapping") == true)
        fixture.remapper.result = .applied
        controller.restart()
        #expect(fixture.tap.isRunning, "Restart tries again")
        controller.shutdown()
        #expect(!fixture.tap.isRunning)
        #expect(fixture.remapper.removes >= 1)
        controller.apply(HyperKeySettings(isEnabled: false))
    }

    @Test func tapFailureIsReportedAndRestartRetries() {
        let fixture = HyperFixture()
        fixture.tap.failsToStart = true
        let controller = fixture.make(secure: true)
        controller.apply(HyperKeySettings(isEnabled: true))
        #expect(!controller.diagnostics.isEventTapActive)
        #expect(controller.diagnostics.isSecureInputActive)
        #expect(fixture.tap.starts == 1)
        #expect(fixture.remapper.removes == 1, "no listener, so no F18 mapping either")
        controller.activated("com.apple.Safari")
        #expect(fixture.tap.starts == 1, "a failed start is not retried on every activation")
        fixture.tap.failsToStart = false
        controller.restart()
        #expect(fixture.tap.isRunning)
        controller.apply(HyperKeySettings(isEnabled: false))
    }

    @Test func liveSettingChangesReachTheRunningTap() {
        let fixture = HyperFixture()
        let controller = fixture.make()
        controller.apply(HyperKeySettings(isEnabled: true))
        controller.apply(HyperKeySettings(isEnabled: true, tapAction: .none, includeShift: false))
        #expect(fixture.tap.starts == 1)
        #expect(fixture.tap.updates.last?.0 == HyperTapAction.none)
        #expect(fixture.tap.updates.last?.1 == false)
        controller.apply(HyperKeySettings(isEnabled: false))
    }

    @Test func settingsReadFromTheCoreWithDefaults() {
        let core = FakeCore()
        #expect(HyperKeySettings(core: core) == HyperKeySettings())
        try? core.setSetting("hyperkey.enabled", "true")
        try? core.setSetting("hyperkey.tap_action", "\"caps_lock\"")
        try? core.setSetting("hyperkey.include_shift", "false")
        #expect(
            HyperKeySettings(core: core) == HyperKeySettings(isEnabled: true, tapAction: .capsLock, includeShift: false)
        )
    }

    @Test func karabinerIsFoundRunningOrInstalled() {
        #expect(KarabinerDetector.isPresent(running: ["org.pqrs.Karabiner-Menu"], isInstalled: { _ in false }))
        #expect(KarabinerDetector.isPresent(running: [], isInstalled: { $0 == "org.pqrs.Karabiner-EventViewer" }))
        #expect(!KarabinerDetector.isPresent(running: ["com.apple.finder", nil], isInstalled: { _ in false }))
    }
}

@MainActor
@Suite("Hyper keycap glyph")
struct HyperKeyDisplayTests {
    @Test func theActiveHyperSetShowsAsTheStarGlyph() throws {
        let four = try Combo(parsing: "ctrl+alt+shift+cmd+KeyK")
        let three = try Combo(parsing: "ctrl+alt+cmd+KeyK")
        let allFour = HyperModifiers.carbonMask(includeShift: true)
        let noShift = HyperModifiers.carbonMask(includeShift: false)
        #expect(HyperKeyDisplay.keycapTokens(for: four, hyperMask: allFour) == ["\u{2726}", "K"])
        #expect(HyperKeyDisplay.keycapTokens(for: three, hyperMask: noShift) == ["\u{2726}", "K"])
        #expect(HyperKeyDisplay.keycapTokens(for: three, hyperMask: allFour) == nil)
        #expect(HyperKeyDisplay.keycapTokens(for: four, hyperMask: nil) == nil, "off: the usual glyphs")
        #expect(four.display == "Control+Option+Shift+Command+K", "the menu text is unchanged")
        #expect(four.isHyper(mask: allFour))
        #expect(!four.isHyper(mask: nil))
    }
}
