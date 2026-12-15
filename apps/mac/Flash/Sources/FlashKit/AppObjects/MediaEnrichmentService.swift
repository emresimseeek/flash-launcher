import AppKit
import CoreImage
import Foundation

/// Persisted user preferences for the native Media Controller and its macOS Menu Bar pill.
public enum NowPlayingPreferences {
    public static let menuBarEnabledKey = "flash.media.menuBarEnabled"
    public static let showLyricsKey = "flash.media.showLyrics"
    public static let didChangeNotification = Notification.Name("flash.media.preferencesDidChange")

    public static var isMenuBarEnabled: Bool {
        get {
            guard UserDefaults.standard.object(forKey: menuBarEnabledKey) != nil else { return true }
            return UserDefaults.standard.bool(forKey: menuBarEnabledKey)
        }
        set {
            UserDefaults.standard.set(newValue, forKey: menuBarEnabledKey)
            NotificationCenter.default.post(name: didChangeNotification, object: nil)
        }
    }

    public static var showLyrics: Bool {
        get {
            guard UserDefaults.standard.object(forKey: showLyricsKey) != nil else { return true }
            return UserDefaults.standard.bool(forKey: showLyricsKey)
        }
        set {
            UserDefaults.standard.set(newValue, forKey: showLyricsKey)
            NotificationCenter.default.post(name: didChangeNotification, object: nil)
        }
    }
}

/// One timestamped line parsed from an LRC synced-lyrics string (`[mm:ss.xx] text`).
public struct SyncedLyricLine: Equatable, Sendable {
    public let timeSeconds: Double
    public let text: String

    public init(timeSeconds: Double, text: String) {
        self.timeSeconds = timeSeconds
        self.text = text
    }
}

/// Resolved lyrics payload for a track.
public enum TrackLyricsResult: Equatable, Sendable {
    case synced([SyncedLyricLine])
    case plain(String)
    case instrumental
    case unavailable
}

/// Fetches and caches real album artwork and synced/plain lyrics (`lrclib.net`, zero auth)
/// for the native Media Controller (`mc`).
@MainActor
public final class MediaEnrichmentService {
    public static let shared = MediaEnrichmentService()
    private static let maxArtworkCache = 32
    private static let maxLyricsCache = 48
    private static let requestTimeoutSeconds: TimeInterval = 6

    private var artworkCache: [String: NSImage] = [:]
    private var backdropCache: [String: NSImage] = [:]
    private var artworkOrder: [String] = []
    private var lyricsCache: [String: TrackLyricsResult] = [:]
    private var lyricsOrder: [String] = []
    private let ciContext = CIContext(options: [.useSoftwareRenderer: false])
    private let session: URLSession

    public init(session: URLSession? = nil) {
        if let session {
            self.session = session
        } else {
            let cfg = URLSessionConfiguration.default
            cfg.timeoutIntervalForRequest = Self.requestTimeoutSeconds
            cfg.timeoutIntervalForResource = Self.requestTimeoutSeconds
            cfg.httpAdditionalHeaders = [
                "User-Agent": "FlashLauncher/1.0 (https://github.com/emresimseeek/flash-launcher)"
            ]
            self.session = URLSession(configuration: cfg)
        }
    }

