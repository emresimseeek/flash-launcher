import SwiftUI

// MARK: - Weather Card

struct WeatherWidgetCard: View {
    let card: WidgetCardDTO
    let liveWeather: WidgetWeatherReading?
    let isLoading: Bool
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }

    private var unit: String { card.payload["unit"]?.stringValue ?? "c" }
    private var configuredCity: String { card.payload["city"]?.stringValue ?? "" }
    private var isConfigured: Bool { !configuredCity.isEmpty || liveWeather != nil }

    private var displayCity: String {
        liveWeather?.city ?? (configuredCity.isEmpty ? "Weather" : configuredCity)
    }

    private var badgeText: String {
        if let w = liveWeather {
            return "\(w.temperature(unit: unit))\u{00B0}\(unit.uppercased())"
        }
        return isLoading ? "Updating" : card.badge
    }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: displayCity,
            statusBadge: badgeText,
            statusKind: liveWeather != nil ? "live" : "idle",
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            if let reading = liveWeather {
                liveWeatherContent(reading)
            } else if isConfigured {
                loadingWeatherContent
            } else {
                unconfiguredContent
            }
        }
    }

    private func liveWeatherContent(_ reading: WidgetWeatherReading) -> some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            Image(systemName: WidgetMetrics.weatherSymbolName(code: reading.weatherCode, isDay: reading.isDay))
                .font(WidgetMetrics.heroFont)
                .foregroundStyle(
                    WidgetMetrics.weatherGlyphColor(code: reading.weatherCode, isDay: reading.isDay, dark: isDark)
                )

            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Button {
                    let next = unit == "c" ? "f" : "c"
                    onEvent(.toggleWeatherUnit(card: card, nextUnit: next))
                } label: {
                    Text("\(reading.temperature(unit: unit))\u{00B0}")
                        .font(WidgetMetrics.heroFont)
                        .tracking(WidgetMetrics.heroTracking)
                        .foregroundStyle(FlashStyle.textPrimary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Toggle Celsius or Fahrenheit")

                Text(
                    "\(reading.condition) \u{00B7} H:\(reading.high(unit: unit))\u{00B0} L:\(reading.low(unit: unit))\u{00B0}"
                )
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
            }

            if !isCompact && !reading.hourly.isEmpty {
                Spacer(minLength: WidgetMetrics.microGap)
                Rectangle()
                    .fill(WidgetMetrics.hairlineDivider(dark: isDark))
                    .frame(width: WidgetMetrics.borderWidth)
                HStack(spacing: WidgetMetrics.innerGap) {
                    ForEach(Array(reading.hourly.prefix(isWide ? 5 : 3))) { point in
                        VStack(spacing: WidgetMetrics.titleSubtitleGap) {
                            Text(point.hour)
                                .font(WidgetMetrics.microFont)
                                .foregroundStyle(FlashStyle.textTertiary)
                            Image(
                                systemName: WidgetMetrics.weatherSymbolName(
                                    code: point.weatherCode, isDay: point.isDay)
                            )
                            .font(WidgetMetrics.secondaryGlyphFont)
                            .foregroundStyle(
                                WidgetMetrics.weatherGlyphColor(
                                    code: point.weatherCode, isDay: point.isDay, dark: isDark)
                            )
                            Text("\(point.temperature(unit: unit))\u{00B0}")
                                .font(WidgetMetrics.microFont)
                                .foregroundStyle(FlashStyle.textPrimary)
                        }
                    }
                }
            }
        }
    }

    private var loadingWeatherContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text(displayCity)
                    .font(WidgetMetrics.cardTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text(isLoading ? "Fetching live Open-Meteo forecast\u{2026}" : "Click refresh to load forecast")
                    .font(WidgetMetrics.cardSubtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            WidgetInlineControlButton(
                label: "",
                symbol: "arrow.clockwise",
                style: "secondary",
                tone: card.accentTone,
                accessibilityText: "Refresh Weather"
            ) {
                onEvent(.refreshWeather(city: configuredCity))
            }
        }
    }

    private var unconfiguredContent: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text("Set Weather City")
                    .font(WidgetMetrics.cardTitleFont)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text("Opt-in local Open-Meteo forecast")
                    .font(WidgetMetrics.cardSubtitleFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            WidgetInlineControlButton(
                label: "Configure",
                symbol: "slider.horizontal.3",
                style: "primary",
                tone: card.accentTone,
                accessibilityText: "Configure Weather City"
            ) {
                onEvent(.inlineAction(card: card, actionId: "open_widget_config", target: "weather"))
            }
        }
    }
}

// MARK: - System Monitor Card

