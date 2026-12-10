import AppKit
import Foundation
import UserNotifications

/// One pending timer notification scheduled with the OS.
public struct ScheduledNotification: Sendable, Equatable {
    public let identifier: String
    public let timerID: UInt64
    public let title: String
    public let body: String
    public let fireInSeconds: TimeInterval

    public init(identifier: String, timerID: UInt64, title: String, body: String, fireInSeconds: TimeInterval) {
        self.identifier = identifier
        self.timerID = timerID
        self.title = title
        self.body = body
        self.fireInSeconds = fireInSeconds
    }
}

/// Shared local notification scheduler (reused by timers and future notices).
@MainActor
public protocol Notifier: AnyObject {
    /// Ensures `wanted` are scheduled and cancels any other pending `flash.timer.*` requests.
    /// Calls `onDenied` once when authorization is denied and a new alert is requested.
    func sync(wanted: [ScheduledNotification], onDenied: @escaping @MainActor (String) -> Void)
    /// Plays the local fallback sound when an alert finishes while notifications are denied.
    func playFallbackSound()
    /// Posts an immediate local notification only if Flash already holds authorization; never prompts.
    /// Calls `onFallback` when not authorized so the caller can show the text on the next show.
    func postIfAuthorized(title: String, body: String, onFallback: @escaping @MainActor () -> Void)
    /// Posts an immediate local notification with `trigger: nil` (used for revoked store plugins).
    func notifyNow(identifier: String, title: String, body: String)
    /// Requests notification authorization in context on first store plugin install (only when `.notDetermined`).
    func requestStoreAuthorizationIfNeeded()
}

extension Notifier {
    public func postIfAuthorized(title: String, body: String, onFallback: @escaping @MainActor () -> Void) {
        onFallback()
    }
    public func notifyNow(identifier: String, title: String, body: String) {}
    public func requestStoreAuthorizationIfNeeded() {}
}

/// Authorization status subset used by `SystemNotifier`.
public enum NotificationAuthStatus: Sendable, Equatable {
    case notDetermined
    case denied
    case authorized
}

/// Low-level wrapper over `UNUserNotificationCenter` and `NSSound`; faked in logic tests.
@MainActor
public protocol NotificationCenterClient: AnyObject {
    func authorizationStatus() async -> NotificationAuthStatus
    func requestAuthorization() async -> Bool
    func pendingIdentifiers() async -> [String]
    func add(_ notification: ScheduledNotification) async
    func addImmediate(identifier: String, title: String, body: String) async
    func removePending(identifiers: [String])
    func playSound(named: String)
}

/// Live `NotificationCenterClient` backed by `UNUserNotificationCenter` (lazily touched only when
/// a timer or pomodoro actually schedules an alert; never sets a delegate).
@MainActor
public final class UserNotificationCenterClient: NotificationCenterClient {
    public init() {}

    public func authorizationStatus() async -> NotificationAuthStatus {
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        switch settings.authorizationStatus {
        case .notDetermined: return .notDetermined
        case .denied: return .denied
        default: return .authorized
        }
    }

    public func requestAuthorization() async -> Bool {
        (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) ?? false
    }

    public func pendingIdentifiers() async -> [String] {
        await UNUserNotificationCenter.current().pendingNotificationRequests().map(\.identifier)
    }

    public func add(_ notification: ScheduledNotification) async {
        let content = UNMutableNotificationContent()
        content.title = notification.title
        content.body = notification.body
        content.sound = .default
        let interval = max(notification.fireInSeconds, 0.1)
        let trigger = UNTimeIntervalNotificationTrigger(timeInterval: interval, repeats: false)
        let request = UNNotificationRequest(
            identifier: notification.identifier,
            content: content,
            trigger: trigger
        )
        try? await UNUserNotificationCenter.current().add(request)
    }

    public func addImmediate(identifier: String, title: String, body: String) async {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        let request = UNNotificationRequest(
            identifier: identifier,
            content: content,
            trigger: nil
        )
        try? await UNUserNotificationCenter.current().add(request)
    }

    public func removePending(identifiers: [String]) {
        guard !identifiers.isEmpty else { return }
        UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: identifiers)
    }

    public func playSound(named name: String) {
        NSSound(named: NSSound.Name(name))?.play()
    }
}

/// Live `Notifier` managing timer/pomodoro alerts with one-time in-context authorization.
@MainActor
public final class SystemNotifier: Notifier {
    public static let identifierPrefix = "flash.timer."
    public static let fallbackSoundName = "Glass"
    public static let deniedStatusText = "Notifications are off for Flash, so this timer ends without an alert"

    private let client: NotificationCenterClient
    private let log: LogSink
    private var hasTouchedCenter = false
    private var pendingSync: (wanted: [ScheduledNotification], onDenied: @MainActor (String) -> Void)?
    private var syncTask: Task<Void, Never>?
    private var lastDeniedNotifiedIDs: Set<String> = []
    public private(set) var isDenied = false

