import CoreGraphics
import Foundation

/// One configured world clock city backed by a real IANA timezone identifier.
public struct WorldClockCity: Equatable, Sendable {
    public let code: String
    public let cityName: String
    public let timeZoneID: String

    public init(code: String, cityName: String, timeZoneID: String) {
        self.code = code
        self.cityName = cityName
        self.timeZoneID = timeZoneID
    }

    public static let istanbul = WorldClockCity(code: "IST", cityName: "Istanbul", timeZoneID: "Europe/Istanbul")
    public static let london = WorldClockCity(code: "LON", cityName: "London", timeZoneID: "Europe/London")
    public static let berlin = WorldClockCity(code: "BER", cityName: "Berlin", timeZoneID: "Europe/Berlin")
    public static let newYork = WorldClockCity(code: "NYC", cityName: "New York", timeZoneID: "America/New_York")
    public static let sanFrancisco = WorldClockCity(
        code: "SFO",
        cityName: "San Francisco",
        timeZoneID: "America/Los_Angeles"
    )
    public static let singapore = WorldClockCity(code: "SIN", cityName: "Singapore", timeZoneID: "Asia/Singapore")
    public static let tokyo = WorldClockCity(code: "TYO", cityName: "Tokyo", timeZoneID: "Asia/Tokyo")
    public static let sydney = WorldClockCity(code: "SYD", cityName: "Sydney", timeZoneID: "Australia/Sydney")
}

/// Three ready-made distributed team timezone profiles.
public enum WorldClockPreset: String, Equatable, Sendable, CaseIterable {
    case globalRemote = "global_remote"
    case europeUS = "europe_us"
    case istanbulAPAC = "istanbul_apac"

    /// Human-readable preset title shown in the strip and menu bar.
    public var title: String {
        switch self {
        case .globalRemote: "Global Remote"
        case .europeUS: "Europe + US"
        case .istanbulAPAC: "Istanbul + APAC"
        }
    }

    /// Ordered cities for this team profile (at most `WorldClockMetrics.maxCities`).
    public var cities: [WorldClockCity] {
        switch self {
        case .globalRemote:
            [.istanbul, .london, .newYork, .sanFrancisco]
        case .europeUS:
            [.istanbul, .berlin, .london, .newYork]
        case .istanbulAPAC:
            [.istanbul, .singapore, .tokyo, .sydney]
        }
    }
}

/// Evaluated live or scrubbed clock readout for one city.
public struct WorldClockCityState: Equatable, Sendable {
    public let city: WorldClockCity
    public let formattedTime: String
    public let dayDeltaBadge: String
    public let utcOffsetLabel: String
    public let isWorkingHours: Bool
    public let hour24: Int
    public let minute: Int

    public init(
        city: WorldClockCity,
        formattedTime: String,
        dayDeltaBadge: String,
        utcOffsetLabel: String,
        isWorkingHours: Bool,
        hour24: Int,
        minute: Int
    ) {
        self.city = city
        self.formattedTime = formattedTime
        self.dayDeltaBadge = dayDeltaBadge
        self.utcOffsetLabel = utcOffsetLabel
        self.isWorkingHours = isWorkingHours
        self.hour24 = hour24
        self.minute = minute
    }
}

/// Immutable state snapshot pushed to the floating strip HUD and `AppModel`.
public struct WorldClockSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let preset: WorldClockPreset
    public let cities: [WorldClockCityState]
    public let scrubOffsetMinutes: Int
    public let scrubLabel: String
    public let is24Hour: Bool
    public let allInWorkingHours: Bool

    public init(
        isShown: Bool,
        preset: WorldClockPreset,
        cities: [WorldClockCityState],
        scrubOffsetMinutes: Int,
        scrubLabel: String,
        is24Hour: Bool,
        allInWorkingHours: Bool
    ) {
        self.isShown = isShown
        self.preset = preset
        self.cities = cities
        self.scrubOffsetMinutes = scrubOffsetMinutes
        self.scrubLabel = scrubLabel
        self.is24Hour = is24Hour
        self.allInWorkingHours = allInWorkingHours
    }
}

/// Platform driver seam for the floating world clock strip and active-only refresh timer.
@MainActor
public protocol WorldClockDriver: AnyObject {
    var isShown: Bool { get }
    var hasRefreshTimer: Bool { get }
    var onScrubMinutes: (@MainActor (Int) -> Void)? { get set }
    var onResetScrub: (@MainActor () -> Void)? { get set }
    var onToggle24Hour: (@MainActor () -> Void)? { get set }
    var onCyclePreset: (@MainActor () -> Void)? { get set }
    var onCopyTimes: (@MainActor () -> Void)? { get set }
    var onRefreshTick: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: WorldClockSnapshot)
    func hide()
    func tearDown()
}

/// Pure Swift world clock and meeting timezone scrubber engine using real IANA `TimeZone` DST data.
@MainActor
public final class WorldClockModel {
    public private(set) var preset: WorldClockPreset = .globalRemote
    public private(set) var cities: [WorldClockCity] = WorldClockPreset.globalRemote.cities
    public private(set) var scrubOffsetMinutes = 0
    public private(set) var is24Hour = true

