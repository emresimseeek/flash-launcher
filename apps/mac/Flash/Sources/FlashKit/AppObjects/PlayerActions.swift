import AppKit
import Carbon
import CoreServices
import Foundation

/// Outcome of performing a Now Playing track verb.
public enum PlayerActionOutcome: Equatable, Sendable {
    case succeeded
    case denied(String, target: String, title: String)
    case failed(String)
}

/// Performs playback, favorite, and reveal verbs on Apple Music and Spotify on `flash.system`.
/// Every verb hides the launcher panel first.
@MainActor
public final class PlayerActionPerformer {
    private let channel: AppleEventChannel
    private let recordMode: Bool
    private let hidePanel: @MainActor () -> Void
    private let openApplication: @MainActor (String) -> Void
    private let openURL: @MainActor (URL) -> Void
    private let timingLine: (@Sendable (String) -> Void)?

    public init(
        channel: AppleEventChannel,
        recordMode: Bool = false,
        hidePanel: @escaping @MainActor () -> Void = {},
        openApplication: @escaping @MainActor (String) -> Void = { bundleID in
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
                let config = NSWorkspace.OpenConfiguration()
                config.activates = true
                NSWorkspace.shared.openApplication(at: url, configuration: config)
            }
        },
        openURL: @escaping @MainActor (URL) -> Void = { url in
            NSWorkspace.shared.open(url)
        },
        timingLine: (@Sendable (String) -> Void)? = nil
    ) {
        self.channel = channel
        self.recordMode = recordMode
        self.hidePanel = hidePanel
        self.openApplication = openApplication
        self.openURL = openURL
        self.timingLine = timingLine
    }

    private nonisolated static func playbackCommandRequest(
        token: String,
        eventID: String
    ) -> AppleEventRequest? {
        let suite: String
        let bundleID: String
        switch token {
        case AppleMusicPlayer.playerToken:
            suite = "hook"
            bundleID = AppleMusicPlayer.bundleIdentifier
        case SpotifyPlayer.playerToken:
            suite = "spfy"
            bundleID = SpotifyPlayer.bundleIdentifier
        default:
            return nil
        }
        return AppleEventRequest(
            eventClass: AEEventClass(fourCharCode(suite)),
            eventID: AEEventID(fourCharCode(eventID)),
            target: .bundle(bundleID),
            waitsForReply: true)
    }

    /// Builds the play/pause toggle Apple event for `token` without sending it.
    public nonisolated static func togglePlaybackRequest(token: String) -> AppleEventRequest? {
        playbackCommandRequest(token: token, eventID: "PlPs")
    }

    /// Builds the next-track Apple event for `token` without sending it.
    public nonisolated static func nextTrackRequest(token: String) -> AppleEventRequest? {
        playbackCommandRequest(token: token, eventID: "Next")
    }

    /// Builds the previous-track Apple event (`hookPrev`, not `hookBack`) for `token` without sending it.
    public nonisolated static func previousTrackRequest(token: String) -> AppleEventRequest? {
        playbackCommandRequest(token: token, eventID: "Prev")
    }

    /// Builds `core/setd` setting `player position` (`pPos`) in seconds on Spotify or Music.
    public nonisolated static func seekRequest(token: String, positionSeconds: Double) -> AppleEventRequest? {
        let bundleID: String
        switch token {
        case AppleMusicPlayer.playerToken:
            bundleID = AppleMusicPlayer.bundleIdentifier
        case SpotifyPlayer.playerToken:
            bundleID = SpotifyPlayer.bundleIdentifier
        default:
            return nil
        }
        return AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAESetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(root: .application, steps: [.property(fourCharCode("pPos"))])),
            parameters: [FourCharCode(keyAEData): .double(max(0, positionSeconds))])
    }

    /// Builds `core/setd` setting `pLov` of `pTrk` to `favorited` on Music without sending it.
    public nonisolated static func favoriteRequest(favorited: Bool) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAESetData),
            target: .bundle(AppleMusicPlayer.bundleIdentifier),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(
                    root: .application,
                    steps: [.property(fourCharCode("pTrk")), .property(fourCharCode("pLov"))])),
            parameters: [FourCharCode(keyAEData): .boolean(favorited)])
    }

    /// Builds `hook/Revl` revealing `current track` (`pTrk`) in Music without sending it.
    public nonisolated static func revealMusicRequest() -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(fourCharCode("hook")),
            eventID: AEEventID(fourCharCode("Revl")),
            target: .bundle(AppleMusicPlayer.bundleIdentifier),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(root: .application, steps: [.property(fourCharCode("pTrk"))])))
    }

    public func togglePlayback(
        token: String,
        keepPanelOpen: Bool = false,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        if !keepPanelOpen {
            hidePanel()
        }
        if recordMode {
            timingLine?("app_object toggle_playback items=1")
            done(.succeeded)
            return
        }
        guard let request = Self.togglePlaybackRequest(token: token) else {
            done(.failed("Play/Pause failed (error -1)"))
            return
        }
        sendVerb(request, token: token, verbTitle: "Play/Pause", done: done)
    }

    public func nextTrack(
        token: String,
        keepPanelOpen: Bool = false,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        if !keepPanelOpen {
            hidePanel()
        }
        if recordMode {
            timingLine?("app_object next_track items=1")
            done(.succeeded)
            return
        }
        guard let request = Self.nextTrackRequest(token: token) else {
            done(.failed("Next Track failed (error -1)"))
            return
        }
        sendVerb(request, token: token, verbTitle: "Next Track", done: done)
    }

    public func previousTrack(
        token: String,
        keepPanelOpen: Bool = false,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        if !keepPanelOpen {
            hidePanel()
        }
        if recordMode {
            timingLine?("app_object previous_track items=1")
            done(.succeeded)
            return
        }
        guard let request = Self.previousTrackRequest(token: token) else {
            done(.failed("Previous Track failed (error -1)"))
            return
        }
        sendVerb(request, token: token, verbTitle: "Previous Track", done: done)
    }

    public func setFavorite(
        token: String,
        favorited: Bool,
        keepPanelOpen: Bool = false,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        if !keepPanelOpen {
            hidePanel()
        }
        if recordMode {
            timingLine?("app_object favorite_track items=1")
            done(.succeeded)
            return
        }
        guard token == AppleMusicPlayer.playerToken else {
            done(.failed("Favorite failed (error -1)"))
            return
        }
        let verbTitle = favorited ? "Favorite" : "Remove from Favorites"
        sendVerb(Self.favoriteRequest(favorited: favorited), token: token, verbTitle: verbTitle, done: done)
    }

    public func seek(
        token: String,
        positionSeconds: Double,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        if recordMode {
            timingLine?("app_object seek_track items=1")
            done(.succeeded)
            return
        }
        guard let request = Self.seekRequest(token: token, positionSeconds: positionSeconds) else {
            done(.failed("Seek failed (error -1)"))
            return
        }
        sendVerb(request, token: token, verbTitle: "Seek", done: done)
    }

    public func showTrackInApp(
        token: String,
        trackURL: String?,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        hidePanel()
        if recordMode {
            timingLine?("app_object show_track items=1")
            done(.succeeded)
            return
        }
        switch token {
        case AppleMusicPlayer.playerToken:
            channel.send(Self.revealMusicRequest()) { outcome in
                switch outcome {
                case .sent:
                    self.openApplication(AppleMusicPlayer.bundleIdentifier)
                    done(.succeeded)
                default:
                    done(Self.mapFailure(outcome, token: token, verbTitle: "Show in Music"))
                }
            }
        case SpotifyPlayer.playerToken:
            guard channel.isRunning(bundleID: SpotifyPlayer.bundleIdentifier) else {
                done(.failed("\(SpotifyPlayer.displayName) is not running"))
                return
            }
            openApplication(SpotifyPlayer.bundleIdentifier)
            if let raw = trackURL, !raw.isEmpty, let url = URL(string: raw) {
                openURL(url)
            }
            done(.succeeded)
        default:
            done(.failed("Show in App failed (error -1)"))
        }
    }

    private func sendVerb(
        _ request: AppleEventRequest,
        token: String,
        verbTitle: String,
        done: @escaping @MainActor (PlayerActionOutcome) -> Void
    ) {
        channel.send(request) { outcome in
            switch outcome {
            case .sent:
                done(.succeeded)
            default:
                done(Self.mapFailure(outcome, token: token, verbTitle: verbTitle))
            }
        }
    }

    private static func mapFailure(
        _ outcome: SendOutcome,
        token: String,
        verbTitle: String
    ) -> PlayerActionOutcome {
        let appName = token == SpotifyPlayer.playerToken ? SpotifyPlayer.displayName : AppleMusicPlayer.displayName
        let targetID = token == SpotifyPlayer.playerToken ? AutomationTarget.spotifyID : AutomationTarget.musicID
        switch outcome {
        case .sent:
            return .succeeded
        case .denied:
            let message = AutomationText.deniedStatus(appName: appName, panes: .current)
            return .denied(message, target: targetID, title: verbTitle)
        case .notRunning, .didNotStart:
            return .failed("\(appName) is not running")
        case .failed(let code):
            if code == Int32(procNotFound) {
                return .failed("\(appName) is not running")
            }
            return .failed("\(verbTitle) failed (error \(code))")
        }
    }
}
