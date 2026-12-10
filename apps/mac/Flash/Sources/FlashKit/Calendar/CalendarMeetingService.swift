import FlashCore
import Foundation

/// Recognized video-conferencing service derived from a validated HTTPS join URL.
public enum CalendarMeetingService: String, Equatable, Sendable {
    case googleMeet = "Google Meet"
    case zoom = "Zoom"
    case teams = "Teams"
    case webex = "Webex"
    case generic = "Meeting"

    public var joinButtonTitle: String {
        switch self {
        case .generic: return "Join Meeting"
        default: return "Join \(rawValue)"
        }
    }

    public var symbolName: String {
        switch self {
        case .googleMeet, .zoom, .teams, .webex: return "video.fill"
        case .generic: return "link"
        }
    }

    /// Classifies an HTTPS meeting URL by its host.
    public static func classify(urlString: String) -> CalendarMeetingService {
        guard let url = URL(string: urlString), url.scheme == "https",
            let host = url.host?.lowercased()
        else { return .generic }
        if host == "meet.google.com" { return .googleMeet }
        if host == "zoom.us" || host.hasSuffix(".zoom.us") { return .zoom }
        if host == "teams.microsoft.com" || host == "teams.live.com" { return .teams }
        if host == "webex.com" || host.hasSuffix(".webex.com") { return .webex }
        return .generic
    }
}

/// Curated quick-pick secondary timezone presets for Notion Calendar-style multi-timezone gutters.
public struct CalendarTimeZonePreset: Identifiable, Equatable, Sendable {
    public let id: String
    public let shortCode: String
    public let label: String

    public static let all: [CalendarTimeZonePreset] = [
        CalendarTimeZonePreset(id: "UTC", shortCode: "UTC", label: "UTC"),
        CalendarTimeZonePreset(id: "America/New_York", shortCode: "NYC", label: "New York"),
        CalendarTimeZonePreset(id: "America/Los_Angeles", shortCode: "SFO", label: "San Francisco"),
        CalendarTimeZonePreset(id: "Europe/London", shortCode: "LON", label: "London"),
        CalendarTimeZonePreset(id: "Europe/Berlin", shortCode: "BER", label: "Berlin"),
        CalendarTimeZonePreset(id: "Europe/Istanbul", shortCode: "IST", label: "Istanbul"),
        CalendarTimeZonePreset(id: "Asia/Dubai", shortCode: "DXB", label: "Dubai"),
        CalendarTimeZonePreset(id: "Asia/Tokyo", shortCode: "TYO", label: "Tokyo"),
    ]

    public static func shortCode(for identifier: String) -> String {
        if let preset = all.first(where: { $0.id == identifier }) {
            return preset.shortCode
        }
        guard let tz = TimeZone(identifier: identifier) else { return "TZ" }
        return tz.abbreviation() ?? "TZ"
    }
}

/// Pure helpers for 15-minute grid snapping, duration formatting, secondary timezone labels,
/// and Markdown meeting note generation.
public enum CalendarCraftHelpers {
    public static let snapMinutes: Int = 15
    public static let defaultDragMinutes: Int = 30
    private static let minutesPerHour = 60
    private static let minutesPerDay = 1440

    /// Snaps a vertical point offset inside a day column to 15-minute increments (`0...1440`).
    public static func snappedMinutes(forY y: CGFloat, hourHeight: CGFloat) -> Int {
        guard hourHeight > 0 else { return 0 }
        let rawMinutes = Double(y / hourHeight) * Double(minutesPerHour)
        let snapped = Int((rawMinutes / Double(snapMinutes)).rounded()) * snapMinutes
        return min(max(0, snapped), minutesPerDay)
    }

    /// Clamps a dragged `[startMin, endMin]` interval to at least 15 minutes inside `[0, 1440]`.
    public static func normalizedDragInterval(anchorMin: Int, currentMin: Int) -> (startMin: Int, endMin: Int) {
        let lo = min(max(0, min(anchorMin, currentMin)), minutesPerDay - snapMinutes)
        let rawHi = max(anchorMin, currentMin)
        let hi = min(max(lo + snapMinutes, rawHi), minutesPerDay)
        return (lo, hi)
    }

    /// Computes a 15-minute snapped end minute when dragging an event's bottom resize handle.
    public static func snappedResizeEndMinutes(
        translationHeight: CGFloat,
        hourHeight: CGFloat,
        startMin: Int,
        baseEndMin: Int
    ) -> Int {
        guard hourHeight > 0 else { return baseEndMin }
        let deltaMin =
            Int((Double(translationHeight / hourHeight) * Double(minutesPerHour) / Double(snapMinutes)).rounded())
            * snapMinutes
        return min(minutesPerDay, max(startMin + snapMinutes, baseEndMin + deltaMin))
    }

