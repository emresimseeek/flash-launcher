import CFlash
import Carbon
import CoreServices
import FlashCore
import Foundation

/// One playing or paused track returned by `AppObjectReading.readPlayers`.
public struct NowPlayingTrackItem: Equatable, Sendable {
    public var token: String
    public var title: String
    public var artist: String
    public var album: String
    public var appName: String
    public var bundleID: String
    public var isPlaying: Bool
    public var canFavorite: Bool
    public var isFavorited: Bool
    public var trackURL: String?
    public var artworkURL: String?
    public var durationSeconds: Double?
    public var positionSeconds: Double?
    public var embeddedLyrics: String?

    public init(
        token: String,
        title: String,
        artist: String = "",
        album: String = "",
        appName: String,
        bundleID: String,
        isPlaying: Bool,
        canFavorite: Bool = false,
        isFavorited: Bool = false,
        trackURL: String? = nil,
        artworkURL: String? = nil,
        durationSeconds: Double? = nil,
        positionSeconds: Double? = nil,
        embeddedLyrics: String? = nil
    ) {
        self.token = token
        self.title = title
        self.artist = artist
        self.album = album
        self.appName = appName
        self.bundleID = bundleID
        self.isPlaying = isPlaying
        self.canFavorite = canFavorite
        self.isFavorited = isFavorited
        self.trackURL = trackURL
        self.artworkURL = artworkURL
        self.durationSeconds = durationSeconds
        self.positionSeconds = positionSeconds
        self.embeddedLyrics = embeddedLyrics
    }

    /// Converts to the core feed record, truncating overly long strings at a UTF-8 boundary.
    public func toCoreRecord() -> TrackRecord {
        let cap = Int(FLASH_APP_MAX_STRING_BYTES)
        var flags: TrackFlags = []
        if isPlaying { flags.insert(.playing) }
        if canFavorite { flags.insert(.canFavorite) }
        if isFavorited { flags.insert(.favorited) }
        return TrackRecord(
            token: token,
            title: FrontTabReadItem.truncateUTF8(title, maxBytes: cap),
            artist: FrontTabReadItem.truncateUTF8(artist, maxBytes: cap),
            album: FrontTabReadItem.truncateUTF8(album, maxBytes: cap),
            appName: FrontTabReadItem.truncateUTF8(appName, maxBytes: cap),
            iconKey: FrontTabReadItem.truncateUTF8(bundleID, maxBytes: cap),
            flags: flags
        )
    }
}

/// Outcome of reading a single music player.
public enum PlayerReadOutcome: Equatable, Sendable {
    case track(NowPlayingTrackItem)
    case none
    case denied(appName: String)
    case timedOut(appName: String)
    case failed(Int32)
}

/// Outcome of reading all supported music players.
public enum NowPlayingReadResult: Equatable, Sendable {
    case tracks([NowPlayingTrackItem], durationMs: Int)
    case denied(appName: String)
    case timedOut(appName: String)
    case failed(Int32)
}

/// Seam for reading a single music player's current track (live Music/Spotify or test doubles).
@MainActor
public protocol MusicPlayerReading: AnyObject {
    var token: String { get }
    var appName: String { get }
    var bundleID: String { get }

    func readCurrentTrack(done: @escaping @MainActor (PlayerReadOutcome) -> Void)
}

private enum TrackFieldOutcome<Value: Sendable>: Sendable {
    case value(Value)
    case stop(PlayerReadOutcome)
}