    public init(client: NotificationCenterClient = UserNotificationCenterClient(), log: LogSink) {
        self.client = client
        self.log = log
    }

    public func sync(wanted: [ScheduledNotification], onDenied: @escaping @MainActor (String) -> Void) {
        // Never touch UNUserNotificationCenter at launch or idle when no timer has ever run.
        if wanted.isEmpty && !hasTouchedCenter { return }
        hasTouchedCenter = true
        pendingSync = (wanted, onDenied)
        if syncTask == nil {
            syncTask = Task { @MainActor [weak self] in
                await self?.drainSyncs()
            }
        }
    }

    public func playFallbackSound() {
        client.playSound(named: Self.fallbackSoundName)
    }

    public func postIfAuthorized(title: String, body: String, onFallback: @escaping @MainActor () -> Void) {
        Task { @MainActor [client, log] in
            let auth = await client.authorizationStatus()
            guard auth == .authorized else {
                onFallback()
                return
            }
            let item = ScheduledNotification(
                identifier: "flash.notice.\(UUID().uuidString)",
                timerID: 0,
                title: title,
                body: body,
                fireInSeconds: 0.1)
            await client.add(item)
            log.write(.info, "notify immediate posted=1")
        }
    }

    private func drainSyncs() async {
        while let next = pendingSync {
            pendingSync = nil
            await reconcile(wanted: next.wanted, onDenied: next.onDenied)
        }
        syncTask = nil
    }

    private func reconcile(wanted: [ScheduledNotification], onDenied: @escaping @MainActor (String) -> Void) async {
        var auth = await client.authorizationStatus()
        if !wanted.isEmpty && auth == .notDetermined {
            let granted = await client.requestAuthorization()
            auth = granted ? .authorized : .denied
        }
        isDenied = (auth == .denied)
        let existing = await client.pendingIdentifiers().filter { $0.hasPrefix(Self.identifierPrefix) }
        let wantedIDs = Set(wanted.map(\.identifier))
        let toRemove = existing.filter { !wantedIDs.contains($0) }
        if !toRemove.isEmpty {
            client.removePending(identifiers: toRemove)
        }
        var scheduledCount = 0
        if auth == .authorized {
            lastDeniedNotifiedIDs.removeAll()
            for item in wanted {
                await client.add(item)
                scheduledCount += 1
            }
        } else if auth == .denied {
            if !wantedIDs.isEmpty && !wantedIDs.isSubset(of: lastDeniedNotifiedIDs) {
                onDenied(Self.deniedStatusText)
            }
            lastDeniedNotifiedIDs = wantedIDs
        } else {
            lastDeniedNotifiedIDs.removeAll()
        }
        log.write(.info, "notify auth=\(auth) scheduled=\(scheduledCount) removed=\(toRemove.count)")
    }

    public func notifyNow(identifier: String, title: String, body: String) {
        Task { [weak self] in
            guard let self else { return }
            let auth = await self.client.authorizationStatus()
            guard auth == .authorized else { return }
            await self.client.addImmediate(identifier: identifier, title: title, body: body)
            self.log.write(.info, "store notify kind=1")
        }
    }

    public func requestStoreAuthorizationIfNeeded() {
        Task { [weak self] in
            guard let self else { return }
            let auth = await self.client.authorizationStatus()
            if auth == .notDetermined {
                let granted = await self.client.requestAuthorization()
                self.isDenied = !granted
            }
        }
    }
}

/// Recording twin for `--system-runner record`: writes `notify schedule` / `notify remove` to the
/// timing file and never touches `UNUserNotificationCenter`.
@MainActor
public final class RecordingNotifier: Notifier {
    private let probe: TimingProbe
    private var scheduled: [String: UInt64] = [:]

    public init(probe: TimingProbe) {
        self.probe = probe
    }

    public func sync(wanted: [ScheduledNotification], onDenied: @escaping @MainActor (String) -> Void) {
        let wantedIDs = Set(wanted.map(\.identifier))
        for (ident, timerID) in scheduled where !wantedIDs.contains(ident) {
            probe.write("notify remove id=\(timerID)")
            scheduled.removeValue(forKey: ident)
        }
        for item in wanted {
            if scheduled[item.identifier] == nil {
                let seconds = Int(item.fireInSeconds.rounded())
                probe.write("notify schedule id=\(item.timerID) in_s=\(seconds)")
                scheduled[item.identifier] = item.timerID
            }
        }
    }

    public func playFallbackSound() {}

    public func postIfAuthorized(title: String, body: String, onFallback: @escaping @MainActor () -> Void) {
        onFallback()
    }

    public func notifyNow(identifier: String, title: String, body: String) {
        probe.write("notify now kind=store")
    }

    public func requestStoreAuthorizationIfNeeded() {
        probe.write("notify auth kind=store")
    }
}
