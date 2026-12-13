import AppKit
import FlashCore
import Foundation
import Observation

/// View model for Settings > Account and recovery notice dispatch.
///
/// All account state comes exclusively from `CoreClient.account()`: the app never derives sign-in
/// or error states of its own.
@MainActor
@Observable
public final class AccountModel {
    /// Writes `text` to the pasteboard marked transient + own so clipboard history skips it.
    public typealias TransientCopy = @MainActor (String) -> Void
    /// Opens a core-validated URL in the user's browser.
    public typealias URLOpener = @MainActor (URL) -> Void

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let openURL: URLOpener
    @ObservationIgnored private let copyTransient: TransientCopy
    @ObservationIgnored private weak var notifier: Notifier?
    @ObservationIgnored private var lastOpenedUserCode: String?
    @ObservationIgnored public var onAttentionChanged: (@MainActor (Bool) -> Void)?

    public private(set) var record: AccountRecord = AccountRecord()
    public private(set) var syncRecord: SyncRecord = SyncRecord()
    public private(set) var syncConflicts: [SyncConflictRecord] = []
    public private(set) var actionError: String?
    public var showingEnableSyncSheet = false
    public var showingConflictsSheet = false
    public var showingEraseSyncSheet = false

    public init(
        core: CoreClient,
        notifier: Notifier? = nil,
        openURL: @escaping URLOpener = AccountModel.liveOpenURL,
        copyTransient: @escaping TransientCopy = AccountModel.liveCopyTransient
    ) {
        self.core = core
        self.notifier = notifier
        self.openURL = openURL
        self.copyTransient = copyTransient
        reload()
    }

    /// True when an account server is configured and Settings should list the Account page.
    public var isServerConfigured: Bool {
        record.flags.contains(.server)
    }

    /// True while a two-factor recovery is waiting or due (drives the menu bar item).
    public var needsAttention: Bool {
        record.flags.contains(.recoveryWaiting) || record.flags.contains(.recoveryDue)
    }

    /// Re-reads the lock-free account snapshot from the core.
    public func detach() {
        core = UnavailableCore()
    }

    public func reload() {
        let wasAttention = needsAttention
        if let fresh = try? core.account() {
            record = fresh
            actionError = nil
            autoOpenIfNewCode(fresh)
        }
        reloadSync()
        if needsAttention != wasAttention {
            onAttentionChanged?(needsAttention)
        }
    }

    public func reloadSync() {
        if let fresh = try? core.sync() {
            syncRecord = fresh
        }
        if let freshConflicts = try? core.syncConflicts() {
            syncConflicts = freshConflicts
        }
    }

    public func handleSyncChanged() {
        reloadSync()
    }

    public var isSyncEnabled: Bool {
        syncRecord.flags.contains(.enabled)
    }

    public var isE2eeEnabled: Bool {
        syncRecord.flags.contains(.e2ee)
    }

    public var isSyncSettingsEnabled: Bool {
        syncRecord.flags.contains(.settings)
    }

    public var isSyncSnippetsEnabled: Bool {
        syncRecord.flags.contains(.snippets)
    }

    public var isSyncQuicklinksEnabled: Bool {
        syncRecord.flags.contains(.quicklinks)
    }

    public var isSyncPluginsEnabled: Bool {
        syncRecord.flags.contains(.plugins)
    }

    public func requestToggleSync(_ next: Bool) {
        if next {
            showingEnableSyncSheet = true
        } else {
            setSyncBool("sync.enabled", false)
        }
    }

    public func confirmEnableSync() {
        showingEnableSyncSheet = false
        setSyncBool("sync.enabled", true)
    }

    public func setSyncCategory(_ key: String, _ value: Bool) {
        setSyncBool(key, value)
    }

    public func syncNow() {
        do {
            try core.requestSync(.now)
            actionError = nil
        } catch {
            actionError = error.message
        }
    }

    public func openConflictsSheet() {
        showingConflictsSheet = true
        try? core.requestSync(.conflicts)
    }

    public func resolveConflict(id: Int64, action: SyncConflictAction) {
        do {
            try core.resolveSyncConflict(id: id, action: action)
            actionError = nil
        } catch {
            actionError = error.message
        }
    }

    public func confirmEraseSync() {
        showingEraseSyncSheet = false
        do {
            try core.requestSync(.erase)
            actionError = nil
        } catch {
            actionError = error.message
        }
    }