@MainActor
private enum PlayerReadSupport {
    nonisolated static func stateRequest(bundleID: String) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(root: .application, steps: [.property(fourCharCode("pPlS"))])),
            expectedReply: .enumCode,
            queue: .appObjects)
    }

    nonisolated static func appPropertyRequest(
        bundleID: String,
        property: FourCharCode,
        expectedReply: AppleEventExpectedReply
    ) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(root: .application, steps: [.property(property)])),
            expectedReply: expectedReply,
            queue: .appObjects)
    }

    static func readTiming(
        channel: AppleEventChannel,
        bundleID: String,
        done: @escaping @MainActor (Double?, Double?) -> Void
    ) {
        let durReq = trackPropertyRequest(
            bundleID: bundleID, property: fourCharCode("pDur"), expectedReply: .double)
        channel.send(durReq) { durOutcome in
            let rawDur: Double? =
                if case .sent(let reply) = durOutcome, let val = reply.doubleValue, val > 0 {
                    // Spotify reports duration in milliseconds; Apple Music reports seconds.
                    val > 10_000 ? val / 1000.0 : val
                } else {
                    nil
                }
            let posReq = appPropertyRequest(
                bundleID: bundleID, property: fourCharCode("pPos"), expectedReply: .double)
            channel.send(posReq) { posOutcome in
                let rawPos: Double? =
                    if case .sent(let reply) = posOutcome, let val = reply.doubleValue, val >= 0 {
                        val
                    } else {
                        nil
                    }
                done(rawDur, rawPos)
            }
        }
    }

    nonisolated static func trackPropertyRequest(
        bundleID: String,
        property: FourCharCode,
        expectedReply: AppleEventExpectedReply
    ) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(
                    root: .application,
                    steps: [.property(fourCharCode("pTrk")), .property(property)])),
            expectedReply: expectedReply,
            queue: .appObjects)
    }

    static func readMetadata(
        channel: AppleEventChannel,
        bundleID: String,
        appName: String,
        done: @escaping @MainActor (TrackFieldOutcome<(title: String, artist: String, album: String)>) -> Void
    ) {
        let nameReq = trackPropertyRequest(
            bundleID: bundleID, property: fourCharCode("pnam"), expectedReply: .text)
        channel.send(nameReq) { nameOutcome in
            guard case .sent(let nameReply) = nameOutcome else {
                done(.stop(mapTrackOutcome(nameOutcome, appName: appName)))
                return
            }
            let title = nameReply.text ?? ""
            readOptionalText(
                channel: channel, bundleID: bundleID, property: fourCharCode("pArt"), appName: appName
            ) { artistOutcome in
                switch artistOutcome {
                case .stop(let err):
                    done(.stop(err))
                case .value(let artist):
                    readOptionalText(
                        channel: channel, bundleID: bundleID, property: fourCharCode("pAlb"), appName: appName
                    ) { albumOutcome in
                        switch albumOutcome {
                        case .stop(let err):
                            done(.stop(err))
                        case .value(let album):
                            done(.value((title, artist, album)))
                        }
                    }
                }
            }
        }
    }

    private static func readOptionalText(
        channel: AppleEventChannel,
        bundleID: String,
        property: FourCharCode,
        appName: String,
        done: @escaping @MainActor (TrackFieldOutcome<String>) -> Void
    ) {
        let req = trackPropertyRequest(bundleID: bundleID, property: property, expectedReply: .text)
        channel.send(req) { outcome in
            switch outcome {
            case .sent(let reply):
                done(.value(reply.text ?? ""))
            case .failed(let code) where code == Int32(errAECoercionFail):
                // Missing optional metadata (typeNull / cMissingValue / empty direct object) defaults
                // to empty text instead of failing the entire track read.
                done(.value(""))
            default:
                done(.stop(mapTrackOutcome(outcome, appName: appName)))
            }
        }
    }

    static func mapTrackOutcome(_ outcome: SendOutcome, appName: String) -> PlayerReadOutcome {
        switch outcome {
        case .sent, .notRunning, .didNotStart:
            return .none
        case .denied:
            return .denied(appName: appName)
        case .failed(let code):
            return mapError(code, appName: appName)
        }
    }

    static func mapError(_ code: Int32, appName: String) -> PlayerReadOutcome {
        if code == Int32(errAENoSuchObject) || code == Int32(procNotFound) {
            return .none
        }
        if code == Int32(errAETimeout) {
            return .timedOut(appName: appName)
        }
        return .failed(code)
    }
}

/// Reads the current track from Apple Music over `AppleEventChannel` (`flash.appobjects` queue).
@MainActor
public final class AppleMusicPlayer: MusicPlayerReading {
    public nonisolated static let bundleIdentifier = "com.apple.Music"
    public nonisolated static let playerToken = "music"
    public nonisolated static let displayName = "Music"

    private let channel: AppleEventChannel

    public init(channel: AppleEventChannel) {
        self.channel = channel
    }

    public var token: String { Self.playerToken }
    public var appName: String { Self.displayName }
    public var bundleID: String { Self.bundleIdentifier }

    /// Builds `core/getd` for Music's `player state` (`pPlS`) without sending it.
    public nonisolated static func stateRequest() -> AppleEventRequest {
        PlayerReadSupport.stateRequest(bundleID: bundleIdentifier)
    }

    /// Builds `core/getd` for a property of Music's `current track` (`pTrk`) without sending it.
    public nonisolated static func trackPropertyRequest(
        _ property: FourCharCode,
        expectedReply: AppleEventExpectedReply
    ) -> AppleEventRequest {
        PlayerReadSupport.trackPropertyRequest(
            bundleID: bundleIdentifier, property: property, expectedReply: expectedReply)
    }

