import AppKit
import FlashCore

extension LauncherController {
    /// Switches the Bitwarden scope into master-password entry mode.
    public func beginBitwardenUnlock() {
        if session.scope != .bitwarden {
            enter(.bitwarden)
        }
        closeActions()
        isUnlockingBitwarden = true
        unlockInFlight = false
        unlockErrorText = nil
        content.unlockField.stringValue = ""
        refreshContent()
        onUnlockFocusChanged?(true)
        if isShown {
            panel.makeFirstResponder(content.unlockField)
        }
    }

    /// Leaves master-password entry mode, clearing the field and restoring key-tap routing.
    public func exitBitwardenUnlock(refocusSearch: Bool) {
        let wasUnlocking = isUnlockingBitwarden
        isUnlockingBitwarden = false
        unlockInFlight = false
        unlockErrorText = nil
        content.unlockField.stringValue = ""
        content.setUnlockMode(false)
        if wasUnlocking {
            onUnlockFocusChanged?(false)
        }
        if refocusSearch, isShown {
            refreshContent()
            panel.makeFirstResponder(content.field)
        }
    }

    /// Reads the master password into a wiped-on-deinit buffer and hands it to the core.
    func submitBitwardenUnlock() {
        guard isUnlockingBitwarden, !unlockInFlight else { return }
        let raw = content.unlockField.stringValue
        guard !raw.isEmpty else { return }
        let buffer = SecretBuffer(utf8: raw)
        content.unlockField.stringValue = ""
        unlockInFlight = true
        unlockErrorText = nil
        refreshContent()
        onUnlockBitwarden?(buffer)
    }

    /// Updates the Bitwarden unlock UI when the core reports a vault state change.
    public func handleVaultState(_ state: VaultState) {
        guard isUnlockingBitwarden else { return }
        switch state.status {
        case .unlocked:
            exitBitwardenUnlock(refocusSearch: true)
        case .locked:
            unlockInFlight = false
            unlockErrorText = state.message.isEmpty ? nil : state.message
            content.unlockField.stringValue = ""
            refreshContent()
            if isShown {
                panel.makeFirstResponder(content.unlockField)
            }
        }
    }

    /// Applies the current unlock state to the panel content view and footer.
    func applyUnlockContent() {
        if unlockInFlight {
            content.setUnlockMode(true, message: "Unlocking\u{2026}", isError: false, enabled: false)
        } else if let error = unlockErrorText {
            content.setUnlockMode(true, message: error, isError: true, enabled: true)
        } else {
            content.setUnlockMode(true, message: nil, isError: false, enabled: true)
        }
        content.showUnlockFooter(unlocking: unlockInFlight)
        growIfNeeded()
    }
}
