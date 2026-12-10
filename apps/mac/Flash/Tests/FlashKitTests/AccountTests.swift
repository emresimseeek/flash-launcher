import CFNetwork
import FlashCore
import Foundation
import Security
import Testing

@testable import FlashKit

@MainActor
private final class RecordingAccountNotifier: Notifier {
    var posted: [(title: String, body: String)] = []

    func sync(wanted: [ScheduledNotification], onDenied: @escaping @MainActor (String) -> Void) {}
    func playFallbackSound() {}
    func postIfAuthorized(title: String, body: String, onFallback: @escaping @MainActor () -> Void) {
        posted.append((title: title, body: body))
    }
}

@Suite("Account & networking")
struct AccountTests {
    @Test("KeychainSecretStore builds file-based login keychain queries and maps OSStatus")
    func keychainSecretStoreQueriesAndErrors() throws {
        final class Recorder: @unchecked Sendable {
            var ops: [String] = []
            var lastAdd: [String: Any] = [:]
            var lastRead: [String: Any] = [:]
            var stored: Data?
            var forcedStatus: OSStatus?
        }
        let rec = Recorder()
        let calls = KeychainCalls(
            copyMatching: { query, out in
                rec.ops.append("read")
                rec.lastRead = (query as? [String: Any]) ?? [:]
                if let s = rec.forcedStatus { return s }
                guard let data = rec.stored else { return errSecItemNotFound }
                out?.pointee = data as CFData
                return errSecSuccess
            },
            add: { attrs, _ in
                rec.ops.append("add")
                rec.lastAdd = (attrs as? [String: Any]) ?? [:]
                if let s = rec.forcedStatus { return s }
                rec.stored = rec.lastAdd[kSecValueData as String] as? Data
                return errSecSuccess
            },
            update: { _, attrs in
                rec.ops.append("update")
                if let s = rec.forcedStatus { return s }
                guard rec.stored != nil else { return errSecItemNotFound }
                rec.stored = (attrs as? [String: Any])?[kSecValueData as String] as? Data
                return errSecSuccess
            },
            delete: { _ in
                rec.ops.append("delete")
                if let s = rec.forcedStatus { return s }
                let had = rec.stored != nil
                rec.stored = nil
                return had ? errSecSuccess : errSecItemNotFound
            }
        )

        let store = KeychainSecretStore(service: KeychainSecretStore.testService, calls: calls)
        #expect(try store.read(key: "k1") == nil)
        #expect(rec.lastRead[kSecUseDataProtectionKeychain as String] == nil)
        #expect(rec.lastRead[kSecAttrAccessible as String] == nil)
        #expect(rec.lastRead[kSecAttrService as String] as? String == KeychainSecretStore.testService)

        try store.write(key: "k1", value: Data("v1".utf8))
        #expect(rec.ops == ["read", "update", "add"])
        #expect(rec.lastAdd[kSecAttrLabel as String] as? String == "Flash account")
        #expect(rec.lastAdd[kSecUseDataProtectionKeychain as String] == nil)
        #expect(try store.read(key: "k1") == Data("v1".utf8))

        try store.write(key: "k1", value: Data("v2".utf8))
        #expect(try store.read(key: "k1") == Data("v2".utf8))

        try store.delete(key: "k1")
        try store.delete(key: "k1")  // missing delete is ok

        for deniedStatus in [errSecInteractionNotAllowed, errSecAuthFailed, errSecUserCanceled] {
            rec.forcedStatus = deniedStatus
            do {
                _ = try store.read(key: "k1")
                Issue.record("expected denied for \(deniedStatus)")
            } catch {
                #expect(error == HostError(status: .denied, osStatus: deniedStatus))
            }
        }
        rec.forcedStatus = errSecDecode
        do {
            _ = try store.read(key: "k1")
            Issue.record("expected failed")
        } catch {
            #expect(error == HostError(status: .failed, osStatus: errSecDecode))
        }
    }