    public func readCurrentTrack(done: @escaping @MainActor (PlayerReadOutcome) -> Void) {
        channel.send(Self.stateRequest()) { outcome in
            switch outcome {
            case .sent(let reply):
                guard let code = reply.enumCode, let isPlaying = Self.isPlayingState(code) else {
                    done(.none)
                    return
                }
                self.readTrackFields(isPlaying: isPlaying, done: done)
            case .notRunning, .didNotStart:
                done(.none)
            case .denied:
                done(.denied(appName: Self.displayName))
            case .failed(let code):
                done(PlayerReadSupport.mapError(code, appName: Self.displayName))
            }
        }
    }

    private func readTrackFields(
        isPlaying: Bool,
        done: @escaping @MainActor (PlayerReadOutcome) -> Void
    ) {
        PlayerReadSupport.readMetadata(
            channel: channel, bundleID: Self.bundleIdentifier, appName: Self.displayName
        ) { result in
            switch result {
            case .stop(let err):
                done(err)
            case .value(let meta):
                let favReq = Self.trackPropertyRequest(fourCharCode("pLov"), expectedReply: .boolean)
                self.channel.send(favReq) { favOutcome in
                    let isFavorited: Bool
                    switch favOutcome {
                    case .sent(let favReply):
                        isFavorited = favReply.boolean ?? false
                    case .failed(let code) where code == Int32(errAECoercionFail):
                        isFavorited = false
                    default:
                        done(PlayerReadSupport.mapTrackOutcome(favOutcome, appName: Self.displayName))
                        return
                    }
                    let item = NowPlayingTrackItem(
                        token: Self.playerToken,
                        title: meta.title,
                        artist: meta.artist,
                        album: meta.album,
                        appName: Self.displayName,
                        bundleID: Self.bundleIdentifier,
                        isPlaying: isPlaying,
                        canFavorite: true,
                        isFavorited: isFavorited
                    )
                    done(.track(item))
                }
            }
        }
    }

    /// Maps Music's `ePlS` enum code: playing/fast-forwarding/rewinding -> true, paused -> false, stopped -> nil.
    public nonisolated static func isPlayingState(_ code: OSType) -> Bool? {
        switch code {
        case OSType(fourCharCode("kPSP")), OSType(fourCharCode("kPSF")), OSType(fourCharCode("kPSR")):
            return true
        case OSType(fourCharCode("kPSp")):
            return false
        default:
            return nil
        }
    }
}

/// Reads the current track from Spotify over `AppleEventChannel` (`flash.appobjects` queue).
@MainActor
public final class SpotifyPlayer: MusicPlayerReading {
    public nonisolated static let bundleIdentifier = "com.spotify.client"
    public nonisolated static let playerToken = "spotify"
    public nonisolated static let displayName = "Spotify"

    private let channel: AppleEventChannel

    public init(channel: AppleEventChannel) {
        self.channel = channel
    }

    public var token: String { Self.playerToken }
    public var appName: String { Self.displayName }
    public var bundleID: String { Self.bundleIdentifier }

    /// Builds `core/getd` for Spotify's `player state` (`pPlS`) without sending it.
    public nonisolated static func stateRequest() -> AppleEventRequest {
        PlayerReadSupport.stateRequest(bundleID: bundleIdentifier)
    }

    /// Builds `core/getd` for a text property of Spotify's `current track` (`pTrk`) without sending it.
    public nonisolated static func trackPropertyRequest(_ property: FourCharCode) -> AppleEventRequest {
        PlayerReadSupport.trackPropertyRequest(
            bundleID: bundleIdentifier, property: property, expectedReply: .text)
    }

    public func readCurrentTrack(done: @escaping @MainActor (PlayerReadOutcome) -> Void) {
        channel.send(Self.stateRequest()) { outcome in
            switch outcome {
            case .sent(let reply):
                guard let code = reply.enumCode, let isPlaying = Self.isPlayingState(code) else {
                    done(.none)
                    return
                }
                self.readTrackFields(isPlaying: isPlaying, done: done)
            case .notRunning, .didNotStart:
                done(.none)
            case .denied:
                done(.denied(appName: Self.displayName))
            case .failed(let code):
                done(PlayerReadSupport.mapError(code, appName: Self.displayName))
            }
        }
    }

    private func readTrackFields(
        isPlaying: Bool,
        done: @escaping @MainActor (PlayerReadOutcome) -> Void
    ) {
        PlayerReadSupport.readMetadata(
            channel: channel, bundleID: Self.bundleIdentifier, appName: Self.displayName
        ) { result in
            switch result {
            case .stop(let err):
                done(err)
            case .value(let meta):
                // Spotify Connect playback can return empty track strings; never feed an empty row.
                if meta.title.isEmpty && meta.artist.isEmpty && meta.album.isEmpty {
                    done(.none)
                    return
                }
                let urlReq = Self.trackPropertyRequest(fourCharCode("spur"))
                self.channel.send(urlReq) { urlOutcome in
                    let trackURL: String? =
                        if case .sent(let urlReply) = urlOutcome, let text = urlReply.text, !text.isEmpty {
                            text
                        } else {
                            nil
                        }
                    let item = NowPlayingTrackItem(
                        token: Self.playerToken,
                        title: meta.title,
                        artist: meta.artist,
                        album: meta.album,
                        appName: Self.displayName,
                        bundleID: Self.bundleIdentifier,
                        isPlaying: isPlaying,
                        canFavorite: false,
                        isFavorited: false,
                        trackURL: trackURL
                    )
                    done(.track(item))
                }
            }
        }
    }

