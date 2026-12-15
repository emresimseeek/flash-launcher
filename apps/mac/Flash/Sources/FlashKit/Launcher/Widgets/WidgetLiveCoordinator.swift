import AppKit
import FlashCore
import Foundation
import Observation

/// Live media state hydrated from `NowPlayingMenuBarController` & `MediaEnrichmentService`
/// so the Now Playing widget displays real artwork, track metadata, and elapsed progress on Root Search.
public struct WidgetLiveMedia: Equatable {
    public var token: String = ""
    public var title: String = ""
    public var artist: String = ""
    public var album: String = ""
    public var appName: String = ""
    public var isPlaying: Bool = false
    public var positionSeconds: Double = 0
    public var durationSeconds: Double = 0
    public var artworkURL: String = ""
    public var artworkImage: NSImage?

    public var isAvailable: Bool { !title.isEmpty }

    public var progress01: Double {
        guard durationSeconds > 0 else { return 0 }
        return min(max(positionSeconds / durationSeconds, 0), 1)
    }

    public init(
        token: String = "",
        title: String = "",
        artist: String = "",
        album: String = "",
        appName: String = "",
        isPlaying: Bool = false,
        positionSeconds: Double = 0,
        durationSeconds: Double = 0,
        artworkURL: String = "",
        artworkImage: NSImage? = nil
    ) {
        self.token = token
        self.title = title
        self.artist = artist
        self.album = album
        self.appName = appName
        self.isPlaying = isPlaying
        self.positionSeconds = positionSeconds
        self.durationSeconds = durationSeconds
        self.artworkURL = artworkURL
        self.artworkImage = artworkImage
    }
}

/// Live macOS system sample rendered by the System Monitor widget (sampled ONLY while visible).
public struct WidgetLiveSystem: Equatable, Sendable {
    public var sampled: Bool = false
    public var cpuPercent: Int = 0
    public var ramPercent: Int = 0
    public var diskPercent: Int = 0
    public var batteryPercent: Int?
    public var batteryCharging: Bool = false
    public var netDownBytesPerSec: Double = 0
    public var netUpBytesPerSec: Double = 0
    public var cpuHistory: [Double] = []

    public init(
        sampled: Bool = false,
        cpuPercent: Int = 0,
        ramPercent: Int = 0,
        diskPercent: Int = 0,
        batteryPercent: Int? = nil,
        batteryCharging: Bool = false,
        netDownBytesPerSec: Double = 0,
        netUpBytesPerSec: Double = 0,
        cpuHistory: [Double] = []
    ) {
        self.sampled = sampled
        self.cpuPercent = cpuPercent
        self.ramPercent = ramPercent
        self.diskPercent = diskPercent
        self.batteryPercent = batteryPercent
        self.batteryCharging = batteryCharging
        self.netDownBytesPerSec = netDownBytesPerSec
        self.netUpBytesPerSec = netUpBytesPerSec
        self.cpuHistory = cpuHistory
    }
}

/// Zero-idle live data bridge for macOS Root Search Bento Widgets.
///
/// Guarantees:
/// - **0 background CPU when disabled or hidden:** every timer (system sampler, media progress
///   interpolation, clock minute refresh) runs ONLY while `isActive == true`.
/// - **Opt-in network:** Weather never touches Open-Meteo unless the Weather widget is active with
///   a configured city (cached for 15 minutes in memory).
@MainActor
@Observable
public final class WidgetLiveCoordinator {
    private static let systemCadenceSeconds: TimeInterval = 1.5
    private static let tickCadenceSeconds: TimeInterval = 1.0
    private static let maxHistorySamples = 18

    public private(set) var isActive: Bool = false
    public private(set) var media: WidgetLiveMedia = WidgetLiveMedia()
    public private(set) var system: WidgetLiveSystem = WidgetLiveSystem()
    public private(set) var weather: WidgetWeatherReading?
    public private(set) var weatherIsLoading: Bool = false
    public private(set) var timer: FloatingTimerSnapshot?
    public private(set) var worldClock: WorldClockSnapshot?
    public private(set) var nowTimestamp: Date = Date()