    /// Parses standard LRC synced lyrics (`[mm:ss.xx] line`) sorted chronologically.
    public nonisolated static func parseSyncedLyrics(_ raw: String) -> [SyncedLyricLine] {
        var result: [SyncedLyricLine] = []
        let lines = raw.components(separatedBy: .newlines)
        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard trimmed.hasPrefix("["), let close = trimmed.firstIndex(of: "]") else { continue }
            let stamp = String(trimmed[trimmed.index(after: trimmed.startIndex)..<close])
            let parts = stamp.split(separator: ":")
            guard parts.count == 2,
                let mins = Double(parts[0]),
                let secs = Double(parts[1])
            else { continue }
            let text = String(trimmed[trimmed.index(after: close)...]).trimmingCharacters(in: .whitespaces)
            guard !text.isEmpty else { continue }
            result.append(
                SyncedLyricLine(
                    timeSeconds: mins * Double(SurfaceCraftMetrics.mediaSecondsPerMinute) + secs, text: text))
        }
        return result.sorted { $0.timeSeconds < $1.timeSeconds }
    }

    /// Returns the index of the currently active synced lyric line for `positionSeconds`.
    public nonisolated static func activeLineIndex(in lines: [SyncedLyricLine], at positionSeconds: Double) -> Int? {
        guard !lines.isEmpty else { return nil }
        var active: Int?
        for (idx, line) in lines.enumerated() {
            if line.timeSeconds <= positionSeconds + 0.35 {
                active = idx
            } else {
                break
            }
        }
        return active ?? 0
    }

    /// Returns a cached album cover synchronously if already fetched, avoiding fallback flashes.
    public func cachedArtwork(urlString: String) -> NSImage? {
        artworkCache[urlString]
    }

    /// Loads an HTTPS album cover image with in-memory caching.
    public func loadArtwork(urlString: String) async -> NSImage? {
        if let cached = artworkCache[urlString] {
            return cached
        }
        guard let url = URL(string: urlString), url.scheme == "https" else {
            return nil
        }
        do {
            let (data, response) = try await session.data(from: url)
            guard let http = response as? HTTPURLResponse, (200...299).contains(http.statusCode),
                let image = NSImage(data: data)
            else {
                return nil
            }
            cacheArtwork(image, for: urlString)
            return image
        } catch {
            return nil
        }
    }

    /// Loads synced or plain lyrics for a track (checking embedded Apple Music lyrics, then `lrclib.net`).
    public func loadLyrics(
        title: String,
        artist: String,
        album: String,
        durationSeconds: Double?,
        embeddedLyrics: String?
    ) async -> TrackLyricsResult {
        let key = "\(artist.lowercased())|\(title.lowercased())|\(album.lowercased())"
        if let cached = lyricsCache[key] {
            return cached
        }
        if let embedded = embeddedLyrics?.trimmingCharacters(in: .whitespacesAndNewlines), !embedded.isEmpty {
            let parsed = Self.parseSyncedLyrics(embedded)
            let res: TrackLyricsResult = parsed.isEmpty ? .plain(embedded) : .synced(parsed)
            cacheLyrics(res, for: key)
            return res
        }
        guard !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return .unavailable
        }

        if let exact = await fetchLrcLibExact(
            title: title, artist: artist, album: album, durationSeconds: durationSeconds)
        {
            cacheLyrics(exact, for: key)
            return exact
        }
        if let searched = await fetchLrcLibSearch(title: title, artist: artist) {
            cacheLyrics(searched, for: key)
            return searched
        }
        cacheLyrics(.unavailable, for: key)
        return .unavailable
    }

    private struct LrcLibRecord: Decodable {
        let instrumental: Bool?
        let syncedLyrics: String?
        let plainLyrics: String?
    }

    private func fetchLrcLibExact(
        title: String, artist: String, album: String, durationSeconds: Double?
    ) async -> TrackLyricsResult? {
        var comps = URLComponents(string: "https://lrclib.net/api/get")
        var items: [URLQueryItem] = [
            URLQueryItem(name: "track_name", value: title),
            URLQueryItem(name: "artist_name", value: artist),
        ]
        if !album.isEmpty {
            items.append(URLQueryItem(name: "album_name", value: album))
        }
        if let durationSeconds, durationSeconds > 0 {
            items.append(URLQueryItem(name: "duration", value: String(Int(durationSeconds.rounded()))))
        }
        comps?.queryItems = items
        guard let url = comps?.url else { return nil }
        do {
            let (data, response) = try await session.data(from: url)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            let rec = try JSONDecoder().decode(LrcLibRecord.self, from: data)
            return decodeRecord(rec)
        } catch {
            return nil
        }
    }

    private func fetchLrcLibSearch(title: String, artist: String) async -> TrackLyricsResult? {
        var comps = URLComponents(string: "https://lrclib.net/api/search")
        let q = artist.isEmpty ? title : "\(artist) \(title)"
        comps?.queryItems = [URLQueryItem(name: "q", value: q)]
        guard let url = comps?.url else { return nil }
        do {
            let (data, response) = try await session.data(from: url)
            guard let http = response as? HTTPURLResponse, http.statusCode == 200 else { return nil }
            let records = try JSONDecoder().decode([LrcLibRecord].self, from: data)
            for rec in records {
                if let res = decodeRecord(rec) {
                    return res
                }
            }
            return nil
        } catch {
            return nil
        }
    }

    private func decodeRecord(_ rec: LrcLibRecord) -> TrackLyricsResult? {
        if let synced = rec.syncedLyrics, !synced.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            let lines = Self.parseSyncedLyrics(synced)
            if !lines.isEmpty { return .synced(lines) }
        }
        if let plain = rec.plainLyrics?.trimmingCharacters(in: .whitespacesAndNewlines), !plain.isEmpty {
            return .plain(plain)
        }
        if rec.instrumental == true {
            return .instrumental
        }
        return nil
    }

    /// Produces a soft, saturated Gaussian-blurred ambient backdrop image from album art.
    public func ambientBackdrop(for artwork: NSImage, cacheKey: String) -> NSImage? {
        if let cached = backdropCache[cacheKey] {
            return cached
        }
        guard let cgSource = artwork.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            return nil
        }
        let thumb = SurfaceCraftMetrics.mediaBackdropThumbSize
        let ciInput = CIImage(cgImage: cgSource)
        let scaleX = thumb / max(1, ciInput.extent.width)
        let scaleY = thumb / max(1, ciInput.extent.height)
        let scaled = ciInput.transformed(by: CGAffineTransform(scaleX: scaleX, y: scaleY))
        let colorFilter = CIFilter(name: "CIColorControls")
        colorFilter?.setValue(scaled, forKey: kCIInputImageKey)
        colorFilter?.setValue(SurfaceCraftMetrics.mediaBackdropSaturation, forKey: kCIInputSaturationKey)
        colorFilter?.setValue(SurfaceCraftMetrics.mediaBackdropBrightness, forKey: kCIInputBrightnessKey)
        let boosted = colorFilter?.outputImage ?? scaled

        let clamped = boosted.clampedToExtent()
        let blurFilter = CIFilter(name: "CIGaussianBlur")
        blurFilter?.setValue(clamped, forKey: kCIInputImageKey)
        blurFilter?.setValue(SurfaceCraftMetrics.mediaBackdropBlurRadius, forKey: kCIInputRadiusKey)
        guard let blurred = blurFilter?.outputImage?.cropped(to: scaled.extent) else {
            return nil
        }
        guard let cgOut = ciContext.createCGImage(blurred, from: scaled.extent) else {
            return nil
        }
        let result = NSImage(cgImage: cgOut, size: NSSize(width: thumb, height: thumb))
        backdropCache[cacheKey] = result
        return result
    }

    private func cacheArtwork(_ image: NSImage, for key: String) {
        if artworkCache[key] == nil {
            artworkOrder.append(key)
            if artworkOrder.count > Self.maxArtworkCache {
                let oldest = artworkOrder.removeFirst()
                artworkCache.removeValue(forKey: oldest)
                backdropCache.removeValue(forKey: oldest)
            }
        }
        artworkCache[key] = image
    }

    private func cacheLyrics(_ result: TrackLyricsResult, for key: String) {
        if lyricsCache[key] == nil {
            lyricsOrder.append(key)
            if lyricsOrder.count > Self.maxLyricsCache {
                let oldest = lyricsOrder.removeFirst()
                lyricsCache.removeValue(forKey: oldest)
            }
        }
        lyricsCache[key] = result
    }
}