struct SystemMonitorWidgetCard: View {
    let card: WidgetCardDTO
    let liveSystem: WidgetLiveSystem
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }
    private var style: String { card.payload["style"]?.stringValue ?? "sparkline" }

    private var cpuPct: Int {
        liveSystem.sampled ? liveSystem.cpuPercent : (card.payload["cpu_percent"]?.intValue ?? 0)
    }
    private var ramPct: Int {
        liveSystem.sampled ? liveSystem.ramPercent : (card.payload["ram_percent"]?.intValue ?? 0)
    }
    private var diskPct: Int {
        liveSystem.sampled ? liveSystem.diskPercent : (card.payload["disk_percent"]?.intValue ?? 0)
    }
    private var batteryPct: Int? {
        liveSystem.sampled ? liveSystem.batteryPercent : card.payload["battery_percent"]?.intValue
    }
    private var isHighLoad: Bool { cpuPct >= 85 || ramPct >= 85 }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "System",
            statusBadge: liveSystem.sampled ? "CPU \(cpuPct)%" : "Live",
            statusKind: isHighLoad ? "urgent" : (liveSystem.sampled ? "live" : "idle"),
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            HStack(spacing: WidgetMetrics.innerGap) {
                if style == "sparkline" && !isCompact {
                    cpuSparklineColumn
                } else {
                    microRing(label: "CPU", percent: cpuPct)
                }
                microRing(label: "RAM", percent: ramPct)
                if !isCompact {
                    if let bat = batteryPct {
                        Button {
                            onEvent(.inlineAction(card: card, actionId: "open_battery", target: ""))
                        } label: {
                            microRing(
                                label: liveSystem.batteryCharging ? "CHG" : "BAT",
                                percent: bat
                            )
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                        .accessibilityLabel("Open Battery Health")
                    } else {
                        microRing(label: "SSD", percent: diskPct)
                    }
                }
                if isWide {
                    Spacer(minLength: WidgetMetrics.microGap)
                    networkColumn
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var cpuSparklineColumn: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
            Text("CPU \(cpuPct)%")
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textSecondary)
            MiniSparklineView(
                samples: liveSystem.cpuHistory,
                strokeColor: WidgetMetrics.gaugeColor(percent: cpuPct, dark: isDark)
            )
            .frame(maxWidth: .infinity)
            .frame(height: WidgetMetrics.sparklineHeight)
        }
    }

    private func microRing(label: String, percent: Int) -> some View {
        let clamped = min(max(percent, 0), 100)
        let size = isCompact ? WidgetMetrics.ringCompactSize : WidgetMetrics.ringGaugeSize
        let stroke = isCompact ? WidgetMetrics.ringCompactStroke : WidgetMetrics.ringStrokeWidth
        let ringColor = WidgetMetrics.gaugeColor(percent: clamped, dark: isDark)
        return VStack(spacing: WidgetMetrics.titleSubtitleGap) {
            ZStack {
                Circle()
                    .stroke(WidgetMetrics.gaugeTrackColor(dark: isDark), lineWidth: stroke)
                Circle()
                    .trim(from: 0, to: CGFloat(clamped) / 100)
                    .stroke(ringColor, style: StrokeStyle(lineWidth: stroke, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                Text("\(clamped)")
                    .font(WidgetMetrics.ringValueFont)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            .frame(width: size, height: size)
            Text(label)
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textTertiary)
        }
    }

    private var networkColumn: some View {
        VStack(alignment: .trailing, spacing: WidgetMetrics.titleSubtitleGap) {
            Text("NET")
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textTertiary)
            Text("\u{2193} \(Self.formatRate(liveSystem.netDownBytesPerSec))")
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textPrimary)
            Text("\u{2191} \(Self.formatRate(liveSystem.netUpBytesPerSec))")
                .font(WidgetMetrics.microFont)
                .foregroundStyle(FlashStyle.textSecondary)
        }
    }

    private static func formatRate(_ bytesPerSec: Double) -> String {
        if bytesPerSec >= StitchMonitorMetrics.bytesPerMB {
            return String(format: "%.1f MB/s", bytesPerSec / StitchMonitorMetrics.bytesPerMB)
        }
        if bytesPerSec >= StitchMonitorMetrics.bytesPerKB {
            return String(format: "%.0f KB/s", bytesPerSec / StitchMonitorMetrics.bytesPerKB)
        }
        return "0 KB/s"
    }
}

private struct MiniSparklineView: View {
    let samples: [Double]
    let strokeColor: Color

