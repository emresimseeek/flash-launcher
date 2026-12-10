import AppKit
import FlashCore
import Foundation

/// Single reconcile point for timers, pomodoro, and keep awake: lines up OS notifications, the
/// keep-awake power assertion, the transient menu-bar status item, and one minute-aligned wake.
@MainActor
public final class TimerReconciler {
    public static let statusItemKey = "timers"
    /// Minute-boundary countdown text is insensitive to a 1 s batching window.
    public static let wakeTolerance: Duration = .seconds(1)

    private let core: CoreClient
    private let notifier: Notifier
    private let keepAwake: KeepAwakeController
    private let statusHost: StatusItemHost
    private let scheduler: Scheduler
    private let probe: TimingProbe?
    private let nowMs: @MainActor () -> Int64
    private let openTimersLabel: String

    public var onStatus: (@MainActor (String) -> Void)?
    public var onOpenTimers: (@MainActor () -> Void)?
    public var onTimerSnapshot: (@MainActor (MenuTimerSnapshot?) -> Void)?

    private var wakeWork: (any ScheduledWork)?
    private var knownAlerts: [UInt64: Int64] = [:]
    private var menuTargets: [MenuActionTarget] = []

    private static let millisecondsPerSecond: Int64 = 1_000
    private static let ceilRoundPadMs: Int64 = 999

    public init(
        core: CoreClient,
        notifier: Notifier,
        keepAwake: KeepAwakeController,
        statusHost: StatusItemHost,
        scheduler: Scheduler,
        probe: TimingProbe? = nil,
        openTimersLabel: String = "Timers",
        nowMs: (@MainActor () -> Int64)? = nil
    ) {
        self.core = core
        self.notifier = notifier
        self.keepAwake = keepAwake
        self.statusHost = statusHost
        self.scheduler = scheduler
        self.probe = probe
        self.openTimersLabel = openTimersLabel
        self.nowMs =
            nowMs
            ?? {
                Int64(Date().timeIntervalSince1970 * Double(TimerReconciler.millisecondsPerSecond))
            }
    }

    /// Re-reads `core.timerList()` and reconciles notifications, keep awake, status item, and wake.
    public func reconcile() {
        let items = (try? core.timerList()) ?? []
        let now = nowMs()
        syncNotifications(items: items, now: now)
        syncKeepAwake(items: items, now: now)
        syncStatusItem(items: items)
        publishSnapshot(items: items)
        scheduleNextWake(items: items, now: now)
    }

    /// Toggles pause/resume (or stop for keep-awake) on the timer matching `id`.
    public func toggleTimer(id: UInt64) {
        let items = (try? core.timerList()) ?? []
        guard let item = items.first(where: { $0.id == id }) else { return }
        let edit: TimerEdit =
            item.kind == .keepAwake
            ? .stop
            : (item.state == .paused ? .resume : .pause)
        applyEdit(id: item.id, edit: edit)
    }

    private func publishSnapshot(items: [TimerRecord]) {
        guard let lead = items.first(where: { $0.state == .running }) ?? items.first else {
            onTimerSnapshot?(nil)
            return
        }
        let remaining: String
        if lead.kind == .keepAwake {
            remaining = lead.subtitle
        } else if lead.state == .running {
            remaining = "\(lead.shortText) remaining"
        } else {
            remaining = lead.subtitle.isEmpty ? "Paused" : lead.subtitle
        }
        let verb = lead.primaryVerb.isEmpty ? (lead.state == .paused ? "Resume" : "Pause") : lead.primaryVerb
        onTimerSnapshot?(
            MenuTimerSnapshot(
                id: lead.id,
                title: lead.title,
                remainingText: remaining,
                isRunning: lead.state == .running,
                primaryVerb: verb
            )
        )
    }

    /// Releases keep awake and cancels any pending wake on app quit.
    public func shutdown() {
        wakeWork?.cancel()
        wakeWork = nil
        keepAwake.releaseAll()
        statusHost.hide(key: Self.statusItemKey)
    }

    private func syncNotifications(items: [TimerRecord], now: Int64) {
        var wanted: [ScheduledNotification] = []
        var activeAlerts: [UInt64: Int64] = [:]
        for item in items {
            guard item.state == .running, !item.alertTitle.isEmpty, item.endsAtMs > now else { continue }
            activeAlerts[item.id] = item.endsAtMs
            let fireIn = Double(item.endsAtMs - now) / Double(Self.millisecondsPerSecond)
            let ident = "\(SystemNotifier.identifierPrefix)\(item.id).\(item.endsAtMs)"
            wanted.append(
                ScheduledNotification(
                    identifier: ident,
                    timerID: item.id,
                    title: item.alertTitle,
                    body: item.alertBody,
                    fireInSeconds: fireIn
                )
            )
        }
        // Play the local fallback sound while notifications are denied only when a previously
        // running alert's deadline actually elapsed (covers finished timers and pomodoro phase
        // boundaries, without firing on pause or cancel before the deadline).
        if let sys = notifier as? SystemNotifier, sys.isDenied {
            let elapsed = knownAlerts.contains { prevID, prevEndMs in
                now >= prevEndMs && activeAlerts[prevID] != prevEndMs
            }
            if elapsed {
                notifier.playFallbackSound()
            }
        }
        knownAlerts = activeAlerts
        notifier.sync(wanted: wanted) { [weak self] message in
            self?.onStatus?(message)
        }
    }

