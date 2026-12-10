import CFlash
import Foundation
import Testing

@testable import FlashCore

private final class InMemoryHostServices: CoreHostServices, @unchecked Sendable {
    private let lock = NSLock()
    private var secrets: [String: Data] = [:]

    func readSecret(key: String) throws(HostError) -> Data? {
        lock.withLock { secrets[key] }
    }

    func writeSecret(key: String, value: Data) throws(HostError) {
        lock.withLock { secrets[key] = value }
    }

    func deleteSecret(key: String) throws(HostError) {
        _ = lock.withLock { secrets.removeValue(forKey: key) }
    }

    func readProxySettings() throws(HostError) -> String {
        ""
    }
}

@Suite struct Pack16ETests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.pack16E.rawValue == 0)
        #expect(Core.Features.pack16E.flags2 == UInt64(FLASH_CONFIG_FLAG2_PACK16_E))
        #expect(Core.Features.pack16E.flags2 == 8192)
        #expect(SearchScope.shortcutCheatsheet.rawValue == FLASH_SCOPE_SHORTCUT_CHEATSHEET.rawValue)
        #expect(SearchScope.shortcutCheatsheet.rawValue == 61)
        #expect(SearchScope.otp.rawValue == FLASH_SCOPE_OTP.rawValue)
        #expect(SearchScope.otp.rawValue == 62)
        #expect(FLASH_PLUGIN_SHORTCUT_CHEATSHEET == 73)
        #expect(FLASH_PLUGIN_OTP == 74)
    }

    @Test func shortcutCheatsheetOtpAndFlagGatingRoundtrip() async throws {
        let dir = testDataDirectory("pack16e-roundtrip")
        let host = InMemoryHostServices()
        let events = EventLog()
        let core = try Core(
            dataDirectory: dir,
            features: [.menuItems, .pack16E],
            hostServices: host
        ) { events.record($0) }

        // Shortcut Cheatsheet consumes the existing setMenuItems feed.
        try core.setMenuItems(
            iconKey: "com.example.app",
            [
                MenuItemRecord(token: "m.0", title: "File", flags: .submenu),
                MenuItemRecord(token: "m.1", title: "Save", shortcut: "\u{2318}S", parent: 0),
                MenuItemRecord(token: "m.2", title: "Print", parent: 0),
            ]
        )
        let qSheet = try core.search("cmd s", scope: .shortcutCheatsheet)
        let bSheet = try await events.block(qSheet)
        try #require(bSheet.count == 1)
        #expect(try bSheet.record(at: 0).title == "Save")
        #expect(try bSheet.record(at: 0).accessory == "\u{2318}S")
        let copyAction = try core.activate(queryNo: qSheet, blockNo: bSheet.blockNo, row: 0, pick: .alternate)
        #expect(copyAction == .copyText("\u{2318}S"))

        // OTP provisioning URI stores seed only in hostServices and copies concealed code.
        let uri = "otpauth://totp/GitHub:dev@example.com?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=GitHub"
        let qAdd = try core.search(uri, scope: .otp)
        let bAdd = try await events.block(qAdd)
        try #require(bAdd.count == 1)
        let added = try core.activate(queryNo: qAdd, blockNo: bAdd.blockNo, row: 0, pick: .primary)
        if case .showMessage(let msg) = added {
            #expect(msg.contains("Added 2FA account"))
        } else {
            Issue.record("expected showMessage when adding TOTP account, got \(added)")
        }

        let qOtp = try core.search("github", scope: .otp)
        let bOtp = try await events.block(qOtp)
        try #require(bOtp.count == 1)
        #expect(try bOtp.record(at: 0).title == "GitHub")
        let copied = try core.activate(queryNo: qOtp, blockNo: bOtp.blockNo, row: 0, pick: .primary)
        if case .copyConcealed(let code) = copied {
            #expect(code.count == 6)
            let allDigits = code.allSatisfy(\.isNumber)
            #expect(allDigits)
        } else {
            Issue.record("expected copyConcealed for TOTP row, got \(copied)")
        }

        // Feature flag off refuses both scopes.
        let offDir = testDataDirectory("pack16e-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        for scope in [SearchScope.shortcutCheatsheet, .otp] {
            do {
                _ = try offCore.search("", scope: scope)
                Issue.record("expected invalidArgument when pack16E feature bit is off for \(scope)")
            } catch {
                #expect(error.kind == .invalidArgument)
            }
        }
    }
}