    public var syncStatusText: String {
        if let reason = Self.syncReasonText(for: syncRecord.reason, hostStatus: syncRecord.hostStatus) {
            return reason
        }
        switch syncRecord.state {
        case .off:
            return "Sync is off."
        case .syncing:
            return "Syncing…"
        case .idle, .paused, .error:
            if syncRecord.lastSyncedAt <= 0 {
                return "Ready to sync"
            }
            let elapsed = Int64(Date().timeIntervalSince1970) - syncRecord.lastSyncedAt
            if elapsed < 60 {
                return "Synced just now"
            }
            let date = Date(timeIntervalSince1970: TimeInterval(syncRecord.lastSyncedAt))
            let rel = date.formatted(.relative(presentation: .numeric, unitsStyle: .abbreviated))
            return "Synced \(rel)"
        }
    }

    public var syncUsageText: String {
        let items = "\(syncRecord.itemsUsed.formatted()) of \(syncRecord.itemsLimit.formatted()) items"
        let usedBytes = Int64(clamping: syncRecord.bytesUsed)
        let limitBytes = Int64(clamping: syncRecord.bytesLimit)
        let usedText = usedBytes.formatted(.byteCount(style: .file))
        let limitText = limitBytes.formatted(.byteCount(style: .file))
        return "\(items) · \(usedText) of \(limitText)"
    }

    public var syncTooLargeText: String? {
        guard syncRecord.tooLargeCount > 0 else { return nil }
        let n = syncRecord.tooLargeCount
        return n == 1
            ? "1 item is too large to sync and stays on this Mac."
            : "\(n) items are too large to sync and stay on this Mac."
    }

    public static func syncReasonText(for reason: SyncReason, hostStatus: Int32) -> String? {
        switch reason {
        case .none:
            return nil
        case .offline:
            return "Flash can't reach the server. Check your connection."
        case .proxy:
            return "The proxy refused the connection."
        case .proxyAutoUnsupported:
            return "This network sets its proxy automatically. Set the proxy in Settings > Advanced."
        case .tls:
            return "The server's certificate wasn't trusted."
        case .server:
            return "The server had a problem. Try again later."
        case .rateLimited:
            return "Sync is temporarily paused because of too many changes. It will resume shortly."
        case .storageFull:
            return "Sync storage is full. Delete items or conflicting copies to make room. Nothing on this Mac changed."
        case .generationChanged:
            return "Synced data was deleted from another device. Turn sync on to upload this Mac's data again."
        case .accountSwitched:
            return "Sync is off because you signed in to another account. Turn it on to merge this Mac with it."
        case .sessionEnded:
            return "Sync stopped because this Mac's session ended on the server."
        case .secretStore:
            return "Flash couldn't use the keychain (error \(hostStatus))."
        case .erased:
            return "Synced data was deleted. This Mac kept its own copy."
        case .e2eeKeyMissing:
            return "Enter your Sync Recovery Key to decrypt synced data on this Mac."
        }
    }

    private func setSyncBool(_ key: String, _ value: Bool) {
        do {
            try core.setSetting(key, value ? "true" : "false")
            actionError = nil
            reloadSync()
        } catch {
            actionError = error.message
        }
    }

    /// Called when the Account page appears: refreshes from the core (rate-limited inside core).
    public func onAppear() {
        reload()
        if record.state == .signedIn {
            try? core.refreshAccount()
        }
    }

    /// Handles `FlashEvent.accountChanged(notices:)`: reloads the record and posts any one-shot
    /// recovery notices through `Notifier`.
    public func handleAccountChanged(notices: AccountNotices) {
        reload()
        if notices.contains(.recoveryWaiting) {
            notifier?.postIfAuthorized(
                title: "Two-factor recovery started",
                body:
                    "Someone started turning off two-factor sign-in for your Flash account. Open Flash to see what to do.",
                onFallback: {}
            )
        }
        if notices.contains(.recoveryDue) {
            notifier?.postIfAuthorized(
                title: "Two-factor recovery can now be finished",
                body: "If this wasn't you, cancel it on the website now.",
                onFallback: {}
            )
        }
    }

    public func signIn() {
        do {
            try core.signIn()
            actionError = nil
        } catch {
            actionError = error.message
        }
    }

    public func signOut() {
        do {
            try core.signOut()
            actionError = nil
        } catch {
            actionError = error.message
        }
    }

    public func openBrowserAgain() {
        guard let url = verificationOpenURL else { return }
        openURL(url)
    }

    public func copyCode() {
        guard !record.userCode.isEmpty else { return }
        copyTransient(record.userCode)
    }

    public func openManageAccount() {
        guard !record.manageURL.isEmpty, let url = URL(string: record.manageURL) else { return }
        openURL(url)
    }

    /// Verification URL opened in the browser (`verificationURIComplete` when present, else `verificationURI`).
    public var verificationOpenURL: URL? {
        let raw = record.verificationURIComplete.isEmpty ? record.verificationURI : record.verificationURIComplete
        guard !raw.isEmpty else { return nil }
        return URL(string: raw)
    }

