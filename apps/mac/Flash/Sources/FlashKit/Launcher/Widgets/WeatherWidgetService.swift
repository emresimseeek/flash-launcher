import Foundation

/// One upcoming hourly point for the Weather widget's inline forecast strip.
public struct WidgetWeatherHourly: Equatable, Sendable, Identifiable {
    public var id: String { hour }
    public let hour: String
    public let tempC: Int
    public let weatherCode: Int
    public let isDay: Bool

    public init(hour: String, tempC: Int, weatherCode: Int, isDay: Bool) {
        self.hour = hour
        self.tempC = tempC
        self.weatherCode = weatherCode
        self.isDay = isDay
    }

    public func temperature(unit: String) -> Int {
        WidgetWeatherReading.convertTemp(tempC, unit: unit)
    }
}

/// Cached opt-in Open-Meteo reading for the Weather widget.
public struct WidgetWeatherReading: Equatable, Sendable {
    public let city: String
    public let tempC: Int
    public let highC: Int
    public let lowC: Int
    public let condition: String
    public let weatherCode: Int
    public let isDay: Bool
    public let hourly: [WidgetWeatherHourly]
    public let fetchedAt: Date

    public init(
        city: String,
        tempC: Int,
        highC: Int,
        lowC: Int,
        condition: String,
        weatherCode: Int,
        isDay: Bool,
        hourly: [WidgetWeatherHourly],
        fetchedAt: Date = Date()
    ) {
        self.city = city
        self.tempC = tempC
        self.highC = highC
        self.lowC = lowC
        self.condition = condition
        self.weatherCode = weatherCode
        self.isDay = isDay
        self.hourly = hourly
        self.fetchedAt = fetchedAt
    }

    public func temperature(unit: String) -> Int { Self.convertTemp(tempC, unit: unit) }
    public func high(unit: String) -> Int { Self.convertTemp(highC, unit: unit) }
    public func low(unit: String) -> Int { Self.convertTemp(lowC, unit: unit) }

    public static func convertTemp(_ tempC: Int, unit: String) -> Int {
        let lower = unit.lowercased()
        if lower == "f" {
            let celsius = Measurement(value: Double(tempC), unit: UnitTemperature.celsius)
            return Int(celsius.converted(to: .fahrenheit).value.rounded())
        }
        return tempC
    }

    /// Maps WMO weather interpretation codes (0–99) to crisp short labels.
    public static func conditionLabel(for code: Int) -> String {
        switch code {
        case 0: return "Clear"
        case 1: return "Mostly Clear"
        case 2: return "Partly Cloudy"
        case 3: return "Overcast"
        case 45, 48: return "Fog"
        case 51, 53, 55, 56, 57: return "Drizzle"
        case 61, 63, 65, 66, 67: return "Rain"
        case 71, 73, 75, 77, 85, 86: return "Snow"
        case 80, 81, 82: return "Showers"
        case 95, 96, 99: return "Thunderstorm"
        default: return "Fair"
        }
    }
}

/// Geocoded city candidate returned by Open-Meteo geocoding on Settings submit.
public struct WidgetGeoCity: Equatable, Sendable, Identifiable {
    public var id: String { "\(name)|\(latitude)|\(longitude)" }
    public let name: String
    public let admin1: String?
    public let country: String?
    public let latitude: Double
    public let longitude: Double

    public var displayName: String {
        if let country, !country.isEmpty {
            return "\(name), \(country)"
        }
        return name
    }
}

/// Opt-in keyless Open-Meteo weather & geocoding client with a strict 15-minute in-memory cache.
/// Never touches the network unless the Weather widget is active with a configured city or the user
/// explicitly submits a city search in Settings.
@MainActor
public final class WeatherWidgetService {
    public static let shared = WeatherWidgetService()
    public static let cacheTTLSeconds: TimeInterval = 900
    private static let requestTimeoutSeconds: TimeInterval = 8

    public typealias DataLoader = @Sendable (URL) async throws -> (Data, URLResponse)

    private let loader: DataLoader
    private let nowProvider: @Sendable () -> Date
    private var readingCache: [String: WidgetWeatherReading] = [:]
    private var geoCache: [String: WidgetGeoCity] = [:]

