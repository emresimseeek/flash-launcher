import Foundation

/// Eight built-in city coordinates for offline NOAA sunrise/sunset calculation (zero CoreLocation, zero network).
public enum SolarCityPreset: String, Equatable, Sendable, Codable, CaseIterable {
    case istanbul
    case london
    case newYork = "new_york"
    case sanFrancisco = "san_francisco"
    case berlin
    case tokyo
    case sydney
    case singapore

    public var title: String {
        switch self {
        case .istanbul: "Istanbul"
        case .london: "London"
        case .newYork: "New York"
        case .sanFrancisco: "San Francisco"
        case .berlin: "Berlin"
        case .tokyo: "Tokyo"
        case .sydney: "Sydney"
        case .singapore: "Singapore"
        }
    }

    public var latitude: Double {
        switch self {
        case .istanbul: 41.0082
        case .london: 51.5074
        case .newYork: 40.7128
        case .sanFrancisco: 37.7749
        case .berlin: 52.5200
        case .tokyo: 35.6762
        case .sydney: -33.8688
        case .singapore: 1.3521
        }
    }

    public var longitude: Double {
        switch self {
        case .istanbul: 28.9784
        case .london: -0.1278
        case .newYork: -74.0060
        case .sanFrancisco: -122.4194
        case .berlin: 13.4050
        case .tokyo: 139.6503
        case .sydney: 151.2093
        case .singapore: 103.8198
        }
    }

    public var timeZoneID: String {
        switch self {
        case .istanbul: "Europe/Istanbul"
        case .london: "Europe/London"
        case .newYork: "America/New_York"
        case .sanFrancisco: "America/Los_Angeles"
        case .berlin: "Europe/Berlin"
        case .tokyo: "Asia/Tokyo"
        case .sydney: "Australia/Sydney"
        case .singapore: "Asia/Singapore"
        }
    }
}

/// Local sunrise and sunset timestamps expressed as minutes past midnight (`0..<1440`).
public struct SolarTimes: Equatable, Sendable {
    public let sunriseMinute: Int
    public let sunsetMinute: Int

    public init(sunriseMinute: Int, sunsetMinute: Int) {
        self.sunriseMinute = SolarCalculator.wrapMinuteOfDay(sunriseMinute)
        self.sunsetMinute = SolarCalculator.wrapMinuteOfDay(sunsetMinute)
    }
}

/// Pure mathematical NOAA solar sunrise/sunset calculator requiring zero network or CoreLocation access.
public enum SolarCalculator {
    /// Computes deterministic local sunrise and sunset minutes past midnight using NOAA solar equations.
    public static func solarTimes(
        for date: Date,
        latitude: Double,
        longitude: Double,
        timeZone: TimeZone
    ) -> SolarTimes {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = timeZone
        let dayOfYear = cal.ordinality(of: .day, in: .year, for: date) ?? 1

        let degToRad = Double.pi / AutoThemeMetrics.solarHalfCircleDegrees
        let radToDeg = AutoThemeMetrics.solarHalfCircleDegrees / Double.pi

        // Fractional year in radians (evaluated at local noon for daily sunrise/sunset stability).
        let gamma =
            (AutoThemeMetrics.solarTwo * Double.pi / AutoThemeMetrics.solarDaysInYear) * Double(dayOfYear - 1)
        let twoGamma = AutoThemeMetrics.solarTwo * gamma
        let threeGamma = AutoThemeMetrics.solarThree * gamma

        // Equation of time in minutes.
        let eqtime =
            AutoThemeMetrics.solarEqScale
            * (AutoThemeMetrics.solarEqC0
                + AutoThemeMetrics.solarEqC1 * cos(gamma)
                - AutoThemeMetrics.solarEqC2 * sin(gamma)
                - AutoThemeMetrics.solarEqC3 * cos(twoGamma)
                - AutoThemeMetrics.solarEqC4 * sin(twoGamma))

        // Solar declination angle in radians.
        let decl =
            AutoThemeMetrics.solarDeclC0
            - AutoThemeMetrics.solarDeclC1 * cos(gamma)
            + AutoThemeMetrics.solarDeclC2 * sin(gamma)
            - AutoThemeMetrics.solarDeclC3 * cos(twoGamma)
            + AutoThemeMetrics.solarDeclC4 * sin(twoGamma)
            - AutoThemeMetrics.solarDeclC5 * cos(threeGamma)
            + AutoThemeMetrics.solarDeclC6 * sin(threeGamma)

        let latRad = latitude * degToRad
        let zenithRad = AutoThemeMetrics.solarZenithDegrees * degToRad
        let denom = cos(latRad) * cos(decl)
        let rawCosHA = denom == 0 ? 0 : (cos(zenithRad) / denom) - (tan(latRad) * tan(decl))
        let clampedCosHA = min(max(rawCosHA, -AutoThemeMetrics.solarUnitBound), AutoThemeMetrics.solarUnitBound)
        let haDeg = acos(clampedCosHA) * radToDeg

        let tzOffsetMinutes = Double(timeZone.secondsFromGMT(for: date)) / AutoThemeMetrics.secondsPerMinute
        let sunriseUTC =
            AutoThemeMetrics.solarNoonMinutes - AutoThemeMetrics.solarMinutesPerDegree * (longitude + haDeg) - eqtime
        let sunsetUTC =
            AutoThemeMetrics.solarNoonMinutes - AutoThemeMetrics.solarMinutesPerDegree * (longitude - haDeg) - eqtime

        let sunriseLocal = Int((sunriseUTC + tzOffsetMinutes).rounded())
        let sunsetLocal = Int((sunsetUTC + tzOffsetMinutes).rounded())
        return SolarTimes(sunriseMinute: sunriseLocal, sunsetMinute: sunsetLocal)
    }

    /// Convenience helper evaluating sunrise/sunset for a built-in `SolarCityPreset`.
    public static func solarTimes(
        for date: Date,
        city: SolarCityPreset,
        timeZone: TimeZone? = nil
    ) -> SolarTimes {
        let tz = timeZone ?? TimeZone(identifier: city.timeZoneID) ?? .current
        return solarTimes(for: date, latitude: city.latitude, longitude: city.longitude, timeZone: tz)
    }

    /// Wraps any integer minute offset cleanly into `0..<1440`.
    public static func wrapMinuteOfDay(_ minute: Int) -> Int {
        let m = minute % AutoThemeMetrics.minutesPerDay
        return m >= 0 ? m : m + AutoThemeMetrics.minutesPerDay
    }

    /// Formats a minute-of-day (`0..<1440`) as `"HH:mm"`.
    public static func formatMinuteOfDay(_ minute: Int) -> String {
        let wrapped = wrapMinuteOfDay(minute)
        let hour = wrapped / AutoThemeMetrics.minutesPerHour
        let rem = wrapped % AutoThemeMetrics.minutesPerHour
        let hText = hour < 10 ? "0\(hour)" : "\(hour)"
        let mText = rem < 10 ? "0\(rem)" : "\(rem)"
        return "\(hText):\(mText)"
    }
}