    public init() {}

    /// Concise status summary for the menu bar.
    public var summaryText: String {
        if scrubOffsetMinutes == 0 {
            return "World Clock \u{00B7} \(preset.title)"
        }
        return "World Clock \u{00B7} \(preset.title) \u{00B7} \(Self.formatScrubLabel(minutes: scrubOffsetMinutes))"
    }

    /// Clamps meeting scrubber offset strictly into `-720...720` minutes (`-12h...+12h`).
    public nonisolated static func clampScrubMinutes(_ minutes: Int) -> Int {
        min(
            max(minutes, WorldClockMetrics.minScrubMinutes),
            WorldClockMetrics.maxScrubMinutes
        )
    }

    /// Clamps and snaps scrubber offset to `15`-minute increments within `-720...720` minutes.
    public nonisolated static func snapScrubMinutes(_ minutes: Int) -> Int {
        let clamped = clampScrubMinutes(minutes)
        let steps = Int((Double(clamped) / WorldClockMetrics.scrubStepDouble).rounded())
        return clampScrubMinutes(steps * WorldClockMetrics.scrubStepMinutes)
    }

    /// Formats a scrubber offset (e.g. `"Now"`, `"+2h 30m"`, `"-4h"`, `"+15m"`).
    public nonisolated static func formatScrubLabel(minutes: Int) -> String {
        let clamped = clampScrubMinutes(minutes)
        if clamped == 0 {
            return "Now"
        }
        let sign = clamped > 0 ? "+" : "-"
        let absMinutes = abs(clamped)
        let hours = absMinutes / WorldClockMetrics.minutesPerHour
        let rem = absMinutes % WorldClockMetrics.minutesPerHour
        if hours > 0, rem > 0 {
            return "\(sign)\(hours)h \(rem)m"
        }
        if hours > 0 {
            return "\(sign)\(hours)h"
        }
        return "\(sign)\(rem)m"
    }

    /// Formats a UTC offset in seconds (e.g. `"UTC+3"`, `"UTC-4"`, `"UTC+5:30"`).
    public nonisolated static func formatUtcOffset(seconds: Int) -> String {
        let sign = seconds >= 0 ? "+" : "-"
        let absSeconds = abs(seconds)
        let hours = absSeconds / WorldClockMetrics.secondsPerHour
        let minutes = (absSeconds % WorldClockMetrics.secondsPerHour) / WorldClockMetrics.minutesPerHour
        if minutes == 0 {
            return "UTC\(sign)\(hours)"
        }
        let minText = minutes < 10 ? "0\(minutes)" : "\(minutes)"
        return "UTC\(sign)\(hours):\(minText)"
    }

    /// Formats an hour (`0...23`) and minute (`0...59`) in `24h` or `12h` format.
    public nonisolated static func formatClockTime(hour24: Int, minute: Int, is24Hour: Bool) -> String {
        let minText = minute < 10 ? "0\(minute)" : "\(minute)"
        if is24Hour {
            let hourText = hour24 < 10 ? "0\(hour24)" : "\(hour24)"
            return "\(hourText):\(minText)"
        }
        let suffix = hour24 >= WorldClockMetrics.noonHour ? "PM" : "AM"
        let mod = hour24 % WorldClockMetrics.noonHour
        let displayHour = mod == 0 ? WorldClockMetrics.noonHour : mod
        return "\(displayHour):\(minText) \(suffix)"
    }

    /// Evaluates one `WorldClockCity` at `date` using real IANA `TimeZone` rules and `referenceTimeZone`
    /// for `+1d`/`-1d` day-boundary badges.
    public nonisolated static func evaluateCity(
        _ city: WorldClockCity,
        at date: Date,
        referenceTimeZone: TimeZone,
        is24Hour: Bool
    ) -> WorldClockCityState {
        let tz = TimeZone(identifier: city.timeZoneID) ?? .gmt
        var cityCal = Calendar(identifier: .gregorian)
        cityCal.timeZone = tz
        let comps = cityCal.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        let hour = comps.hour ?? 0
        let minute = comps.minute ?? 0

        var refCal = Calendar(identifier: .gregorian)
        refCal.timeZone = referenceTimeZone
        let refComps = refCal.dateComponents([.year, .month, .day], from: date)

        let dayDelta = calendarDayDelta(from: refComps, to: comps)
        let dayBadge: String
        if dayDelta > 0 {
            dayBadge = "+\(dayDelta)d"
        } else if dayDelta < 0 {
            dayBadge = "\(dayDelta)d"
        } else {
            dayBadge = ""
        }

        let isWorking = hour >= WorldClockMetrics.workStartHour && hour < WorldClockMetrics.workEndHour
        let offsetSeconds = tz.secondsFromGMT(for: date)
        return WorldClockCityState(
            city: city,
            formattedTime: formatClockTime(hour24: hour, minute: minute, is24Hour: is24Hour),
            dayDeltaBadge: dayBadge,
            utcOffsetLabel: formatUtcOffset(seconds: offsetSeconds),
            isWorkingHours: isWorking,
            hour24: hour,
            minute: minute
        )
    }