    @ObservationIgnored private let sampler: any SystemSampler
    @ObservationIgnored private let weatherService: WeatherWidgetService
    @ObservationIgnored private let worldClockModel = WorldClockModel()
    @ObservationIgnored private let sampleQueue = DispatchQueue(label: "com.flash.widgets.sampler", qos: .utility)

    @ObservationIgnored private var activeWidgetIDs: Set<String> = []
    @ObservationIgnored private var currentConfig: WidgetJSONValue = .object([:])
    @ObservationIgnored private var systemTimer: Timer?
    @ObservationIgnored private var tickTimer: Timer?
    @ObservationIgnored private var artworkTask: Task<Void, Never>?
    @ObservationIgnored private var weatherTask: Task<Void, Never>?
    @ObservationIgnored private var previousSample: MonitorSample?
    @ObservationIgnored private var systemTickCount: Int = 0

    /// Optional pull hooks wired by `AppDelegate` when live services exist.
    @ObservationIgnored public var pullCurrentTrack: (@MainActor () -> NowPlayingTrackItem?)?
    @ObservationIgnored public var refreshMediaPlayers: (@MainActor () -> Void)?
    @ObservationIgnored public var pullCurrentTimer: (@MainActor () -> FloatingTimerSnapshot?)?

    public init(
        sampler: any SystemSampler = MacSystemSampler(),
        weatherService: WeatherWidgetService = .shared
    ) {
        self.sampler = sampler
        self.weatherService = weatherService
    }

    public var hasActiveTimers: Bool {
        systemTimer != nil || tickTimer != nil
    }

    /// Activates or deactivates live feeds based on launcher visibility and active widget snapshot.
    public func setActive(_ active: Bool, snapshot: WidgetsSnapshotDTO?) {
        let enabled = snapshot?.enabled == true
        let nextIDs = Set(snapshot?.cards.map(\.id) ?? [])
        currentConfig = snapshot?.config ?? .object([:])

        guard active, enabled, !nextIDs.isEmpty else {
            deactivate()
            return
        }

        let wasActive = isActive
        let idsChanged = activeWidgetIDs != nextIDs
        isActive = true
        activeWidgetIDs = nextIDs
        nowTimestamp = Date()

        if !wasActive || idsChanged {
            reconcileActiveFeeds()
        } else {
            refreshWorldClockFromConfig()
            refreshWeatherIfConfigured(force: false)
        }
    }

    /// Immediately stops every background timer and in-flight task (0 idle CPU).
    public func deactivate() {
        isActive = false
        activeWidgetIDs.removeAll()
        systemTimer?.invalidate()
        systemTimer = nil
        tickTimer?.invalidate()
        tickTimer = nil
        artworkTask?.cancel()
        artworkTask = nil
        weatherTask?.cancel()
        weatherTask = nil
    }

    /// Tears down all state on app termination.
    public func shutdown() {
        deactivate()
        pullCurrentTrack = nil
        refreshMediaPlayers = nil
        pullCurrentTimer = nil
    }

    // MARK: - External Live Pushes

    /// Hydrates the Now Playing widget from `NowPlayingMenuBarController` / `AppObjects`.
    public func syncMedia(track: NowPlayingTrackItem?) {
        guard let track, !track.title.isEmpty else {
            media = WidgetLiveMedia()
            artworkTask?.cancel()
            artworkTask = nil
            return
        }
        let nextURL = track.artworkURL ?? ""
        let sameTrack = media.token == track.token && media.title == track.title && media.artist == track.artist
        let existingArt = (sameTrack && media.artworkURL == nextURL) ? media.artworkImage : nil
        let cachedArt = nextURL.isEmpty ? nil : MediaEnrichmentService.shared.cachedArtwork(urlString: nextURL)

        media = WidgetLiveMedia(
            token: track.token,
            title: track.title,
            artist: track.artist,
            album: track.album,
            appName: track.appName,
            isPlaying: track.isPlaying,
            positionSeconds: track.positionSeconds ?? (sameTrack ? media.positionSeconds : 0),
            durationSeconds: track.durationSeconds ?? (sameTrack ? media.durationSeconds : 0),
            artworkURL: nextURL,
            artworkImage: existingArt ?? cachedArt
        )

        if media.artworkImage == nil, !nextURL.isEmpty {
            artworkTask?.cancel()
            artworkTask = Task { @MainActor [weak self] in
                let loaded = await MediaEnrichmentService.shared.loadArtwork(urlString: nextURL)
                guard !Task.isCancelled, let self, self.media.artworkURL == nextURL else { return }
                self.media.artworkImage = loaded
            }
        }
    }

