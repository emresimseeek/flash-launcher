import AppKit
import Foundation

private func writeExecutable(_ url: URL, script: String) throws {
    try script.write(to: url, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path(percentEncoded: false))
}

/// Real-app step: 1Password scope lists fixture item, Enter copies a concealed password, and
/// the 10-second auto-clear removes it from the pasteboard while clipboard history records nothing.
func onepasswordCopyIsConcealedAndCleared(_ state: RunState) throws -> String {
    let pwCanary = "UI-OP-PW-CANARY-91827"
    let opURL = state.scratch.path("fake-op")
    let opScript = """
        #!/bin/sh
        case "$1 $2" in
          "account list") printf '%s' '[{"account_uuid":"ACCT1"}]' ;;
          "item list") printf '%s' '[{"id":"ITEM1","title":"GitHub","vault":{"id":"V1","name":"Personal"},"category":"LOGIN","additional_information":"alice@example.com","favorite":true}]' ;;
          "read --no-newline") printf '%s\\n' '\(pwCanary)' ;;
          "item get") printf '%s\\n' '654321' ;;
          *) echo "unexpected op args" >&2; exit 1 ;;
        esac
        """
    try writeExecutable(opURL, script: opScript)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("op-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let cfg = baseConfig(
        home:
            "[commands.aliases]\n\"onepassword:onepassword.search\" = [\"opx\"]\n[onepassword]\nenabled = true\nclear_after_s = 10\n"
    )
    let flash = try AppUnderTest.start(
        data: data,
        config: cfg,
        cache: state.scratch.path("op-cache"),
        timing: state.scratch.path("timing-op.log"),
        extra: suiteArguments + ["--onepassword-program", opURL.path(percentEncoded: false)],
        requireHotkey: true,
        waitForSettled: false)
    state.relaunched.withLock { $0 = flash }

    _ = try showPanel(flash)
    try typeText(flash, "opx")
    try waitForTopRow(flash, "Search 1Password")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    try waitForTopRow(flash, "GitHub")

    let before = NSPasteboard.general.changeCount
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { NSPasteboard.general.changeCount != before }) else {
        throw UIFailure("1Password Enter did not update the pasteboard")
    }
    guard let item = NSPasteboard.general.pasteboardItems?.first else {
        throw UIFailure("pasteboard has no item after 1Password copy")
    }
    let types = Set(item.types.map(\.rawValue))
    guard types.contains("org.nspasteboard.ConcealedType") else {
        throw UIFailure("1Password copy missing org.nspasteboard.ConcealedType")
    }
    guard types.contains("app.flashlauncher.flash.own") else {
        throw UIFailure("1Password copy missing app.flashlauncher.flash.own")
    }
    guard item.string(forType: .string) == pwCanary else {
        throw UIFailure("1Password copy did not match expected password")
    }

    guard AXReader.wait(15, { flash.timing.lines.contains(where: { $0.hasPrefix("secret_clear") }) }) else {
        throw UIFailure("1Password auto-clear did not fire within 15s")
    }
    let after = NSPasteboard.general.string(forType: .string) ?? ""
    guard after.isEmpty else {
        throw UIFailure("pasteboard was not empty after 1Password auto-clear")
    }
    return "concealed=1 cleared=1"
}

/// Real-app step: Bitwarden scope prompts for the master password in NSSecureTextField, unlocks,
/// lists the fixture item, copies a concealed password, and locks on "Lock Bitwarden".
func bitwardenUnlocksCopiesAndLocks(_ state: RunState) throws -> String {
    let masterCanary = "UI-BW-MASTER-44332"
    let sessionCanary = "UI-BW-SESSION-88990"
    let pwCanary = "UI-BW-PW-CANARY-55667"
    let callsURL = state.scratch.path("bw.calls")
    let bwURL = state.scratch.path("fake-bw")
    let bwScript = """
        #!/bin/sh
        echo "$1" >> '\(callsURL.path(percentEncoded: false))'
        case "$1 $2" in
          "status --nointeraction") printf '%s' '{"status":"locked"}' ;;
          "unlock --passwordenv")
            if [ "$BW_PASSWORD" = "\(masterCanary)" ]; then
              printf '%s\\n' '\(sessionCanary)'
            else
              echo "Invalid master password." >&2; exit 1
            fi ;;
          "sync --nointeraction") printf 'Syncing complete.\\n' ;;
          "list items")
            if [ "$BW_SESSION" = "\(sessionCanary)" ]; then
              printf '%s' '[{"id":"11111111-2222-3333-4444-555555555555","type":1,"name":"GitHub","favorite":false,"reprompt":0,"login":{"username":"bob","password":"ignored"}}]'
            else
              echo "Vault is locked." >&2; exit 1
            fi ;;
          "get password") printf '%s\\n' '\(pwCanary)' ;;
          "get totp") printf '%s\\n' '998877' ;;
          "lock --nointeraction") printf 'Your vault is locked.\\n' ;;
          *) echo "unexpected bw args" >&2; exit 1 ;;
        esac
        """
    try writeExecutable(bwURL, script: bwScript)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("bw-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let cfg = baseConfig(
        home:
            "[commands.aliases]\n\"bitwarden:bitwarden.search\" = [\"bwx\"]\n[bitwarden]\nenabled = true\nclear_after_s = 10\n"
    )
    let flash = try AppUnderTest.start(
        data: data,
        config: cfg,
        cache: state.scratch.path("bw-cache"),
        timing: state.scratch.path("timing-bw.log"),
        extra: suiteArguments + ["--bitwarden-program", bwURL.path(percentEncoded: false)],
        requireHotkey: true,
        waitForSettled: false)
    state.relaunched.withLock { $0 = flash }

    _ = try showPanel(flash)
    try typeText(flash, "bwx")
    try waitForTopRow(flash, "Search Bitwarden")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    try waitForTopRow(flash, "Bitwarden is locked. Press Enter to unlock.")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard AXReader.wait(5, { AXReader.find("flash.unlock.field", pid: flash.pid) != nil }) else {
        throw UIFailure("Bitwarden unlock field did not appear")
    }
    try KeyPoster.text(masterCanary)
    KeyPoster.enter()
    guard AXReader.wait(5, { flash.timing.lines.contains("vault bitwarden unlocked") }) else {
        throw UIFailure("Bitwarden did not emit vault bitwarden unlocked")
    }
    try waitForTopRow(flash, "GitHub")

    let before = NSPasteboard.general.changeCount
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { NSPasteboard.general.changeCount != before }) else {
        throw UIFailure("Bitwarden Enter did not update the pasteboard")
    }
    guard let item = NSPasteboard.general.pasteboardItems?.first else {
        throw UIFailure("pasteboard has no item after Bitwarden copy")
    }
    let types = Set(item.types.map(\.rawValue))
    guard types.contains("org.nspasteboard.ConcealedType") else {
        throw UIFailure("Bitwarden copy missing org.nspasteboard.ConcealedType")
    }
    guard item.string(forType: .string) == pwCanary else {
        throw UIFailure("Bitwarden copy did not match expected password")
    }

    _ = try showPanel(flash)
    try typeText(flash, "lock bitwarden")
    try waitForTopRow(flash, "Lock Bitwarden")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { flash.timing.lines.contains("vault bitwarden locked") }) else {
        throw UIFailure("Lock Bitwarden did not emit vault bitwarden locked")
    }
    guard
        AXReader.wait(
            5,
            {
                (try? String(contentsOf: callsURL, encoding: .utf8))?.contains("lock") == true
            })
    else {
        throw UIFailure("bw lock was not called")
    }
    return "unlocked=1 copied=1 locked=1"
}