    /// Formats a compact relative timing badge (`"Now · 12m left"` or `"In 5m"`).
    public static func relativeTimingBadge(for event: CalendarEventRecord, nowSeconds: Int64) -> String {
        let remaining = event.startSeconds - nowSeconds
        let secsPerMin: Int64 = 60
        let bias: Int64 = 59
        if remaining <= 0 {
            let leftMins = max(1, (event.endSeconds - nowSeconds + bias) / secsPerMin)
            return "Now · \(leftMins)m left"
        }
        let mins = max(1, (remaining + bias) / secsPerMin)
        return "In \(mins)m"
    }

    /// Computes seconds until the next wall-clock minute boundary (for live countdown refresh).
    public static func secondsUntilNextMinute(from date: Date) -> TimeInterval {
        let sec = date.timeIntervalSince1970
        let mod = sec.truncatingRemainder(dividingBy: Double(minutesPerHour))
        return max(1.0, Double(minutesPerHour) - mod)
    }

    /// Formats a minute-of-day integer (`0...1440`) as `HH:mm`.
    public static func formatMinuteOfDay(_ minute: Int) -> String {
        let clamped = min(max(0, minute), minutesPerDay)
        let h = (clamped / minutesPerHour) % 24
        let m = clamped % minutesPerHour
        return String(format: "%02d:%02d", h, m)
    }

    /// Formats an hour label for a secondary timezone anchored to `referenceDay`.
    public static func secondaryHourLabel(
        hour: Int,
        referenceDay: Date,
        localCalendar: Calendar,
        secondaryTimeZone: TimeZone
    ) -> String {
        let dayStart = localCalendar.startOfDay(for: referenceDay)
        guard let instant = localCalendar.date(byAdding: .hour, value: hour, to: dayStart) else {
            return ""
        }
        let fmt = DateFormatter()
        fmt.timeZone = secondaryTimeZone
        fmt.dateFormat = "HH:mm"
        return fmt.string(from: instant)
    }

    /// Formats a full date + time range + human duration line for the inspector header.
    public static func inspectorScheduleLine(
        for event: CalendarEventRecord,
        calendar: Calendar,
        timeZoneOverride: TimeZone? = nil
    ) -> String {
        if event.isAllDay {
            return "All day · \(event.startDate)"
        }
        let tz = timeZoneOverride ?? calendar.timeZone
        let start = Date(timeIntervalSince1970: TimeInterval(event.startSeconds))
        let end = Date(timeIntervalSince1970: TimeInterval(event.endSeconds))

        let dayFmt = DateFormatter()
        dayFmt.calendar = calendar
        dayFmt.timeZone = tz
        dayFmt.setLocalizedDateFormatFromTemplate("EEE, MMM d")

        let timeFmt = DateFormatter()
        timeFmt.calendar = calendar
        timeFmt.timeZone = tz
        timeFmt.dateStyle = .none
        timeFmt.timeStyle = .short

        let mins = max(0, Int((event.endSeconds - event.startSeconds) / 60))
        let durText = formatDuration(minutes: mins)
        if let tzOverride = timeZoneOverride {
            let abbr = tzOverride.abbreviation(for: start) ?? tzOverride.identifier
            return "\(timeFmt.string(from: start)) – \(timeFmt.string(from: end)) (\(abbr))"
        }
        return
            "\(dayFmt.string(from: start)) · \(timeFmt.string(from: start)) – \(timeFmt.string(from: end)) · \(durText)"
    }

    public static func formatDuration(minutes: Int) -> String {
        if minutes < 60 { return "\(max(1, minutes))m" }
        let h = minutes / 60
        let m = minutes % 60
        return m == 0 ? "\(h)h" : "\(h)h \(m)m"
    }

    /// Builds a clean Markdown meeting note template ready for Flash Notes.
    public static func meetingNoteTemplate(for event: CalendarEventRecord, calendar: Calendar) -> (
        title: String, body: String
    ) {
        let baseTitle = event.title.isEmpty ? "Meeting Notes" : event.title
        let dateStr: String
        if event.isAllDay {
            dateStr = event.startDate
        } else {
            let start = Date(timeIntervalSince1970: TimeInterval(event.startSeconds))
            dateStr = CalendarLayoutMath.ymdString(for: start, calendar: calendar)
        }
        let noteTitle = "\(baseTitle) (\(dateStr))"

        var lines: [String] = []
        lines.append("# \(baseTitle)")
        lines.append("")
        lines.append("- **When:** \(inspectorScheduleLine(for: event, calendar: calendar))")
        if !event.calendarName.isEmpty {
            lines.append("- **Calendar:** \(event.calendarName)")
        }
        if !event.location.isEmpty {
            lines.append("- **Location:** \(event.location)")
        }
        if event.hasJoinURL {
            let service = CalendarMeetingService.classify(urlString: event.joinURL)
            lines.append("- **Link:** [\(service.joinButtonTitle)](\(event.joinURL))")
        }
        if !event.notes.isEmpty {
            lines.append("")
            lines.append("## Details")
            lines.append(event.notes)
        }
        lines.append("")
        lines.append("## Agenda")
        lines.append("- ")
        lines.append("")
        lines.append("## Action Items")
        lines.append("- [ ] ")
        return (noteTitle, lines.joined(separator: "\n"))
    }
}
