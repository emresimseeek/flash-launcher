import AppKit
import Foundation

/// Owns the live macOS top-right menu bar Now Playing pill (`StatusItemHost` key `"media.nowplaying"`)
/// and its animated floating `NowPlayingMenuPanel`.
/// Uses zero background polling: reacts instantaneously to Spotify (`com.spotify.client.PlaybackStateChanged`)
/// and Apple Music (`com.apple.Music.playerInfo`) `DistributedNotificationCenter` events, plus one initial read.
@MainActor
public final class NowPlayingMenuBarController: NSObject {
    public static let statusItemKey = "media.nowplaying"
    private nonisolated static let maxMenuBarChars = 34
    private static let spotifyNotification = Notification.Name("com.spotify.client.PlaybackStateChanged")
    private static let musicNotification = Notification.Name("com.apple.Music.playerInfo")

    private let host: StatusItemHost
    private let reader: AppObjectReading
    private let channel: AppleEventChannel?
    private let playerActions: PlayerActionPerformer
    private let openMediaController: @MainActor () -> Void
    private let hideGraceDelay: TimeInterval
    private let refreshDelay: Duration

    private var observers: [NSObjectProtocol] = []
    private var prefObserver: NSObjectProtocol?
    private var menuWidget: NowPlayingMenuWidgetView?
    private var panel: NowPlayingMenuPanel?
    private var readGeneration: UInt64 = 0
    private var hideGraceTimer: Timer?
    private var delayedRefreshTask: Task<Void, Never>?

    public private(set) var activeTrack: NowPlayingTrackItem?

    /// Fired whenever playback changes externally so an open `mc` panel refreshes immediately.
    public var onPlaybackChanged: (@MainActor () -> Void)?
    /// Fired whenever `activeTrack` or its enriched metadata updates (bridges Root Search Now Playing widget).
    public var onTrackUpdated: (@MainActor (NowPlayingTrackItem?) -> Void)?

    public init(
        host: StatusItemHost,
        reader: AppObjectReading,
        channel: AppleEventChannel? = nil,
        playerActions: PlayerActionPerformer,
        openMediaController: @escaping @MainActor () -> Void,
        hideGraceDelay: TimeInterval = SurfaceCraftMetrics.mediaMenuHideGraceDelay,
        refreshDelay: Duration = SurfaceCraftMetrics.mediaRefreshDelay
    ) {
        self.host = host
        self.reader = reader
        self.channel = channel
        self.playerActions = playerActions
        self.openMediaController = openMediaController
        self.hideGraceDelay = hideGraceDelay
        self.refreshDelay = refreshDelay
        super.init()
    }

    /// True while a transient `Stopped`/empty hide grace timer is pending.
    public var isHideGracePending: Bool { hideGraceTimer != nil }