    private func syncKeepAwake(items: [TimerRecord], now: Int64) {
        guard let ka = items.first(where: { $0.kind == .keepAwake }) else {
            keepAwake.apply(active: false, keepDisplay: false, timeoutSeconds: nil)
            return
        }
        let remainingMs = ka.endsAtMs - now
        let timeoutSec: Int? =
            ka.endsAtMs > 0
            ? max(1, Int((remainingMs + Self.ceilRoundPadMs) / Self.millisecondsPerSecond))
            : nil
        keepAwake.apply(active: true, keepDisplay: ka.keepDisplay, timeoutSeconds: timeoutSec)
    }

    private func syncStatusItem(items: [TimerRecord]) {
        guard !items.isEmpty else {
            statusHost.hide(key: Self.statusItemKey)
            menuTargets.removeAll()
            return
        }
        let lead = items.first(where: { $0.state == .running }) ?? items[0]
        let title = lead.state == .running ? lead.shortText : "Paused"
        let symbol = CommandSymbols.symbol(forIconKey: lead.iconKey)
        let image = CommandSymbols.image(symbol: symbol, description: lead.title)
        let menu = buildMenu(items: items)
        statusHost.show(key: Self.statusItemKey, title: title, image: image, menu: menu)
    }

    private func buildMenu(items: [TimerRecord]) -> NSMenu {
        menuTargets.removeAll()
        let menu = NSMenu()
        for (index, item) in items.enumerated() {
            if index > 0 { menu.addItem(.separator()) }
            let header = NSMenuItem(title: "\(item.title): \(item.subtitle)", action: nil, keyEquivalent: "")
            header.isEnabled = false
            menu.addItem(header)

            if !item.primaryVerb.isEmpty {
                let edit: TimerEdit =
                    item.kind == .keepAwake
                    ? .stop
                    : (item.state == .paused ? .resume : .pause)
                menu.addItem(
                    makeActionItem(title: item.primaryVerb) { [weak self] in
                        self?.applyEdit(id: item.id, edit: edit)
                    })
            }
            if !item.stopVerb.isEmpty && item.stopVerb != item.primaryVerb {
                menu.addItem(
                    makeActionItem(title: item.stopVerb) { [weak self] in
                        self?.applyEdit(id: item.id, edit: .stop)
                    })
            }
            if !item.skipVerb.isEmpty {
                menu.addItem(
                    makeActionItem(title: item.skipVerb) { [weak self] in
                        self?.applyEdit(id: item.id, edit: .skip)
                    })
            }
        }
        menu.addItem(.separator())
        menu.addItem(
            makeActionItem(title: openTimersLabel) { [weak self] in
                self?.onOpenTimers?()
            })
        return menu
    }

    private func makeActionItem(title: String, action: @escaping @MainActor () -> Void) -> NSMenuItem {
        let target = MenuActionTarget(action)
        menuTargets.append(target)
        let item = NSMenuItem(title: title, action: #selector(MenuActionTarget.invoke), keyEquivalent: "")
        item.target = target
        return item
    }

    private func applyEdit(id: UInt64, edit: TimerEdit) {
        _ = try? core.editTimer(id: id, edit: edit)
        reconcile()
    }

    private func scheduleNextWake(items: [TimerRecord], now: Int64) {
        wakeWork?.cancel()
        wakeWork = nil
        var soonestMs: Int64?
        for item in items where item.state == .running && item.endsAtMs > now {
            let remaining = item.endsAtMs - now
            // Next minute boundary for countdown text, or exact end if under 1 minute.
            let nextTick: Int64
            if remaining <= 60_000 {
                nextTick = remaining
            } else {
                let mod = remaining % 60_000
                nextTick = mod == 0 ? 60_000 : mod
            }
            let candidate = min(remaining, nextTick)
            if let cur = soonestMs {
                soonestMs = min(cur, candidate)
            } else {
                soonestMs = candidate
            }
        }
        guard let delayMs = soonestMs else { return }
        let delay = Duration.milliseconds(max(delayMs, 100))
        wakeWork = scheduler.schedule(after: delay, tolerance: Self.wakeTolerance) { [weak self] in
            guard let self else { return }
            self.probe?.write("timers wake")
            self.reconcile()
        }
    }
}

@MainActor
private final class MenuActionTarget: NSObject {
    private let callback: @MainActor () -> Void

    init(_ callback: @escaping @MainActor () -> Void) {
        self.callback = callback
    }

    @objc func invoke() {
        callback()
    }
}
