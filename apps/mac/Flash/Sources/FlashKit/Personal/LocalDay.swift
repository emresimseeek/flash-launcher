import Foundation

/// Converts `Date` and `DateComponents` values into local civil days since 1970-01-01 and minutes of day.
public enum LocalDay {
    private static let yearsPerEra = 400
    private static let negativeEraRounding = 399
    private static let daysPerYear = 365
    private static let daysPerEra = 146_097
    private static let unixEpochOffsetDays = 719_468
    private static let monthDayScale = 153
    private static let marchMonthShift = 3
    private static let janFebMonthShift = 9
    private static let minutesPerHour = 60
    private static let maxMinuteOfDay = 1_439

    /// Proleptic Gregorian day count since 1970-01-01 using Howard Hinnant's civil-to-days formula.
    public static func daysFromEpoch(year: Int, month: Int, day: Int) -> Int32 {
        let adjustedYear = year - (month <= 2 ? 1 : 0)
        let eraNumerator = adjustedYear >= 0 ? adjustedYear : adjustedYear - negativeEraRounding
        let era = eraNumerator / yearsPerEra
        let yearOfEra = adjustedYear - era * yearsPerEra
        let shiftedMonth = month + (month > 2 ? -marchMonthShift : janFebMonthShift)
        let dayOfYear = (monthDayScale * shiftedMonth + 2) / 5 + day - 1
        let dayOfEra = yearOfEra * daysPerYear + yearOfEra / 4 - yearOfEra / 100 + dayOfYear
        return Int32(era * daysPerEra + dayOfEra - unixEpochOffsetDays)
    }

    /// Current local civil day and minute (`0...1439`) in `timeZone`.
    public static func currentDayAndMinute(
        now: Date = Date(),
        timeZone: TimeZone = .current
    ) -> (day: Int32, minute: UInt32) {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        let comps = cal.dateComponents([.year, .month, .day, .hour, .minute], from: now)
        let day = daysFromEpoch(
            year: comps.year ?? 1970,
            month: comps.month ?? 1,
            day: comps.day ?? 1
        )
        let minute = clampedMinute(hour: comps.hour, minute: comps.minute)
        return (day, UInt32(minute))
    }

    /// Extracts local civil day and optional minute from EventKit `dueDateComponents`.
    /// Nil `timeZone` represents a floating reminder date in `timeZone`; nil `hour` keeps `minute` nil.
    public static func dueDayAndMinute(
        from components: DateComponents?,
        timeZone: TimeZone = .current
    ) -> (day: Int32?, minute: UInt16?) {
        guard let components else { return (nil, nil) }
        let hasTime = components.hour != nil

        if components.timeZone == nil {
            if components.calendar == nil || components.calendar?.identifier == .gregorian,
                let year = components.year,
                let month = components.month,
                let day = components.day
            {
                let civilDay = daysFromEpoch(year: year, month: month, day: day)
                let minute =
                    hasTime
                    ? UInt16(clampedMinute(hour: components.hour, minute: components.minute))
                    : nil
                return (civilDay, minute)
            }
            var floatingCal = components.calendar ?? Calendar(identifier: .gregorian)
            floatingCal.timeZone = timeZone
            guard let instant = floatingCal.date(from: components) else { return (nil, nil) }
            return resolveInstant(instant, hasTime: hasTime, timeZone: timeZone)
        }

        var zonedCal = components.calendar ?? Calendar(identifier: .gregorian)
        zonedCal.timeZone = components.timeZone ?? timeZone
        guard let instant = zonedCal.date(from: components) else { return (nil, nil) }
        return resolveInstant(instant, hasTime: hasTime, timeZone: timeZone)
    }

    private static func resolveInstant(
        _ instant: Date,
        hasTime: Bool,
        timeZone: TimeZone
    ) -> (day: Int32?, minute: UInt16?) {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        let resolved = cal.dateComponents([.year, .month, .day, .hour, .minute], from: instant)
        guard let year = resolved.year, let month = resolved.month, let day = resolved.day else {
            return (nil, nil)
        }
        let civilDay = daysFromEpoch(year: year, month: month, day: day)
        let minute: UInt16? =
            hasTime ? UInt16(clampedMinute(hour: resolved.hour, minute: resolved.minute)) : nil
        return (civilDay, minute)
    }

    private static func clampedMinute(hour: Int?, minute: Int?) -> Int {
        max(0, min(maxMinuteOfDay, (hour ?? 0) * minutesPerHour + (minute ?? 0)))
    }
}
