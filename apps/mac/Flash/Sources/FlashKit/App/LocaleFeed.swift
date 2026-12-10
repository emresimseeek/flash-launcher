import AppKit
import FlashCore
import Foundation

/// System locale values forwarded to the core for date, time, and currency calculations.
public struct LocaleSnapshot: Sendable, Equatable {
    public var timeZoneIdentifier: String
    public var hourCycle: Locale.HourCycle
    public var currencyCode: String?

    public init(
        timeZoneIdentifier: String, hourCycle: Locale.HourCycle, currencyCode: String? = nil
    ) {
        self.timeZoneIdentifier = timeZoneIdentifier
        self.hourCycle = hourCycle
        self.currencyCode = currencyCode
    }
}

/// Sends the system IANA time zone and hour cycle to the core at start-up and on OS changes.
@MainActor
public final class LocaleFeed {
    private let core: any CoreClient
    private let center: NotificationCenter
    private let log: (any LogSink)?
    private let source: @MainActor () -> LocaleSnapshot
    private var observers: [NSObjectProtocol] = []
    private var sendCount: Int = 0

    public init(
        core: any CoreClient,
        notificationCenter: NotificationCenter = .default,
        log: (any LogSink)? = nil,
        source: @escaping @MainActor () -> LocaleSnapshot = LocaleFeed.systemSnapshot
    ) {
        self.core = core
        self.center = notificationCenter
        self.log = log
        self.source = source
    }

    /// Reads the live system time zone, hour cycle, and regional currency without caching.
    public static func systemSnapshot() -> LocaleSnapshot {
        let locale = Locale.autoupdatingCurrent
        return LocaleSnapshot(
            timeZoneIdentifier: TimeZone.autoupdatingCurrent.identifier,
            hourCycle: locale.hourCycle,
            currencyCode: locale.currency?.identifier
        )
    }

    /// Maps Foundation's four `Locale.HourCycle` cases to the core's `HourCycle`.
    public static func mapHourCycle(_ cycle: Locale.HourCycle) -> HourCycle {
        switch cycle {
        case .oneToTwelve, .zeroToEleven:
            return .twelve
        case .oneToTwentyFour, .zeroToTwentyThree:
            return .twentyFour
        @unknown default:
            return .unknown
        }
    }

    /// Sends the current locale once and starts observing system time-zone and locale changes.
    public func start() {
        stop()
        sendCurrent()
        let names: [NSNotification.Name] = [
            .NSSystemTimeZoneDidChange,
            NSLocale.currentLocaleDidChangeNotification,
        ]
        for name in names {
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.sendCurrent()
                }
            }
            observers.append(token)
        }
    }

    /// Removes notification observers.
    public func stop() {
        for token in observers {
            center.removeObserver(token)
        }
        observers.removeAll()
    }

    private func sendCurrent() {
        let snap = source()
        let cycle = Self.mapHourCycle(snap.hourCycle)
        let tz = snap.timeZoneIdentifier.isEmpty ? nil : snap.timeZoneIdentifier
        do {
            try core.setLocale(timeZone: tz, hourCycle: cycle, currency: snap.currencyCode)
            sendCount += 1
            // Count only; never log the time zone identifier.
            log?.write(.info, "locale sent count=\(sendCount)")
        } catch {
            log?.write(.warn, "locale send failed kind=\(error.kind)")
        }
        sendPluginEnv(snapshot: snap, cycle: cycle)
    }

    /// Pushes the current theme, locale, timezone, and hour cycle to external plugins (`ctx.env`).
    public func sendPluginEnv() {
        let snap = source()
        sendPluginEnv(snapshot: snap, cycle: Self.mapHourCycle(snap.hourCycle))
    }

    private func sendPluginEnv(snapshot snap: LocaleSnapshot, cycle: HourCycle) {
        let appearanceIsDark = NSApp?.effectiveAppearance.isDark ?? true
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: appearanceIsDark)
        let theme = isDark ? "dark" : "light"
        let localeTag = Locale.autoupdatingCurrent.identifier.replacingOccurrences(of: "_", with: "-")
        let tz = snap.timeZoneIdentifier.isEmpty ? "UTC" : snap.timeZoneIdentifier
        let hc = cycle == .twelve ? "12h" : "24h"
        do {
            try core.setPluginEnv(
                PluginEnv(theme: theme, locale: localeTag, timezone: tz, hourCycle: hc))
        } catch {
            log?.write(.warn, "plugin env send failed kind=\(error.kind)")
        }
    }
}
