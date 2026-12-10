import AppKit
import Foundation

/// Owns the live macOS top-right menu bar Now Playing pill (`StatusItemHost` key `"media.nowplaying"`).
/// Uses zero background polling: reacts instantaneously to Spotify (`com.spotify.client.PlaybackStateChanged`)
/// and Apple Music (`com.apple.Music.playerInfo`) `DistributedNotificationCenter` events, plus one initial read.
@MainActor
public final class NowPlayingMenuBarController: NSObject, NSMenuDelegate {
    public static let statusItemKey = "media.nowplaying"
    private nonisolated static let maxMenuBarChars = 34
    private static let spotifyNotification = Notification.Name("com.spotify.client.PlaybackStateChanged")
    private static let musicNotification = Notification.Name("com.apple.Music.playerInfo")

    private let host: StatusItemHost
    private let reader: AppObjectReading
    private let channel: AppleEventChannel?
    private let playerActions: PlayerActionPerformer
    private let openMediaController: @MainActor () -> Void
    private var observers: [NSObjectProtocol] = []
    private var prefObserver: NSObjectProtocol?
    private var menuWidget: NowPlayingMenuWidgetView?
    private var attachedMenu: NSMenu?
    public private(set) var activeTrack: NowPlayingTrackItem?

    /// Fired whenever playback changes externally so an open `mc` panel refreshes immediately.
    public var onPlaybackChanged: (@MainActor () -> Void)?

    public init(
        host: StatusItemHost,
        reader: AppObjectReading,
        channel: AppleEventChannel? = nil,
        playerActions: PlayerActionPerformer,
        openMediaController: @escaping @MainActor () -> Void
    ) {
        self.host = host
        self.reader = reader
        self.channel = channel
        self.playerActions = playerActions
        self.openMediaController = openMediaController
        super.init()
    }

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
            host.hide(key: Self.statusItemKey)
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
        activeTrack = nil
        host.hide(key: Self.statusItemKey)
    }

    private func reconcilePreference() {
        if NowPlayingPreferences.isMenuBarEnabled {
            if let activeTrack {
                update(with: activeTrack)
            } else {
                refreshFromPlayers()
            }
        } else {
            host.hide(key: Self.statusItemKey)
        }
    }

    /// Reads currently active players once and updates the menu bar pill and widget.
    public func refreshFromPlayers() {
        reader.readPlayers { [weak self] result in
            guard let self else { return }
            switch result {
            case .tracks(let tracks, _):
                guard let first = tracks.first else {
                    self.update(with: nil)
                    return
                }
                self.update(with: first)
                self.enrichTrack(first)
            case .denied, .timedOut, .failed:
                self.update(with: nil)
            }
        }
    }

    private func enrichTrack(_ track: NowPlayingTrackItem) {
        guard let channel else { return }
        NowPlayingReader.readTrackExtras(for: track, channel: channel) { [weak self] enriched in
            guard let self, self.activeTrack?.token == enriched.token,
                self.activeTrack?.title == enriched.title
            else { return }
            self.activeTrack = enriched
            self.menuWidget?.configure(track: enriched)
        }
    }

    /// Updates the menu bar pill directly from a known track (e.g. when `mc` reads players).
    public func update(with track: NowPlayingTrackItem?) {
        activeTrack = track
        guard NowPlayingPreferences.isMenuBarEnabled, let track else {
            host.hide(key: Self.statusItemKey)
            return
        }
        let pillTitle = Self.formatMenuBarTitle(title: track.title, artist: track.artist)
        let symbol = track.isPlaying ? "music.note" : "pause.circle"
        let image = CommandSymbols.image(symbol: symbol, description: "Now Playing")
        let tooltip = [track.title, track.artist, track.appName].filter { !$0.isEmpty }.joined(separator: " · ")
        let menu = ensureWidgetMenu(for: track)
        host.show(key: Self.statusItemKey, title: pillTitle, image: image, toolTip: tooltip, menu: menu)
    }

    public func menuWillOpen(_ menu: NSMenu) {
        if let track = activeTrack {
            menuWidget?.configure(track: track)
            enrichTrack(track)
        } else {
            refreshFromPlayers()
        }
    }

    private func ensureWidgetMenu(for track: NowPlayingTrackItem) -> NSMenu {
        let widget = menuWidget ?? makeWidget()
        widget.configure(track: track)
        if let existing = attachedMenu {
            return existing
        }
        let menu = NSMenu()
        menu.delegate = self
        let item = NSMenuItem()
        item.view = widget
        menu.addItem(item)
        attachedMenu = menu
        return menu
    }

    private func makeWidget() -> NowPlayingMenuWidgetView {
        let widget = NowPlayingMenuWidgetView()
        widget.onPrevious = { [weak self] in self?.handlePrevious() }
        widget.onTogglePlayPause = { [weak self] in self?.handleTogglePlayPause() }
        widget.onNext = { [weak self] in self?.handleNext() }
        widget.onSeek = { [weak self] seconds in self?.handleSeek(seconds) }
        widget.onOpenStudio = { [weak self] in self?.openMediaController() }
        widget.onHideMenuBar = { NowPlayingPreferences.isMenuBarEnabled = false }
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

    private func handleDistributedPlayback(source: String, info: DistributedInfo) {
        let lower = info.state.lowercased()
        if lower == "stopped" || info.name.isEmpty {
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
        update(with: quickTrack)
        enrichTrack(quickTrack)
        onPlaybackChanged?()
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
            self?.refreshFromPlayers()
        }
    }

    private func handlePrevious() {
        guard let token = activeTrack?.token else { return }
        playerActions.previousTrack(token: token, keepPanelOpen: true) { [weak self] _ in
            self?.refreshFromPlayers()
        }
    }

    private func handleSeek(_ seconds: Double) {
        guard let token = activeTrack?.token else { return }
        playerActions.seek(token: token, positionSeconds: seconds) { _ in }
    }
}