    @Test("PluginKeychainSecretStore shares KeychainSecretStore with attribute-only presence and probe")
    func pluginKeychainSecretStoreSharesKeychainAdapter() throws {
        final class FakeKeychain: @unchecked Sendable {
            var items: [String: Data] = [:]
            var lastQuery: [String: Any] = [:]
            var lastAdd: [String: Any] = [:]
            var forcedStatus: OSStatus?
        }
        let fake = FakeKeychain()
        let calls = KeychainCalls(
            copyMatching: { query, out in
                let dict = (query as? [String: Any]) ?? [:]
                fake.lastQuery = dict
                if let s = fake.forcedStatus { return s }
                let returnData = (dict[kSecReturnData as String] as? Bool) == true
                let returnAttrs = (dict[kSecReturnAttributes as String] as? Bool) == true
                if let acct = dict[kSecAttrAccount as String] as? String {
                    guard let data = fake.items[acct] else { return errSecItemNotFound }
                    if returnData {
                        out?.pointee = data as CFData
                    } else if returnAttrs {
                        out?.pointee = [kSecAttrAccount as String: acct] as CFDictionary
                    }
                    return errSecSuccess
                }
                if returnAttrs {
                    let rows = fake.items.keys.sorted().map { [kSecAttrAccount as String: $0] }
                    out?.pointee = rows as CFArray
                    return errSecSuccess
                }
                return errSecItemNotFound
            },
            add: { attrs, _ in
                let dict = (attrs as? [String: Any]) ?? [:]
                fake.lastAdd = dict
                if let s = fake.forcedStatus { return s }
                guard let acct = dict[kSecAttrAccount as String] as? String,
                    let data = dict[kSecValueData as String] as? Data
                else { return errSecParam }
                fake.items[acct] = data
                return errSecSuccess
            },
            update: { query, attrs in
                if let s = fake.forcedStatus { return s }
                let match = (query as? [String: Any]) ?? [:]
                guard let acct = match[kSecAttrAccount as String] as? String, fake.items[acct] != nil,
                    let data = (attrs as? [String: Any])?[kSecValueData as String] as? Data
                else { return errSecItemNotFound }
                fake.items[acct] = data
                return errSecSuccess
            },
            delete: { query in
                if let s = fake.forcedStatus { return s }
                let match = (query as? [String: Any]) ?? [:]
                guard let acct = match[kSecAttrAccount as String] as? String else { return errSecItemNotFound }
                return fake.items.removeValue(forKey: acct) != nil ? errSecSuccess : errSecItemNotFound
            }
        )

        let store = PluginKeychainSecretStore(service: PluginKeychainSecretStore.defaultService, calls: calls)
        try store.write(pluginId: "demo/a", key: "token", value: "sec-1")
        try store.write(pluginId: "demo/a", key: "other", value: "sec-2")
        try store.write(pluginId: "demo/b", key: "key", value: "sec-3")
        #expect(fake.lastAdd[kSecAttrLabel as String] as? String == PluginKeychainSecretStore.itemLabel)
        #expect(fake.lastAdd[kSecUseDataProtectionKeychain as String] == nil)
        #expect(fake.lastAdd[kSecAttrAccessible as String] == nil)

        #expect(store.contains(pluginId: "demo/a", key: "token"))
        #expect(fake.lastQuery[kSecReturnAttributes as String] as? Bool == true)
        #expect(fake.lastQuery[kSecReturnData as String] == nil)

        #expect(store.allPluginIds() == ["demo/a", "demo/b"])
        #expect(fake.lastQuery[kSecReturnAttributes as String] as? Bool == true)
        #expect(fake.lastQuery[kSecReturnData as String] == nil)

        #expect(store.read(pluginId: "demo/a", key: "token") == "sec-1")
        try store.write(pluginId: "demo/a", key: "token", value: "sec-updated")
        #expect(store.read(pluginId: "demo/a", key: "token") == "sec-updated")

        try store.deleteAll(pluginId: "demo/a")
        #expect(store.allPluginIds() == ["demo/b"])

        let probeStatuses = PluginKeychainSecretStore.probeKeychain(calls: calls)
        #expect(probeStatuses == [errSecSuccess, errSecSuccess, errSecSuccess, errSecSuccess])
        #expect(fake.items["probe#key"] == nil)

        fake.forcedStatus = errSecInteractionNotAllowed
        do {
            try store.write(pluginId: "demo/b", key: "key", value: "x")
            Issue.record("expected PluginSecretStoreError")
        } catch let err as PluginSecretStoreError {
            #expect(err.status == errSecInteractionNotAllowed)
        }
    }

