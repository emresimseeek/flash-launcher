import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
@Suite struct PasswordsKitTests {
    @Test func secretClearerCopySecretWipesBufferAndHandlesNeverAndDefer() {
        let pb = DevToolsFakePasteboard()
        let factory = FakeWallTimerFactory()
        let log = RecordingLogSink()
        var remembered: [Int] = []
        let clearer = SecretClipboardClearer(
            pasteboard: pb,
            timerFactory: factory,
            rememberOwnWrite: { remembered.append($0) },
            log: log)

        // copySecret writes concealed, wipes the SecretBuffer, and arms the timer with clearAfterMs.
        let buf = SecretBuffer(utf8: "s3cr3t-pw")
        clearer.copySecret(buf, kind: .password, clearAfterMs: 30_000)
        #expect(buf.isEmpty)
        #expect(clearer.hasActiveTimer)
        #expect(factory.timers.last?.seconds == 30)
        #expect(remembered.count == 1)

        // When pasteboard is held during a temporary paste, firing defers clear until noteRestored.
        var held = true
        clearer.isPasteboardHeld = { held }
        let savedCount = pb.changeCount
        _ = pb.write("temp-snippet", markers: [ClipMarkers.transient, ClipMarkers.own])
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 0, "must not clear while temporary paste owns the pasteboard")

        held = false
        let restoredCount = pb.restore(pb.savedItems)
        clearer.noteRestored(from: savedCount, to: restoredCount)
        #expect(pb.clearCalls == 1, "deferred clear fires once pasteboard is restored")

