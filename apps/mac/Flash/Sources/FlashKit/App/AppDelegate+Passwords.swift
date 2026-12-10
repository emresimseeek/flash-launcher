import Dispatch
import FlashCore
import Foundation

/// Wall-clock one-shot timer for Bitwarden idle auto-lock so sleep time counts toward the idle limit.
@MainActor
final class BitwardenLockTimer {
    private var source: DispatchSourceTimer?

    func arm(afterMs delayMs: UInt64, action: @escaping @MainActor () -> Void) {
        cancel()
        guard delayMs > 0 else { return }
        let timer = DispatchSource.makeTimerSource(queue: .main)
        let millis = Int(min(delayMs, UInt64(Int.max / 2)))
        timer.schedule(wallDeadline: .now() + .milliseconds(millis), leeway: .seconds(1))
        timer.setEventHandler {
            MainActor.assumeIsolated {
                action()
            }
        }
        source = timer
        timer.resume()
    }

    func cancel() {
        source?.cancel()
        source = nil
    }
}

extension AppDelegate {
    func wirePasswords(
        core: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        secretClearer: SecretClipboardClearer,
        guardState: PasteboardGuard,
        paths: DataPaths
    ) {
        secretClearer.isPasteboardHeld = { [weak guardState] in
            guard let guardState else { return false }
            return guardState.holdsPasteboard || guardState.hasTemporaryPasteInFlight
        }
        executor.fetchSecret = { [weak core] arg throws(FlashError) in
            guard let core else { return 0 }
            return try core.fetchSecret(arg: arg)
        }
        executor.onSecretCopied = { [weak secretClearer] secret, kind, clearAfterMs in
            secretClearer?.copySecret(secret, kind: kind, clearAfterMs: clearAfterMs)
        }
        executor.onAskMasterPassword = { [weak controller] provider in
            if provider == "bitwarden" {
                controller?.beginBitwardenUnlock()
            }
        }
        controller.onUnlockBitwarden = { [weak self] buffer in
            self?.submitBitwardenUnlock(buffer)
        }
        controller.onUnlockFocusChanged = { [weak self] focused in
            self?.hub?.lane.isUnlockFieldFocused.store(focused, ordering: .relaxed)
        }
        if let opURL = paths.switches.onePasswordProgram {
            do {
                try core.testSetProgram(purpose: "onepassword", path: opURL.path(percentEncoded: false))
                try core.setSetting("onepassword.enabled", "true")
            } catch {
                services.log.write(.warn, "onepassword test program override failed: \(error.kind)")
            }
        }
        if let bwURL = paths.switches.bitwardenProgram {
            do {
                try core.testSetProgram(purpose: "bitwarden", path: bwURL.path(percentEncoded: false))
                try core.setSetting("bitwarden.enabled", "true")
            } catch {
                services.log.write(.warn, "bitwarden test program override failed: \(error.kind)")
            }
        }
    }

    func wirePasswordsPowerLock(hub: WatcherHub) {
        hub.onPowerPaused = { [weak self] in
            self?.lockBitwardenOnPowerPause()
        }
    }

    func submitBitwardenUnlock(_ buffer: SecretBuffer) {
        defer { buffer.wipe() }
        guard let core else {
            controller?.handleVaultState(
                VaultState(status: .locked, runID: 0, message: "Flash core is unavailable.", lockAfterMs: 0))
            return
        }
        do {
            _ = try core.unlockPasswords(buffer)
        } catch {
            services.log.write(.warn, "bitwarden unlock submit failed: \(error.kind)")
            let text = error.message.isEmpty ? "Bitwarden could not unlock." : error.message
            controller?.handleVaultState(VaultState(status: .locked, runID: 0, message: text, lockAfterMs: 0))
        }
    }

    func handleSecretReady(_ ready: SecretReady) {
        executor?.handleSecretReady(ready)
    }

    func handleVaultState(_ state: VaultState) {
        isBitwardenUnlocked = state.status == .unlocked
        if state.status == .unlocked, state.lockAfterMs > 0 {
            let timer = bitwardenLockTimer ?? BitwardenLockTimer()
            bitwardenLockTimer = timer
            timer.arm(afterMs: state.lockAfterMs) { [weak self] in
                self?.expireBitwardenVault()
            }
        } else {
            bitwardenLockTimer?.cancel()
        }
        if probe.isEnabled {
            let word = state.status == .unlocked ? "unlocked" : "locked"
            probe.write("vault bitwarden \(word)")
        }
        controller?.handleVaultState(state)
    }

    private func expireBitwardenVault() {
        bitwardenLockTimer?.cancel()
        do {
            try core?.expirePasswords()
        } catch {
            services.log.write(.warn, "bitwarden expire failed: \(error.kind)")
        }
    }

    func lockBitwardenOnPowerPause() {
        guard isBitwardenUnlocked else { return }
        bitwardenLockTimer?.cancel()
        do {
            try core?.lockPasswords()
            services.log.write(.info, "vault lock reason=sleep")
        } catch {
            services.log.write(.warn, "bitwarden sleep lock failed: \(error.kind)")
        }
    }

    func teardownPasswords() {
        bitwardenLockTimer?.cancel()
        bitwardenLockTimer = nil
        isBitwardenUnlocked = false
        controller?.onUnlockBitwarden = nil
        controller?.onUnlockFocusChanged = nil
    }
}