    /// Verification page address shown without its scheme (for example `flashlauncher.app/device`).
    public var displayVerificationHost: String {
        let raw = record.verificationURI
        if let range = raw.range(of: "://") {
            return String(raw[range.upperBound...])
        }
        return raw
    }

    /// Formatted expiry time for the active device code, or nil when not awaiting approval.
    public var codeExpiresText: String? {
        guard record.state == .awaitingApproval, record.codeExpiresAt > 0 else { return nil }
        let date = Date(timeIntervalSince1970: TimeInterval(record.codeExpiresAt))
        let formatted = date.formatted(Date.FormatStyle(date: .omitted, time: .shortened))
        return "The code works until \(formatted)"
    }

    /// Two-factor summary line when signed in.
    public var twoFactorText: String {
        if record.flags.contains(.twoFactor) {
            return "Two-factor sign-in: On (\(record.backupCodesLeft) backup codes left)"
        }
        return "Two-factor sign-in: Off"
    }

    /// Fixed user-facing line for `record.reason`, or nil when `.none`.
    public var reasonText: String? {
        Self.text(for: record.reason, hostStatus: record.hostStatus)
    }

    /// Pending deletion banner text, if `DELETION_PENDING` is set.
    public var deletionBannerText: String? {
        guard record.flags.contains(.deletionPending), record.deletionPurgeAt > 0 else { return nil }
        let date = Self.formatDate(record.deletionPurgeAt)
        return "This account will be deleted on \(date). Cancel the deletion on the website."
    }

    /// Recovery banner text, if `RECOVERY_WAITING` or `RECOVERY_DUE` is set.
    public var recoveryBannerText: String? {
        if record.flags.contains(.recoveryDue) {
            return "Two-factor recovery can now be finished. If this wasn't you, cancel it on the website now."
        }
        if record.flags.contains(.recoveryWaiting) {
            let date = Self.formatDate(record.recoveryCompletesAt)
            return
                "Someone started turning off two-factor sign-in for your Flash account. It can be finished on \(date)."
        }
        return nil
    }

    /// Read-only email change banner text, if `EMAIL_CHANGE_OPEN` is set.
    public var emailChangeBannerText: String? {
        guard record.flags.contains(.emailChangeOpen),
            record.emailChangedAt > 0, record.emailRevertUntil > 0
        else { return nil }
        let changed = Self.formatDate(record.emailChangedAt)
        let revert = Self.formatDate(record.emailRevertUntil)
        return "Your address was changed on \(changed). The previous address can undo the change until \(revert)."
    }

    public static func text(for reason: AccountReason, hostStatus: Int32) -> String? {
        switch reason {
        case .none:
            return nil
        case .offline:
            return "Flash can't reach the server. Check your connection."
        case .proxy:
            return "The proxy refused the connection. Flash doesn't support proxies that ask for a password yet."
        case .proxyAutoUnsupported:
            return
                "This network sets its proxy automatically, which Flash doesn't support yet. Set the proxy in Settings > Advanced."
        case .tls:
            return
                "The server's certificate wasn't trusted. Networks that inspect secure connections aren't supported yet."
        case .declined:
            return "Sign-in was declined in the browser."
        case .codeExpired:
            return "The sign-in code expired. Try again."
        case .sessionEnded:
            return "You were signed out because this Mac's session ended on the server."
        case .secretStore:
            return "Flash couldn't use the keychain (error \(hostStatus))."
        case .server:
            return "The server had a problem. Try again later."
        case .rateLimited:
            return "Too many attempts. Try again in a few minutes."
        case .signOutUnreached:
            return
                "Signed out on this Mac. Flash could not reach the server to end the session there. Sign it out on the website, or it ends by itself after 90 days unused."
        }
    }

    private func autoOpenIfNewCode(_ fresh: AccountRecord) {
        if fresh.state == .awaitingApproval, !fresh.userCode.isEmpty {
            if lastOpenedUserCode != fresh.userCode {
                lastOpenedUserCode = fresh.userCode
                if let url = verificationOpenURL {
                    openURL(url)
                }
            }
        } else {
            lastOpenedUserCode = nil
        }
    }

    private static func formatDate(_ unixSeconds: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unixSeconds))
        return date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted))
    }

    public static func liveOpenURL(_ url: URL) {
        NSWorkspace.shared.open(url)
    }

    public static func liveCopyTransient(_ text: String) {
        let pb = NSPasteboard.general
        pb.prepareForNewContents(with: .currentHostOnly)
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.transient))
        item.setData(Data(), forType: NSPasteboard.PasteboardType(ClipMarkers.own))
        pb.writeObjects([item])
    }
}