    /// Maps Spotify's `ePlS` enum code: playing -> true, paused -> false, stopped -> nil.
    public nonisolated static func isPlayingState(_ code: OSType) -> Bool? {
        switch code {
        case OSType(fourCharCode("kPSP")):
            return true
        case OSType(fourCharCode("kPSp")):
            return false
        default:
            return nil
        }
    }
}

/// Reads all configured music players in order, sorting playing tracks before paused ones.
@MainActor
public final class NowPlayingReader {
    private let players: [any MusicPlayerReading]

    public init(players: [any MusicPlayerReading]) {
        self.players = players
    }

    public convenience init(channel: AppleEventChannel) {
        self.init(players: [AppleMusicPlayer(channel: channel), SpotifyPlayer(channel: channel)])
    }

    public func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void) {
        let startedAt = uptimeNanoseconds()
        readNext(index: 0, collected: [], firstError: nil, startedAt: startedAt, done: done)
    }

    private func readNext(
        index: Int,
        collected: [NowPlayingTrackItem],
        firstError: PlayerReadOutcome?,
        startedAt: UInt64,
        done: @escaping @MainActor (NowPlayingReadResult) -> Void
    ) {
        guard index < players.count else {
            let elapsedMs = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
            if !collected.isEmpty {
                done(.tracks(Self.sortTracks(collected), durationMs: elapsedMs))
                return
            }
            switch firstError {
            case .denied(let appName):
                done(.denied(appName: appName))
            case .timedOut(let appName):
                done(.timedOut(appName: appName))
            case .failed(let code):
                done(.failed(code))
            default:
                done(.tracks([], durationMs: elapsedMs))
            }
            return
        }
        players[index].readCurrentTrack { outcome in
            var nextCollected = collected
            var nextError = firstError
            switch outcome {
            case .track(let item):
                nextCollected.append(item)
            case .none:
                break
            case .denied, .timedOut, .failed:
                if nextError == nil {
                    nextError = outcome
                }
            }
            self.readNext(
                index: index + 1, collected: nextCollected, firstError: nextError,
                startedAt: startedAt, done: done)
        }
    }

    /// Playing tracks first, then paused, preserving player order (Music before Spotify) within each.
    public static func sortTracks(_ items: [NowPlayingTrackItem]) -> [NowPlayingTrackItem] {
        let playing = items.filter(\.isPlaying)
        let paused = items.filter { !$0.isPlaying }
        return playing + paused
    }

    /// Reads artwork URL, duration, playback position, and embedded lyrics for a live Media Controller track
    /// without slowing down core `readPlayers` or menu bar updates.
    public static func readTrackExtras(
        for track: NowPlayingTrackItem,
        channel: AppleEventChannel,
        done: @escaping @MainActor (NowPlayingTrackItem) -> Void
    ) {
        let bundleID = track.bundleID
        PlayerReadSupport.readTiming(channel: channel, bundleID: bundleID) { duration, position in
            if track.token == SpotifyPlayer.playerToken {
                let artReq = SpotifyPlayer.trackPropertyRequest(fourCharCode("aUrl"))
                channel.send(artReq) { artOutcome in
                    var enriched = track
                    enriched.durationSeconds = duration
                    enriched.positionSeconds = position
                    if case .sent(let reply) = artOutcome, let text = reply.text, !text.isEmpty {
                        enriched.artworkURL = text
                    }
                    done(enriched)
                }
            } else if track.token == AppleMusicPlayer.playerToken {
                let lyrReq = AppleMusicPlayer.trackPropertyRequest(fourCharCode("pLyr"), expectedReply: .text)
                channel.send(lyrReq) { lyrOutcome in
                    var enriched = track
                    enriched.durationSeconds = duration
                    enriched.positionSeconds = position
                    if case .sent(let reply) = lyrOutcome,
                        let text = reply.text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty
                    {
                        enriched.embeddedLyrics = text
                    }
                    done(enriched)
                }
            } else {
                var enriched = track
                enriched.durationSeconds = duration
                enriched.positionSeconds = position
                done(enriched)
            }
        }
    }
}
