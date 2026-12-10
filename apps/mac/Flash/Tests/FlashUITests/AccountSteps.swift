import AppKit
import Darwin
import Foundation
import Security

private func launchAccountFlash(_ state: RunState, name: String, extra: [String] = []) throws -> LaunchedFlash {
    let old = state.current
    if kill(old.pid, 0) == 0 {
        AppUnderTest.terminate(old.pid)
    }
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }
    let data = state.scratch.path("\(name)-data")
    let cache = state.scratch.path("\(name)-cache")
    let timing = state.scratch.path("timing-\(name).log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
    let launched = try AppUnderTest.launch(
        data: data, cache: cache, timing: timing,
        extra: suiteArguments + extra
    )
    state.relaunched.withLock { $0 = launched }
    guard launched.hotkeyStatus == 0 else {
        throw UIFailure("account Flash could not register hotkey: \(launched.hotkeyStatus)")
    }
    return launched
}

/// Real-app step 1: signed-out Flash with no `--cloud-origin` opens Account in local-only mode
/// (no Sign In button, no devServer banner) and performs zero keychain reads/writes and zero proxy reads.
func accountSignedOutSendsNothing(_ state: RunState) throws -> String {
    let flash = try launchAccountFlash(state, name: "account-signed-out")
    let window = try openSettings(flash)
    try showSettingsPage("account", in: window)
    if AXReader.find("flash.account.signIn", under: window, depth: AXReader.windowSearchDepth) != nil {
        throw UIFailure("Account page should not show Sign In when no account server is configured")
    }
    if AXReader.find("flash.account.devServer", under: window, depth: AXReader.windowSearchDepth) != nil {
        throw UIFailure("Account page should not show Development server when no account server is configured")
    }

    // Graceful quit triggers shutdown() which writes the final host call counters.
    NSRunningApplication(processIdentifier: flash.pid)?.terminate()
    guard AXReader.wait(5, { kill(flash.pid, 0) != 0 }) else {
        throw UIFailure("signed-out Flash did not terminate cleanly")
    }
    let lines = (try? String(contentsOf: flash.timing.url, encoding: .utf8)) ?? ""
    guard lines.contains("host secret_reads=0 secret_writes=0 proxy_reads=0") else {
        throw UIFailure("expected zero host calls while signed out; got:\n\(lines)")
    }
    return "secret_reads=0 secret_writes=0 proxy_reads=0"
}

/// Real-app step 2: `--cloud-origin` pointing at a closed local port shows the Account page with
/// "Development server", presses Sign In…, and surfaces the OFFLINE line with `proxy_reads=1`.
func accountPageOffline(_ state: RunState) throws -> String {
    let port = try allocateClosedLoopbackPort()
    let origin = "http://127.0.0.1:\(port)"
    let flash = try launchAccountFlash(state, name: "account-offline", extra: ["--cloud-origin", origin])

    let window = try openSettings(flash)
    try showSettingsPage("account", in: window)
    guard AXReader.find("flash.account.devServer", under: window, depth: AXReader.windowSearchDepth) != nil else {
        throw UIFailure("Account page did not show Development server line")
    }
    guard let signInBtn = AXReader.find("flash.account.signIn", under: window, depth: AXReader.windowSearchDepth),
        AXReader.press(signInBtn)
    else {
        throw UIFailure("Account Sign In button not found or could not be pressed")
    }
    guard
        AXReader.wait(
            5,
            {
                AXReader.find("flash.account.reason", under: window, depth: AXReader.windowSearchDepth) != nil
            })
    else {
        throw UIFailure("Account page did not show offline error line after pressing Sign In")
    }

    // Quit cleanly so shutdown() logs the host counters, then verify proxy_reads=1.
    NSRunningApplication(processIdentifier: flash.pid)?.terminate()
    guard AXReader.wait(5, { kill(flash.pid, 0) != 0 }) else {
        throw UIFailure("offline Flash did not terminate cleanly")
    }
    let lines = (try? String(contentsOf: flash.timing.url, encoding: .utf8)) ?? ""
    guard lines.contains("proxy_reads=1") else {
        throw UIFailure("expected proxy_reads=1 after sign-in attempt; got:\n\(lines)")
    }
    return "offline=1 proxy_reads=1"
}

/// Real-app step 3: exercises `flash_test_host_services_roundtrip` through the real
/// `KeychainSecretStore` (`.test` service only) and `SystemProxyReader` in the signed app bundle.
func hostServicesKeychainRoundtrip(_ state: RunState) throws -> String {
    let testService = "app.flashlauncher.flash.test"
    defer { cleanupTestKeychainService(testService) }

    let flash = try launchAccountFlash(
        state, name: "account-keychain",
        extra: ["--secret-store", "keychain-test", "--probe-host-services"]
    )
    let ok = AXReader.wait(10) {
        let lines = (try? String(contentsOf: flash.timing.url, encoding: .utf8)) ?? ""
        return lines.contains("host_roundtrip ok")
    }
    guard ok else {
        let lines = (try? String(contentsOf: flash.timing.url, encoding: .utf8)) ?? ""
        throw UIFailure("host_roundtrip did not succeed; timing lines:\n\(lines)")
    }
    return "host_roundtrip=ok"
}

private func cleanupTestKeychainService(_ service: String) {
    let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: service,
    ]
    _ = SecItemDelete(query as CFDictionary)
}

private func allocateClosedLoopbackPort() throws -> UInt16 {
    let fd = socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { throw UIFailure("could not create socket for ephemeral port") }
    defer { close(fd) }

    var addr = sockaddr_in()
    addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = 0
    addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))
    let bound = withUnsafePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
    }
    guard bound == 0 else { throw UIFailure("could not bind ephemeral loopback port") }

    var len = socklen_t(MemoryLayout<sockaddr_in>.size)
    let got = withUnsafeMutablePointer(to: &addr) {
        $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            getsockname(fd, $0, &len)
        }
    }
    guard got == 0 else { throw UIFailure("could not read bound ephemeral port") }
    return UInt16(bigEndian: addr.sin_port)
}