    var body: some View {
        GeometryReader { geo in
            let points = samples.count >= 2 ? samples : [12, 18, 15, 22, 19]
            let w = max(geo.size.width, 1)
            let h = max(geo.size.height, 1)
            let stepX = w / CGFloat(max(points.count - 1, 1))
            Path { path in
                for (index, val) in points.enumerated() {
                    let x = CGFloat(index) * stepX
                    let normalized = min(max(val / 100.0, 0), 1)
                    let y = h - (CGFloat(normalized) * h)
                    if index == 0 {
                        path.move(to: CGPoint(x: x, y: y))
                    } else {
                        path.addLine(to: CGPoint(x: x, y: y))
                    }
                }
            }
            .stroke(
                strokeColor,
                style: StrokeStyle(
                    lineWidth: StitchMonitorMetrics.sparkStrokeWidth,
                    lineCap: .round,
                    lineJoin: .round)
            )
        }
    }
}

// MARK: - World Clock Card

struct WorldClockWidgetCard: View {
    let card: WidgetCardDTO
    let liveClock: WorldClockSnapshot?
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isCompact: Bool { card.colSpan <= 3 }
    private var isWide: Bool { card.colSpan >= 10 }

    private struct CityEntry: Identifiable {
        let id: String
        let code: String
        let cityName: String
        let time: String
        let dayDelta: String
        let utcOffset: String
        let isWorking: Bool
    }

    private var entries: [CityEntry] {
        if let liveClock, !liveClock.cities.isEmpty {
            return liveClock.cities.map { item in
                CityEntry(
                    id: item.city.code,
                    code: item.city.code,
                    cityName: item.city.cityName,
                    time: item.formattedTime,
                    dayDelta: item.dayDeltaBadge,
                    utcOffset: item.utcOffsetLabel,
                    isWorking: item.isWorkingHours
                )
            }
        }
        guard let rawCities = card.payload["cities"]?.arrayValue else { return [] }
        return rawCities.compactMap { entry in
            guard let code = entry["code"]?.stringValue, let time = entry["time"]?.stringValue else { return nil }
            return CityEntry(
                id: code,
                code: code,
                cityName: code,
                time: time,
                dayDelta: "",
                utcOffset: "",
                isWorking: entry["is_working_hours"]?.boolValue ?? false
            )
        }
    }

    private var badgeText: String {
        if isWide, liveClock?.allInWorkingHours == true {
            return "All Working"
        }
        return liveClock?.preset.title ?? card.badge
    }

    var body: some View {
        WidgetCardChrome(
            card: card,
            eyebrow: "World Clock",
            statusBadge: badgeText,
            statusKind: liveClock?.allInWorkingHours == true ? "live" : "idle",
            shortcutDisplay: shortcutDisplay,
            isModifierHeld: isModifierHeld,
            isInteractive: isInteractive,
            onEvent: onEvent
        ) {
            if isCompact {
                compactList
            } else {
                multiColumnGrid
            }
        }
    }

    private var compactList: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
            ForEach(Array(entries.prefix(2))) { city in
                HStack(spacing: WidgetMetrics.tightGap) {
                    Circle()
                        .fill(WidgetMetrics.workingHoursDotColor(isWorking: city.isWorking, dark: isDark))
                        .frame(width: WidgetMetrics.statusDotSize, height: WidgetMetrics.statusDotSize)
                    Text(city.code)
                        .font(WidgetMetrics.microFont)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Spacer(minLength: 0)
                    Text(city.time)
                        .font(WidgetMetrics.cardTitleFont)
                        .monospacedDigit()
                        .foregroundStyle(FlashStyle.textPrimary)
                }
            }
        }
    }

    private var multiColumnGrid: some View {
        HStack(spacing: WidgetMetrics.innerGap) {
            ForEach(Array(entries.prefix(isWide ? 4 : 3))) { city in
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    HStack(spacing: WidgetMetrics.microGap) {
                        Circle()
                            .fill(WidgetMetrics.workingHoursDotColor(isWorking: city.isWorking, dark: isDark))
                            .frame(width: WidgetMetrics.statusDotSize, height: WidgetMetrics.statusDotSize)
                        Text(isWide ? city.cityName : city.code)
                            .font(WidgetMetrics.microFont)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .lineLimit(1)
                        if !city.dayDelta.isEmpty {
                            Text(city.dayDelta)
                                .font(WidgetMetrics.microFont)
                                .foregroundStyle(FlashStyle.textTertiary)
                        }
                    }
                    Text(city.time)
                        .font(WidgetMetrics.clockHeroFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    if isWide && !city.utcOffset.isEmpty {
                        Text(city.utcOffset)
                            .font(WidgetMetrics.microFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}