    /// Updates Focus Timer widget directly whenever `FloatingTimerController` changes state.
    public func syncTimer(snapshot: FloatingTimerSnapshot?) {
        timer = snapshot
    }

    /// Manually refreshes Open-Meteo weather when the user clicks refresh or updates Weather city.
    public func refreshWeather(city: String, force: Bool) {
        let trimmed = city.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            weather = nil
            weatherIsLoading = false
            return
        }
        if !force, let cached = weatherService.cachedReading(for: trimmed) {
            weather = cached
            weatherIsLoading = false
            return
        }
        weatherTask?.cancel()
        weatherIsLoading = true
        weatherTask = Task { @MainActor [weak self] in
            guard let self else { return }
            let fetched = await self.weatherService.fetchWeather(city: trimmed, forceRefresh: force)
            guard !Task.isCancelled else { return }
            self.weather = fetched
            self.weatherIsLoading = false
        }
    }

    // MARK: - Active Feed Reconciliation

    private func reconcileActiveFeeds() {
        if activeWidgetIDs.contains("now_playing") {
            if let track = pullCurrentTrack?() {
                syncMedia(track: track)
            } else {
                refreshMediaPlayers?()
            }
        }
        if activeWidgetIDs.contains("focus_timer") {
            timer = pullCurrentTimer?()
        }
        if activeWidgetIDs.contains("world_clock") {
            refreshWorldClockFromConfig()
        }
        if activeWidgetIDs.contains("weather") {
            refreshWeatherIfConfigured(force: false)
        }
        reconcileSystemTimer()
        reconcileTickTimer()
    }

    private func reconcileSystemTimer() {
        let needsSystem = isActive && activeWidgetIDs.contains("system_monitor")
        guard needsSystem else {
            systemTimer?.invalidate()
            systemTimer = nil
            return
        }
        sampleSystemOnce(includeSlow: true)
        guard systemTimer == nil else { return }
        let nextTimer = Timer(timeInterval: Self.systemCadenceSeconds, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.sampleSystemOnce(includeSlow: false)
            }
        }
        RunLoop.main.add(nextTimer, forMode: .common)
        systemTimer = nextTimer
    }

    private func reconcileTickTimer() {
        let needsTick =
            isActive
            && (activeWidgetIDs.contains("now_playing") || activeWidgetIDs.contains("focus_timer")
                || activeWidgetIDs.contains("world_clock") || activeWidgetIDs.contains("next_event"))
        guard needsTick else {
            tickTimer?.invalidate()
            tickTimer = nil
            return
        }
        guard tickTimer == nil else { return }
        let nextTimer = Timer(timeInterval: Self.tickCadenceSeconds, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.handleOneSecondTick()
            }
        }
        RunLoop.main.add(nextTimer, forMode: .common)
        tickTimer = nextTimer
    }

    private func handleOneSecondTick() {
        guard isActive else { return }
        nowTimestamp = Date()
        if activeWidgetIDs.contains("now_playing"), media.isPlaying, media.durationSeconds > 0 {
            media.positionSeconds = min(media.positionSeconds + Self.tickCadenceSeconds, media.durationSeconds)
        }
        if activeWidgetIDs.contains("focus_timer"), let latest = pullCurrentTimer?() {
            timer = latest
        }
        if activeWidgetIDs.contains("world_clock") {
            refreshWorldClockFromConfig()
        }
    }

    private func sampleSystemOnce(includeSlow: Bool) {
        guard isActive else { return }
        systemTickCount += 1
        let readSlow = includeSlow || (systemTickCount % 4 == 1)
        let samplerRef = sampler
        sampleQueue.async { [weak self] in
            let sample = samplerRef.sample(includeSlow: readSlow)
            Task { @MainActor [weak self] in
                self?.ingestSystemSample(sample)
            }
        }
    }

    private func ingestSystemSample(_ sample: MonitorSample) {
        guard isActive else { return }
        let cpuPct: Int
        var netDown: Double = 0
        var netUp: Double = 0
        if let prev = previousSample {
            let busyDelta = sample.cpuBusyTicks &- prev.cpuBusyTicks
            let totalDelta = sample.cpuTotalTicks &- prev.cpuTotalTicks
            cpuPct =
                totalDelta > 0
                ? min(100, Int((Double(busyDelta) / Double(totalDelta) * StitchMonitorMetrics.percentScale).rounded()))
                : system.cpuPercent
            let dtSec = Double(sample.takenAtNs &- prev.takenAtNs) / 1_000_000_000.0
            if dtSec > 0.05 {
                let rxDelta =
                    sample.netReceivedBytes >= prev.netReceivedBytes
                    ? sample.netReceivedBytes - prev.netReceivedBytes : 0
                let txDelta = sample.netSentBytes >= prev.netSentBytes ? sample.netSentBytes - prev.netSentBytes : 0
                netDown = Double(rxDelta) / dtSec
                netUp = Double(txDelta) / dtSec
            }
        } else {
            cpuPct = system.cpuPercent
        }
        previousSample = sample

        let ramPct =
            sample.memoryTotalBytes > 0
            ? min(
                100,
                Int(
                    (Double(sample.memoryUsedBytes) / Double(sample.memoryTotalBytes)
                        * StitchMonitorMetrics.percentScale).rounded()))
            : 0
        let diskUsed =
            sample.diskTotalBytes >= sample.diskAvailableBytes
            ? (sample.diskTotalBytes - sample.diskAvailableBytes) : 0
        let diskPct =
            sample.diskTotalBytes > 0
            ? min(
                100,
                Int((Double(diskUsed) / Double(sample.diskTotalBytes) * StitchMonitorMetrics.percentScale).rounded()))
            : 0
        let batPct: Int? = sample.flags.contains(.hasBattery) ? min(100, Int(sample.batteryPercent)) : nil
        let charging = sample.flags.contains(.charging)

        var history = system.cpuHistory
        history.append(Double(cpuPct))
        if history.count > Self.maxHistorySamples {
            history.removeFirst(history.count - Self.maxHistorySamples)
        }

        system = WidgetLiveSystem(
            sampled: true,
            cpuPercent: cpuPct,
            ramPercent: ramPct,
            diskPercent: diskPct,
            batteryPercent: batPct,
            batteryCharging: charging,
            netDownBytesPerSec: netDown,
            netUpBytesPerSec: netUp,
            cpuHistory: history
        )
    }

    private func refreshWorldClockFromConfig() {
        let cfg = currentConfig["world_clock"]?.objectValue ?? [:]
        let presetRaw = cfg["preset"]?.stringValue ?? "global_remote"
        let preset = WorldClockPreset(rawValue: presetRaw) ?? .globalRemote
        let hour12 = cfg["hour_12"]?.boolValue ?? false
        if worldClockModel.preset != preset {
            worldClockModel.selectPreset(preset)
        }
        if worldClockModel.is24Hour == hour12 {
            _ = worldClockModel.toggle24Hour()
        }
        worldClock = worldClockModel.snapshot(isShown: true, now: nowTimestamp)
    }

    private func refreshWeatherIfConfigured(force: Bool) {
        let cfg = currentConfig["weather"]?.objectValue ?? [:]
        let city = cfg["city"]?.stringValue ?? ""
        guard !city.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            weather = nil
            return
        }
        refreshWeather(city: city, force: force)
    }
}