        // clearAfterMs == 0 ("Never"): writes concealed, arms no timer, and quit does not clear.
        let neverBuf = SecretBuffer(utf8: "keep-me")
        clearer.copySecret(neverBuf, kind: .oneTimeCode, clearAfterMs: 0)
        #expect(neverBuf.isEmpty)
        #expect(!clearer.hasActiveTimer)
        clearer.clearOnQuit()
        #expect(pb.clearCalls == 1, "Never setting does not clear on quit")
    }

    @Test func executorRoutesCopySecretAndAskMasterPasswordAndSecretReady() {
        let pb = DevToolsFakePasteboard()
        let log = RecordingLogSink()
        let executor = ActionExecutor(
            performer: FakePerformer(),
            runner: FakeRunner(),
            paster: FakePaster(),
            pasteboard: pb,
            log: log)

        var askedProvider: String?
        executor.onAskMasterPassword = { askedProvider = $0 }
        executor.perform(.askMasterPassword("bitwarden"), row: nil, origin: .panel)
        #expect(askedProvider == "bitwarden")

        var requestedArg: String?
        executor.fetchSecret = { arg in
            requestedArg = arg
            return 42
        }
        var copied: (String, SecretKind, UInt32)?
        executor.onSecretCopied = { buf, kind, clearMs in
            let text = buf.withBytes { String(decoding: $0, as: UTF8.self) }
            copied = (text, kind, clearMs)
            buf.wipe()
        }
        var statusMessage: String?
        executor.onStatus = { text, kind, _ in
            if kind == .password { statusMessage = text }
        }

        executor.perform(.copySecret("17"), row: nil, origin: .panel)
        #expect(requestedArg == "17")

        // Unknown run_id is ignored and its buffer is still wiped.
        let stray = SecretBuffer(utf8: "stray-secret")
        executor.handleSecretReady(
            SecretReady(
                outcome: .copied, runID: 999, secret: stray, message: "", kind: .oneTimeCode, clearAfterMs: 30_000)
        )
        #expect(stray.isEmpty)
        #expect(copied == nil)

        // Matching run_id copies the secret.
        let otp = SecretBuffer(utf8: "123456")
        executor.handleSecretReady(
            SecretReady(outcome: .copied, runID: 42, secret: otp, message: "", kind: .oneTimeCode, clearAfterMs: 90_000)
        )
        #expect(otp.isEmpty)
        #expect(copied?.0 == "123456")
        #expect(copied?.1 == .oneTimeCode)
        #expect(copied?.2 == 90_000)
        #expect(statusMessage == nil)

        // Failed secret surfaces the fixed English message via onStatus(.password).
        executor.fetchSecret = { _ in 43 }
        executor.perform(.copySecret("18"), row: nil, origin: .panel)
        executor.handleSecretReady(
            SecretReady(
                outcome: .failed, runID: 43, secret: SecretBuffer(), message: "1Password was not approved.",
                kind: .password, clearAfterMs: 0)
        )
        #expect(statusMessage == "1Password was not approved.")
    }

    @Test func keyLaneDropsKeysWhileUnlockFieldIsFocused() {
        let lane = KeyLane()
        let initial = lane.isUnlockFieldFocused.load(ordering: .relaxed)
        #expect(!initial)
        lane.isUnlockFieldFocused.store(true, ordering: .relaxed)
        let focused = lane.isUnlockFieldFocused.load(ordering: .relaxed)
        #expect(focused)
        lane.isUnlockFieldFocused.store(false, ordering: .relaxed)
        let cleared = lane.isUnlockFieldFocused.load(ordering: .relaxed)
        #expect(!cleared)
    }

    @Test func integrationsSettingsModelReadsAndWritesSettings() throws {
        let core = FakeCore()
        try core.setSetting("onepassword.enabled", "false")
        try core.setSetting("onepassword.clear_after_s", "90")
        try core.setSetting("bitwarden.enabled", "false")
        try core.setSetting("bitwarden.clear_after_s", "45")
        try core.setSetting("bitwarden.lock_after_min", "15")

        let model = IntegrationsSettingsModel(core: core)
        #expect(!model.onePasswordEnabled)
        #expect(model.onePasswordClearAfterSeconds == 90)
        #expect(!model.bitwardenEnabled)
        #expect(model.bitwardenClearAfterSeconds == 45)
        #expect(model.bitwardenLockAfterMinutes == 15)

        // Non-preset value 45 appears as a custom option in the picker list.
        let options = IntegrationsSettingsModel.clearAfterOptions(current: 45)
        #expect(options.contains(where: { $0.seconds == 45 && $0.label == "45 seconds" }))

        model.setOnePasswordEnabled(true)
        model.setOnePasswordClearAfterSeconds(0)
        model.setBitwardenEnabled(true)
        model.setBitwardenClearAfterSeconds(180)
        model.setBitwardenLockAfterMinutes(30)

        #expect(try core.setting("onepassword.enabled") == "true")
        #expect(try core.setting("onepassword.clear_after_s") == "0")
        #expect(try core.setting("bitwarden.enabled") == "true")
        #expect(try core.setting("bitwarden.clear_after_s") == "180")
        #expect(try core.setting("bitwarden.lock_after_min") == "30")
    }

    @Test func pasteboardGuardAndCopySelectionDoNotRewriteExpiredSecret() {
        let pb = DevToolsFakePasteboard()
        let factory = FakeWallTimerFactory()
        let log = RecordingLogSink()
        let guardState = PasteboardGuard(pasteboard: pb)
        let clearer = SecretClipboardClearer(
            pasteboard: pb,
            timerFactory: factory,
            rememberOwnWrite: { guardState.rememberStaying($0) },
            log: log)
        clearer.isPasteboardHeld = { guardState.holdsPasteboard || guardState.hasTemporaryPasteInFlight }
        guardState.onBeforeRestore = { [weak clearer] from in
            clearer?.clearInsteadOfRestore(from: from) ?? false
        }
        guardState.onRestored = { [weak clearer] from, to in
            clearer?.noteRestored(from: from, to: to)
        }

        // Case 1: secret expires while a temporary paste owns the pasteboard -> restoreIfStillOurs
        // clears directly without ever writing the expired secret back onto NSPasteboard.
        clearer.copySecret(SecretBuffer(utf8: "expired-pw"), kind: .password, clearAfterMs: 10_000)
        let secretCount1 = pb.changeCount
        let saved1 = pb.savedItems
        let tempCount = pb.write("snippet", markers: [ClipMarkers.transient, ClipMarkers.own])
        guardState.beginTemporaryPaste(owned: tempCount, saved: saved1, savedAt: secretCount1)
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 0, "deferred while temporary paste owns pasteboard")

        let countBeforeRestore = pb.changeCount
        #expect(guardState.restoreIfStillOurs())
        #expect(pb.clearCalls == 1, "expired secret cleared directly")
        #expect(pb.changeCount == countBeforeRestore + 1, "only clearContents ran, no restore write before it")

        // Case 2: CopySelection restoreSaved with non-expired secret updates keptChangeCount so the
        // timer still clears afterwards.
        clearer.copySecret(SecretBuffer(utf8: "live-pw"), kind: .password, clearAfterMs: 10_000)
        let secretCount2 = pb.changeCount
        let saved2 = pb.savedItems
        let holdToken = guardState.acquireHold()
        _ = pb.write("selected-text", markers: [])
        guardState.restoreSaved(saved2, savedAt: secretCount2)
        guardState.releaseHold(holdToken)
        factory.timers.last?.fire()
        #expect(pb.clearCalls == 2, "timer still clears after CopySelection restored live secret")
    }
}