    @Test("SystemProxyReader formats CFNetwork dictionaries accurately")
    func systemProxyReaderFormatting() {
        #expect(SystemProxyReader.format(settings: [:]) == "")
        #expect(SystemProxyReader.displaySummary(settings: [:]) == "System proxy: none")

        let staticDict: [String: Any] = [
            kCFNetworkProxiesHTTPSEnable as String: 1,
            kCFNetworkProxiesHTTPSProxy as String: "proxy.corp",
            kCFNetworkProxiesHTTPSPort as String: 8080,
            kCFNetworkProxiesExceptionsList as String: ["*.local", "169.254/16"],
            kCFNetworkProxiesExcludeSimpleHostnames as String: 1,
        ]
        #expect(
            SystemProxyReader.format(settings: staticDict)
                == "https=proxy.corp:8080\nbypass=*.local;169.254/16\nbypass_simple=1\n"
        )
        #expect(SystemProxyReader.displaySummary(settings: staticDict) == "System proxy: proxy.corp:8080")

        let pacDict: [String: Any] = [
            kCFNetworkProxiesProxyAutoConfigEnable as String: 1,
            kCFNetworkProxiesProxyAutoConfigURLString as String: "http://wpad/proxy.pac",
        ]
        #expect(SystemProxyReader.format(settings: pacDict) == "auto=1\n")
        #expect(
            SystemProxyReader.displaySummary(settings: pacDict)
                == "System proxy: set automatically (not supported)"
        )
    }

    @Test("AccountModel maps reasons, banners, browser auto-open once, copy, and notices")
    @MainActor
    func accountModelBehavior() {
        let core = FakeCore()
        let notifier = RecordingAccountNotifier()
        var opened: [URL] = []
        var copied: [String] = []
        let model = AccountModel(
            core: core,
            notifier: notifier,
            openURL: { opened.append($0) },
            copyTransient: { copied.append($0) }
        )

        #expect(!model.isServerConfigured)
        #expect(!model.needsAttention)

        for reason in [
            AccountReason.offline, .proxy, .proxyAutoUnsupported, .tls, .declined, .codeExpired,
            .sessionEnded, .secretStore, .server, .rateLimited, .signOutUnreached,
        ] {
            #expect(AccountModel.text(for: reason, hostStatus: -25308) != nil)
        }
        #expect(AccountModel.text(for: .none, hostStatus: 0) == nil)

        core.state.withLock {
            $0.accountRecord = AccountRecord(
                state: .awaitingApproval,
                flags: [.server],
                codeExpiresAt: 1_800_000_000,
                userCode: "WDJB-MJHT",
                verificationURI: "https://flashlauncher.app/device",
                verificationURIComplete: "https://flashlauncher.app/device?user_code=WDJB-MJHT"
            )
        }
        model.reload()
        model.reload()
        #expect(opened.count == 1)
        #expect(opened[0].absoluteString == "https://flashlauncher.app/device?user_code=WDJB-MJHT")
        #expect(model.displayVerificationHost == "flashlauncher.app/device")
        model.openBrowserAgain()
        #expect(opened.count == 2)
        model.copyCode()
        #expect(copied == ["WDJB-MJHT"])

        core.state.withLock {
            $0.accountRecord = AccountRecord(
                state: .signedIn,
                flags: [.server, .twoFactor, .deletionPending, .recoveryWaiting, .emailChangeOpen],
                backupCodesLeft: 6,
                deletionPurgeAt: 1_800_000_000,
                recoveryRequestedAt: 1_700_000_000,
                recoveryCompletesAt: 1_700_259_200,
                emailChangedAt: 1_700_000_000,
                emailRevertUntil: 1_700_604_800,
                email: "ada@example.com",
                manageURL: "https://flashlauncher.app/account"
            )
        }
        model.handleAccountChanged(notices: [.recoveryWaiting])
        #expect(model.isServerConfigured)
        #expect(model.needsAttention)
        #expect(model.twoFactorText == "Two-factor sign-in: On (6 backup codes left)")
        #expect(model.deletionBannerText != nil)
        #expect(model.recoveryBannerText != nil)
        #expect(model.emailChangeBannerText != nil)
        #expect(notifier.posted.count == 1)
        #expect(notifier.posted[0].title == "Two-factor recovery started")
    }

    @Test("SettingsModel hides Account page without SERVER and writes network.proxy choices")
    @MainActor
    func settingsModelAccountAndProxy() {
        let core = FakeCore()
        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil,
            proxyReader: SystemProxyReader(copySettings: { [:] })
        )
        #expect(!model.visiblePages.contains(.account))

        core.state.withLock { $0.accountRecord = AccountRecord(state: .signedOut, flags: [.server]) }
        model.accountChanged()
        #expect(model.visiblePages.contains(.account))
        model.page = .account
        #expect(model.page == .account)

        core.state.withLock { $0.accountRecord = AccountRecord(state: .signedOut, flags: []) }
        model.accountChanged()
        #expect(model.page == .general)

        model.setProxyMode("off")
        #expect(core.state.withLock { $0.settings["network.proxy"] } == "\"off\"")
        model.setProxyMode("system")
        #expect(core.state.withLock { $0.settings["network.proxy"] } == "\"system\"")
        model.setManualProxy("proxy.corp:8080")
        #expect(core.state.withLock { $0.settings["network.proxy"] } == "\"http://proxy.corp:8080\"")

        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .configInvalid, message: "proxy passwords are not supported")
        }
        model.setManualProxy("user:pass@proxy.corp:8080")
        #expect(model.errors[.networkProxy] != nil)
    }

    @Test("AccountModel handles sync toggle confirmation, categories, conflicts, erase, and reasons")
    @MainActor
    func syncModelBehavior() {
        let core = FakeCore()
        let notifier = RecordingAccountNotifier()
        let model = AccountModel(
            core: core,
            notifier: notifier,
            openURL: { _ in },
            copyTransient: { _ in }
        )

        for reason in [
            SyncReason.offline, .proxy, .proxyAutoUnsupported, .tls, .sessionEnded, .secretStore,
            .server, .rateLimited, .storageFull, .generationChanged, .accountSwitched, .erased,
        ] {
            #expect(AccountModel.syncReasonText(for: reason, hostStatus: -25308) != nil)
        }
        #expect(AccountModel.syncReasonText(for: .none, hostStatus: 0) == nil)

        core.state.withLock {
            $0.accountRecord = AccountRecord(state: .signedIn, flags: [.server], email: "ada@example.com")
            $0.syncRecord = SyncRecord(
                state: .off,
                reason: .none,
                flags: [.settings, .snippets, .quicklinks],
                lastSyncedAt: 0,
                itemsUsed: 0,
                itemsLimit: 5_000,
                bytesUsed: 0,
                bytesLimit: 10_485_760,
                conflictsCount: 0,
                tooLargeCount: 0
            )
        }
        model.reload()
        #expect(!model.isSyncEnabled)

        model.requestToggleSync(true)
        #expect(model.showingEnableSyncSheet)
        #expect(core.state.withLock { $0.settings["sync.enabled"] } == nil)

        model.confirmEnableSync()
        #expect(!model.showingEnableSyncSheet)
        #expect(core.state.withLock { $0.settings["sync.enabled"] } == "true")

        model.setSyncCategory("sync.snippets", false)
        #expect(core.state.withLock { $0.settings["sync.snippets"] } == "false")
        model.setSyncCategory("sync.quicklinks", true)
        #expect(core.state.withLock { $0.settings["sync.quicklinks"] } == "true")

        core.state.withLock {
            $0.syncRecord = SyncRecord(
                state: .idle,
                reason: .none,
                flags: [.enabled, .settings, .quicklinks],
                lastSyncedAt: 1_750_000_000,
                itemsUsed: 12,
                itemsLimit: 5_000,
                bytesUsed: 12_288,
                bytesLimit: 10_485_760,
                conflictsCount: 1,
                tooLargeCount: 2
            )
            $0.syncConflictList = [
                SyncConflictRecord(
                    id: 7,
                    changedAt: 1_750_000_000,
                    lostAt: 1_750_000_010,
                    keptUntil: 1_752_592_010,
                    kind: .snippet,
                    isCurrentDeleted: false,
                    itemKey: "snippet:abc",
                    title: "Email signature",
                    preview: "Kind regards"
                )
            ]
        }
        model.handleSyncChanged()
        #expect(model.isSyncEnabled)
        #expect(model.syncUsageText.contains("12"))
        #expect(model.syncTooLargeText == "2 items are too large to sync and stay on this Mac.")

        model.syncNow()
        #expect(core.state.withLock { $0.syncRequests } == [.now])

        model.openConflictsSheet()
        #expect(model.showingConflictsSheet)
        #expect(model.syncConflicts.count == 1)
        #expect(model.syncConflicts[0].id == 7)

        model.resolveConflict(id: 7, action: .restore)
        let resolved = core.state.withLock { $0.resolvedSyncConflicts }
        #expect(resolved.count == 1)
        #expect(resolved[0].id == 7)
        #expect(resolved[0].action == .restore)

        model.showingEraseSyncSheet = true
        model.confirmEraseSync()
        #expect(!model.showingEraseSyncSheet)
        #expect(core.state.withLock { $0.syncRequests } == [.now, .conflicts, .erase])

        model.requestToggleSync(false)
        #expect(core.state.withLock { $0.settings["sync.enabled"] } == "false")
    }
}