    public init(
        loader: DataLoader? = nil,
        nowProvider: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.nowProvider = nowProvider
        if let loader {
            self.loader = loader
        } else {
            let cfg = URLSessionConfiguration.default
            cfg.timeoutIntervalForRequest = Self.requestTimeoutSeconds
            cfg.timeoutIntervalForResource = Self.requestTimeoutSeconds
            cfg.httpAdditionalHeaders = [
                "User-Agent": "FlashLauncher/1.0 (https://github.com/emresimseeek/flash-launcher)"
            ]
            let session = URLSession(configuration: cfg)
            self.loader = { url in
                try await session.data(from: url)
            }
        }
    }

    /// Returns a fresh cached reading synchronously without hitting the network.
    public func cachedReading(for city: String) -> WidgetWeatherReading? {
        let key = normalizedKey(city)
        guard !key.isEmpty, let cached = readingCache[key] else { return nil }
        guard nowProvider().timeIntervalSince(cached.fetchedAt) < Self.cacheTTLSeconds else {
            return nil
        }
        return cached
    }

    /// Clears all cached readings (e.g. for tests or manual city changes).
    public func clearCache() {
        readingCache.removeAll()
        geoCache.removeAll()
    }

    /// Geocodes a user-supplied city query via Open-Meteo's keyless geocoding API.
    public func geocodeCity(_ query: String) async -> WidgetGeoCity? {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let key = normalizedKey(trimmed)
        if let cached = geoCache[key] {
            return cached
        }
        var comps = URLComponents(string: "https://geocoding-api.open-meteo.com/v1/search")
        comps?.queryItems = [
            URLQueryItem(name: "name", value: trimmed),
            URLQueryItem(name: "count", value: "1"),
            URLQueryItem(name: "language", value: "en"),
            URLQueryItem(name: "format", value: "json"),
        ]
        guard let url = comps?.url else { return nil }
        do {
            let (data, response) = try await loader(url)
            guard isOK(response) else { return nil }
            let decoded = try JSONDecoder().decode(GeoResponse.self, from: data)
            guard let first = decoded.results?.first else { return nil }
            let resolved = WidgetGeoCity(
                name: first.name,
                admin1: first.admin1,
                country: first.country,
                latitude: first.latitude,
                longitude: first.longitude
            )
            geoCache[key] = resolved
            geoCache[normalizedKey(resolved.name)] = resolved
            return resolved
        } catch {
            return nil
        }
    }

    /// Fetches current temperature, daily high/low, and the next 5 hours from Open-Meteo.
    /// Uses the 15-minute cache unless `forceRefresh == true`.
    public func fetchWeather(
        city: String,
        latitude: Double? = nil,
        longitude: Double? = nil,
        forceRefresh: Bool = false
    ) async -> WidgetWeatherReading? {
        let trimmed = city.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let key = normalizedKey(trimmed)
        if !forceRefresh, let cached = cachedReading(for: trimmed) {
            return cached
        }

        let resolvedLat: Double
        let resolvedLon: Double
        let displayCity: String
        if let latitude, let longitude {
            resolvedLat = latitude
            resolvedLon = longitude
            displayCity = trimmed
        } else if let geo = await geocodeCity(trimmed) {
            resolvedLat = geo.latitude
            resolvedLon = geo.longitude
            displayCity = geo.name
        } else {
            return readingCache[key]
        }

        var comps = URLComponents(string: "https://api.open-meteo.com/v1/forecast")
        comps?.queryItems = [
            URLQueryItem(name: "latitude", value: String(format: "%.3f", resolvedLat)),
            URLQueryItem(name: "longitude", value: String(format: "%.3f", resolvedLon)),
            URLQueryItem(name: "current", value: "temperature_2m,apparent_temperature,weather_code,is_day"),
            URLQueryItem(name: "daily", value: "temperature_2m_max,temperature_2m_min"),
            URLQueryItem(name: "hourly", value: "temperature_2m,weather_code,is_day"),
            URLQueryItem(name: "forecast_days", value: "2"),
            URLQueryItem(name: "timezone", value: "auto"),
        ]
        guard let url = comps?.url else { return nil }
        do {
            let (data, response) = try await loader(url)
            guard isOK(response) else { return readingCache[key] }
            let decoded = try JSONDecoder().decode(ForecastResponse.self, from: data)
            let reading = buildReading(from: decoded, city: displayCity, now: nowProvider())
            readingCache[key] = reading
            readingCache[normalizedKey(displayCity)] = reading
            return reading
        } catch {
            return readingCache[key]
        }
    }

