import Foundation

/// Builds the 67-line Gregorian locale words table consumed by `Core.renderSnippet`.
public enum DateWords {
    /// Builds the 67 LF-separated lines for `locale` on the Gregorian calendar, mapping TR35 day
    /// period letters `b`/`B` outside quotes to `a`.
    public static func build(locale: Locale = .autoupdatingCurrent) -> String {
        let formatter = DateFormatter()
        formatter.locale = locale
        formatter.calendar = Calendar(identifier: .gregorian)

        formatter.dateStyle = .medium
        formatter.timeStyle = .none
        let datePattern = mapDayPeriodLetters(formatter.dateFormat ?? "d MMM y")

        formatter.dateStyle = .none
        formatter.timeStyle = .short
        let timePattern = mapDayPeriodLetters(formatter.dateFormat ?? "HH:mm")

        formatter.dateStyle = .medium
        formatter.timeStyle = .short
        let datetimePattern = mapDayPeriodLetters(formatter.dateFormat ?? "d MMM y HH:mm")

        var lines: [String] = [datePattern, timePattern, datetimePattern]
        lines.reserveCapacity(67)
        lines.append(contentsOf: formatter.monthSymbols ?? [])
        lines.append(contentsOf: formatter.shortMonthSymbols ?? [])
        lines.append(contentsOf: formatter.standaloneMonthSymbols ?? [])
        lines.append(contentsOf: formatter.shortStandaloneMonthSymbols ?? [])
        lines.append(contentsOf: formatter.weekdaySymbols ?? [])
        lines.append(contentsOf: formatter.shortWeekdaySymbols ?? [])
        lines.append(formatter.amSymbol ?? "AM")
        lines.append(formatter.pmSymbol ?? "PM")
        return lines.joined(separator: "\n")
    }

    /// Maps flexible day-period letters `b` and `B` outside single-quoted literals to `a`.
    public static func mapDayPeriodLetters(_ pattern: String) -> String {
        var out = ""
        out.reserveCapacity(pattern.count)
        var inQuote = false
        var index = pattern.startIndex
        while index < pattern.endIndex {
            let ch = pattern[index]
            let next = pattern.index(after: index)
            if ch == "'" {
                out.append(ch)
                if next < pattern.endIndex && pattern[next] == "'" {
                    out.append("'")
                    index = pattern.index(after: next)
                } else {
                    inQuote.toggle()
                    index = next
                }
                continue
            }
            if !inQuote && (ch == "b" || ch == "B") {
                out.append("a")
            } else {
                out.append(ch)
            }
            index = next
        }
        return out
    }
}

/// Lazily caches `DateWords` for the user's current locale and invalidates the cache on
/// `NSLocale.currentLocaleDidChangeNotification`. Zero work at launch until the first render.
@MainActor
public final class DateWordsProvider {
    private let localeProvider: @MainActor () -> Locale
    private let timeZoneProvider: @MainActor () -> TimeZone
    private let center: NotificationCenter
    private var cached: String?
    // Set once in init and read only in deinit; NotificationCenter.removeObserver is thread-safe.
    private nonisolated(unsafe) var observer: (any NSObjectProtocol)?

    public init(
        localeProvider: @escaping @MainActor () -> Locale = { Locale.autoupdatingCurrent },
        timeZoneProvider: @escaping @MainActor () -> TimeZone = { TimeZone.autoupdatingCurrent },
        center: NotificationCenter = .default
    ) {
        self.localeProvider = localeProvider
        self.timeZoneProvider = timeZoneProvider
        self.center = center
        self.observer = center.addObserver(
            forName: NSLocale.currentLocaleDidChangeNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.cached = nil
            }
        }
    }

    deinit {
        if let observer {
            center.removeObserver(observer)
        }
    }

    /// Returns the cached 67-line table, building it on first use or after a locale change.
    public func currentWords() -> String {
        if let cached {
            return cached
        }
        let built = DateWords.build(locale: localeProvider())
        cached = built
        return built
    }

    /// Reads the current local UTC offset in seconds per render so DST switches are always fresh.
    public func utcOffsetSeconds(for date: Date = Date()) -> Int32 {
        Int32(timeZoneProvider().secondsFromGMT(for: date))
    }
}