    /// Formats a clean team schedule summary suitable for pasting into chat or email.
    public nonisolated static func formatClipboardSummary(_ snapshot: WorldClockSnapshot) -> String {
        var lines: [String] = []
        let headerSuffix = snapshot.allInWorkingHours ? " \u{00B7} All Working" : ""
        lines.append(
            "World Clock (\(snapshot.preset.title) \u{00B7} \(snapshot.scrubLabel)\(headerSuffix))"
        )
        for item in snapshot.cities {
            let dayPart = item.dayDeltaBadge.isEmpty ? "" : " (\(item.dayDeltaBadge))"
            let workPart = item.isWorkingHours ? " [Work]" : ""
            lines.append(
                "\(item.city.code) (\(item.city.cityName)): \(item.formattedTime)\(dayPart) \(item.utcOffsetLabel)\(workPart)"
            )
        }
        return lines.joined(separator: "\n") + "\n"
    }

    /// Computes a top-center docked AppKit frame inside `visibleFrame`.
    public static func topCenterFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            WorldClockMetrics.panelWidth,
            max(visibleFrame.width - WorldClockMetrics.screenMargin, WorldClockMetrics.minPanelWidth)
        )
        let height = WorldClockMetrics.panelHeight
        let x =
            (visibleFrame.minX + ((visibleFrame.width - width) / WorldClockMetrics.halfDivisor)).rounded()
        let y = (visibleFrame.maxY - height - WorldClockMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height)
    }

    /// Applies one of the 3 distributed team presets (up to 6 cities).
    public func selectPreset(_ newPreset: WorldClockPreset) {
        preset = newPreset
        cities = Array(newPreset.cities.prefix(WorldClockMetrics.maxCities))
    }

    /// Cycles `.globalRemote -> .europeUS -> .istanbulAPAC -> .globalRemote`.
    @discardableResult
    public func cyclePreset() -> WorldClockPreset {
        let all = WorldClockPreset.allCases
        let nextIndex = ((all.firstIndex(of: preset) ?? 0) + 1) % all.count
        selectPreset(all[nextIndex])
        return preset
    }

    /// Replaces the city list explicitly, enforcing the maximum of 6 cities.
    public func setCities(_ newCities: [WorldClockCity]) {
        cities = Array(newCities.prefix(WorldClockMetrics.maxCities))
    }

    /// Sets the meeting scrubber offset clamped strictly into `-720...720` minutes.
    @discardableResult
    public func setScrubOffsetMinutes(_ minutes: Int, snapToStep: Bool = false) -> Int {
        scrubOffsetMinutes = snapToStep ? Self.snapScrubMinutes(minutes) : Self.clampScrubMinutes(minutes)
        return scrubOffsetMinutes
    }

    /// Resets the meeting scrubber back to live current time (`0` minutes).
    public func resetScrub() {
        scrubOffsetMinutes = 0
    }

    /// Toggles between 24-hour and 12-hour clock display.
    @discardableResult
    public func toggle24Hour() -> Bool {
        is24Hour.toggle()
        return is24Hour
    }

    /// Builds an immutable snapshot evaluated at `now + scrubOffsetMinutes`.
    public func snapshot(
        isShown: Bool,
        now: Date = Date(),
        referenceTimeZone: TimeZone = .current
    ) -> WorldClockSnapshot {
        let effectiveDate = now.addingTimeInterval(
            Double(scrubOffsetMinutes) * WorldClockMetrics.secondsPerMinuteDouble
        )
        let evaluated = cities.prefix(WorldClockMetrics.maxCities).map { city in
            Self.evaluateCity(
                city,
                at: effectiveDate,
                referenceTimeZone: referenceTimeZone,
                is24Hour: is24Hour
            )
        }
        let allWorking = !evaluated.isEmpty && evaluated.allSatisfy(\.isWorkingHours)
        return WorldClockSnapshot(
            isShown: isShown,
            preset: preset,
            cities: evaluated,
            scrubOffsetMinutes: scrubOffsetMinutes,
            scrubLabel: Self.formatScrubLabel(minutes: scrubOffsetMinutes),
            is24Hour: is24Hour,
            allInWorkingHours: allWorking
        )
    }

    private nonisolated static func calendarDayDelta(
        from ref: DateComponents,
        to target: DateComponents
    ) -> Int {
        var utc = Calendar(identifier: .gregorian)
        utc.timeZone = .gmt
        let refMid = utc.date(from: DateComponents(year: ref.year, month: ref.month, day: ref.day))
        let targetMid = utc.date(from: DateComponents(year: target.year, month: target.month, day: target.day))
        guard let refMid, let targetMid else { return 0 }
        return utc.dateComponents([.day], from: refMid, to: targetMid).day ?? 0
    }
}