    /// Starts observing Spotify & Apple Music distributed playback notifications and reads current state once.
    public func start() {
        stop()
        let center = DistributedNotificationCenter.default()
        let spotifyObs = center.addObserver(
            forName: Self.spotifyNotification, object: nil, queue: .main
        ) { [weak self] note in
            let info = Self.extractInfo(note.userInfo)
            Task { @MainActor in
                self?.handleDistributedPlayback(source: SpotifyPlayer.playerToken, info: info)
            }
        }
        let musicObs = center.addObserver(
            forName: Self.musicNotification, object: nil, queue: .main
        ) { [weak self] note in
            let info = Self.extractInfo(note.userInfo)
            Task { @MainActor in
                self?.handleDistributedPlayback(source: AppleMusicPlayer.playerToken, info: info)
            }
        }
        observers = [spotifyObs, musicObs]
        prefObserver = NotificationCenter.default.addObserver(
            forName: NowPlayingPreferences.didChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.reconcilePreference()
            }
        }
        if NowPlayingPreferences.isMenuBarEnabled {
            refreshFromPlayers()
        } else {
            hideImmediately()
        }
    }

    public func stop() {
        let center = DistributedNotificationCenter.default()
        for obs in observers {
            center.removeObserver(obs)
        }
        observers.removeAll()
        if let prefObserver {
            NotificationCenter.default.removeObserver(prefObserver)
            self.prefObserver = nil
        }
        delayedRefreshTask?.cancel()
        delayedRefreshTask = nil
        readGeneration &+= 1
        hideImmediately()
    }

    private func reconcilePreference() {
        if NowPlayingPreferences.isMenuBarEnabled {
            if let activeTrack {
                update(with: activeTrack)
            } else {
                refreshFromPlayers()
            }
        } else {
            hideImmediately()
        }
    }

    /// Reads currently active players once and updates the menu bar pill and widget.
    /// Uses a monotonic `readGeneration` so stale async callbacks never clobber a newer track.
    public func refreshFromPlayers() {
        readGeneration &+= 1
        let generation = readGeneration
        reader.readPlayers { [weak self] result in
            guard let self, self.readGeneration == generation else { return }
            switch result {
            case .tracks(let tracks, _):
                guard let first = tracks.first else {
                    self.scheduleGracefulHide()
                    return
                }
                self.applyTrack(first)
                self.enrichTrack(first)
            case .denied, .timedOut, .failed:
                self.scheduleGracefulHide()
            }
        }
    }

    private func enrichTrack(_ track: NowPlayingTrackItem) {
        guard let channel else { return }
        NowPlayingReader.readTrackExtras(for: track, channel: channel) { [weak self] enriched in
            self?.applyEnrichedExtras(enriched)
        }
    }

    /// Merges asynchronously fetched extras onto `activeTrack` without clobbering a newer `isPlaying` state.
    internal func applyEnrichedExtras(_ enriched: NowPlayingTrackItem) {
        guard var current = activeTrack,
            current.token == enriched.token,
            current.title == enriched.title
        else { return }
        if let artworkURL = enriched.artworkURL, !artworkURL.isEmpty {
            current.artworkURL = artworkURL
        }
        if let duration = enriched.durationSeconds {
            current.durationSeconds = duration
        }
        if let position = enriched.positionSeconds {
            current.positionSeconds = position
        }
        if let lyrics = enriched.embeddedLyrics, !lyrics.isEmpty {
            current.embeddedLyrics = lyrics
        }
        if let trackURL = enriched.trackURL, !trackURL.isEmpty {
            current.trackURL = trackURL
        }
        activeTrack = current
        menuWidget?.configure(track: current)
        onTrackUpdated?(current)
    }

    /// Updates the menu bar pill directly from a known track (e.g. when `mc` reads players).
    public func update(with track: NowPlayingTrackItem?) {
        readGeneration &+= 1
        guard NowPlayingPreferences.isMenuBarEnabled else {
            hideImmediately()
            return
        }
        guard let track else {
            scheduleGracefulHide()
            return
        }
        applyTrack(track)
    }

    private func applyTrack(_ incoming: NowPlayingTrackItem) {
        cancelHideGraceTimer()
        let merged = Self.mergeIncoming(incoming, onto: activeTrack)
        activeTrack = merged
        onTrackUpdated?(merged)
        guard NowPlayingPreferences.isMenuBarEnabled else {
            panel?.dismiss(animated: false)
            host.hide(key: Self.statusItemKey)
            return
        }
        let pillTitle = Self.formatMenuBarTitle(title: merged.title, artist: merged.artist)
        let symbol = merged.isPlaying ? "music.note" : "pause.circle"
        let image = CommandSymbols.image(symbol: symbol, description: "Now Playing")
        let tooltip = [merged.title, merged.artist, merged.appName].filter { !$0.isEmpty }.joined(separator: " · ")
        _ = host.showButton(
            key: Self.statusItemKey,
            title: pillTitle,
            image: image,
            toolTip: tooltip,
            target: self,
            action: #selector(handleStatusButtonClick)
        )
        menuWidget?.configure(track: merged)
    }

    private static func mergeIncoming(
        _ incoming: NowPlayingTrackItem,
        onto existing: NowPlayingTrackItem?
    ) -> NowPlayingTrackItem {
        guard let existing,
            existing.token == incoming.token,
            existing.title == incoming.title,
            existing.artist == incoming.artist
        else {
            return incoming
        }
        var merged = incoming
        if merged.artworkURL == nil { merged.artworkURL = existing.artworkURL }
        if merged.durationSeconds == nil { merged.durationSeconds = existing.durationSeconds }
        if merged.positionSeconds == nil { merged.positionSeconds = existing.positionSeconds }
        if merged.trackURL == nil { merged.trackURL = existing.trackURL }
        if merged.embeddedLyrics == nil { merged.embeddedLyrics = existing.embeddedLyrics }
        if merged.album.isEmpty { merged.album = existing.album }
        return merged
    }

    private func scheduleGracefulHide() {
        let isCurrentlyShown = activeTrack != nil || host.isShown(key: Self.statusItemKey) || panel?.isPresented == true
        guard isCurrentlyShown else {
            hideImmediately()
            return
        }
        guard hideGraceTimer == nil else { return }
        let timer = Timer(timeInterval: hideGraceDelay, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.hideGraceTimer = nil
                self?.hideImmediately()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        hideGraceTimer = timer
    }

    private func cancelHideGraceTimer() {
        hideGraceTimer?.invalidate()
        hideGraceTimer = nil
    }

    private func hideImmediately() {
        cancelHideGraceTimer()
        activeTrack = nil
        panel?.dismiss(animated: false)
        host.hide(key: Self.statusItemKey)
        onTrackUpdated?(nil)
    }

    @objc private func handleStatusButtonClick() {
        if let existing = panel, existing.isPresented {
            existing.dismiss(animated: true)
            return
        }
        guard let button = host.anchorButton(key: Self.statusItemKey) else { return }
        let widget = menuWidget ?? makeWidget()
        let activePanel = panel ?? makePanel(widget: widget)
        if let track = activeTrack {
            widget.configure(track: track)
            enrichTrack(track)
        } else {
            refreshFromPlayers()
        }
        activePanel.present(anchoredTo: button)
    }

    private func makePanel(widget: NowPlayingMenuWidgetView) -> NowPlayingMenuPanel {
        let created = NowPlayingMenuPanel(widget: widget)
        panel = created
        return created
    }

    private func makeWidget() -> NowPlayingMenuWidgetView {
        let widget = NowPlayingMenuWidgetView()
        widget.onPrevious = { [weak self] in self?.handlePrevious() }
        widget.onTogglePlayPause = { [weak self] in self?.handleTogglePlayPause() }
        widget.onNext = { [weak self] in self?.handleNext() }
        widget.onSeek = { [weak self] seconds in self?.handleSeek(seconds) }
        widget.onOpenStudio = { [weak self] in
            self?.panel?.dismiss(animated: false)
            self?.openMediaController()
        }
        widget.onHideMenuBar = { [weak self] in
            self?.panel?.dismiss(animated: false)
            NowPlayingPreferences.isMenuBarEnabled = false
        }
        menuWidget = widget
        return widget
    }

    /// Formats `"Track · Artist"` clipped cleanly to `maxMenuBarChars` so it fits comfortably in the menu bar.
    public nonisolated static func formatMenuBarTitle(title: String, artist: String) -> String {
        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanArtist = artist.trimmingCharacters(in: .whitespacesAndNewlines)
        let raw: String
        if !cleanTitle.isEmpty && !cleanArtist.isEmpty {
            raw = "\(cleanTitle) · \(cleanArtist)"
        } else if !cleanTitle.isEmpty {
            raw = cleanTitle
        } else if !cleanArtist.isEmpty {
            raw = cleanArtist
        } else {
            raw = "Now Playing"
        }
        guard raw.count > maxMenuBarChars else { return raw }
        return String(raw.prefix(maxMenuBarChars - 1)) + "\u{2026}"
    }

    private struct DistributedInfo: Sendable {
        let state: String
        let name: String
        let artist: String
        let album: String
    }

    private nonisolated static func extractInfo(_ userInfo: [AnyHashable: Any]?) -> DistributedInfo {
        let state = (userInfo?["Player State"] as? String) ?? ""
        let name = (userInfo?["Name"] as? String) ?? ""
        let artist = (userInfo?["Artist"] as? String) ?? ""
        let album = (userInfo?["Album"] as? String) ?? ""
        return DistributedInfo(state: state, name: name, artist: artist, album: album)
    }

    internal func handleDistributedPlayback(
        source: String,
        state: String,
        name: String,
        artist: String = "",
        album: String = ""
    ) {
        handleDistributedPlayback(
            source: source,
            info: DistributedInfo(state: state, name: name, artist: artist, album: album)
        )
    }

    private func handleDistributedPlayback(source: String, info: DistributedInfo) {
        let lower = info.state.lowercased()
        if lower == "stopped" || info.name.isEmpty {
            scheduleGracefulHide()
            refreshFromPlayers()
            onPlaybackChanged?()
            return
        }
        let isPlaying = lower == "playing"
        let isSpotify = source == SpotifyPlayer.playerToken
        let quickTrack = NowPlayingTrackItem(
            token: source,
            title: info.name,
            artist: info.artist,
            album: info.album,
            appName: isSpotify ? SpotifyPlayer.displayName : AppleMusicPlayer.displayName,
            bundleID: isSpotify ? SpotifyPlayer.bundleIdentifier : AppleMusicPlayer.bundleIdentifier,
            isPlaying: isPlaying,
            canFavorite: !isSpotify,
            isFavorited: false
        )
        readGeneration &+= 1
        applyTrack(quickTrack)
        enrichTrack(quickTrack)
        onPlaybackChanged?()
    }

    private func scheduleDelayedRefresh() {
        delayedRefreshTask?.cancel()
        let delay = refreshDelay
        delayedRefreshTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled, let self else { return }
            self.refreshFromPlayers()
        }
    }

    private func handleTogglePlayPause() {
        guard let token = activeTrack?.token else { return }
        playerActions.togglePlayback(token: token, keepPanelOpen: true) { [weak self] _ in
            self?.refreshFromPlayers()
        }
    }

    private func handleNext() {
        guard let token = activeTrack?.token else { return }
        playerActions.nextTrack(token: token, keepPanelOpen: true) { [weak self] _ in
            self?.scheduleDelayedRefresh()
        }
    }

    private func handlePrevious() {
        guard let token = activeTrack?.token else { return }
        playerActions.previousTrack(token: token, keepPanelOpen: true) { [weak self] _ in
            self?.scheduleDelayedRefresh()
        }
    }

    private func handleSeek(_ seconds: Double) {
        guard let token = activeTrack?.token else { return }
        playerActions.seek(token: token, positionSeconds: seconds) { _ in }
    }
}