    private func normalizedKey(_ raw: String) -> String {
        raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private func isOK(_ response: URLResponse) -> Bool {
        guard let http = response as? HTTPURLResponse else { return true }
        return (200...299).contains(http.statusCode)
    }

    private func buildReading(from resp: ForecastResponse, city: String, now: Date) -> WidgetWeatherReading {
        let tempC = Int(resp.current.temperature2m.rounded())
        let highC = Int((resp.daily?.temperature2mMax.first ?? resp.current.temperature2m).rounded())
        let lowC = Int((resp.daily?.temperature2mMin.first ?? resp.current.temperature2m).rounded())
        let code = resp.current.weatherCode
        let isDay = (resp.current.isDay ?? 1) != 0
        let hourly = extractUpcomingHours(currentTime: resp.current.time, hourly: resp.hourly)
        return WidgetWeatherReading(
            city: city,
            tempC: tempC,
            highC: highC,
            lowC: lowC,
            condition: WidgetWeatherReading.conditionLabel(for: code),
            weatherCode: code,
            isDay: isDay,
            hourly: hourly,
            fetchedAt: now
        )
    }

    private func extractUpcomingHours(currentTime: String?, hourly: HourlyBlock?) -> [WidgetWeatherHourly] {
        guard let hourly else { return [] }
        let count = min(hourly.time.count, hourly.temperature2m.count, hourly.weatherCode.count)
        guard count > 0 else { return [] }
        let currentPrefix = currentTime.map { String($0.prefix(13)) } ?? ""
        var startIndex = 0
        if !currentPrefix.isEmpty, let match = hourly.time.firstIndex(where: { $0.hasPrefix(currentPrefix) }) {
            startIndex = min(match + 1, count)
        }
        var out: [WidgetWeatherHourly] = []
        let step = 2
        var idx = startIndex
        while idx < count && out.count < 5 {
            let stamp = hourly.time[idx]
            let hourLabel = Self.shortHourLabel(from: stamp)
            let tempC = Int(hourly.temperature2m[idx].rounded())
            let code = hourly.weatherCode[idx]
            let isDay = (hourly.isDay?[safe: idx] ?? 1) != 0
            out.append(WidgetWeatherHourly(hour: hourLabel, tempC: tempC, weatherCode: code, isDay: isDay))
            idx += step
        }
        return out
    }

    private static func shortHourLabel(from isoStamp: String) -> String {
        guard let tIndex = isoStamp.firstIndex(of: "T") else { return isoStamp }
        let afterT = isoStamp[isoStamp.index(after: tIndex)...]
        let hourPart = afterT.prefix(2)
        return "\(hourPart)h"
    }

    // MARK: - Open-Meteo Wire Models

    private struct GeoResponse: Decodable {
        let results: [GeoEntry]?
    }

    private struct GeoEntry: Decodable {
        let name: String
        let admin1: String?
        let country: String?
        let latitude: Double
        let longitude: Double
    }

    private struct ForecastResponse: Decodable {
        let current: CurrentBlock
        let daily: DailyBlock?
        let hourly: HourlyBlock?
    }

    private struct CurrentBlock: Decodable {
        let time: String?
        let temperature2m: Double
        let weatherCode: Int
        let isDay: Int?

        enum CodingKeys: String, CodingKey {
            case time
            case temperature2m = "temperature_2m"
            case weatherCode = "weather_code"
            case isDay = "is_day"
        }
    }

    private struct DailyBlock: Decodable {
        let temperature2mMax: [Double]
        let temperature2mMin: [Double]

        enum CodingKeys: String, CodingKey {
            case temperature2mMax = "temperature_2m_max"
            case temperature2mMin = "temperature_2m_min"
        }
    }

    private struct HourlyBlock: Decodable {
        let time: [String]
        let temperature2m: [Double]
        let weatherCode: [Int]
        let isDay: [Int]?

        enum CodingKeys: String, CodingKey {
            case time
            case temperature2m = "temperature_2m"
            case weatherCode = "weather_code"
            case isDay = "is_day"
        }
    }
}

extension Array {
    fileprivate subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
