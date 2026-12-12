import AppKit
import CryptoKit
import Foundation

/// Where Quicklink favicons come from (`quicklinks.favicon_provider`).
public enum FaviconProvider: String, CaseIterable, Equatable, Sendable {
    case off
    case duckduckgo
    case google

    public init(setting: String?) {
        self = setting.flatMap(FaviconProvider.init(rawValue:)) ?? .off
    }

    public var title: String {
        switch self {
        case .off: "Off"
        case .duckduckgo: "DuckDuckGo"
        case .google: "Google"
        }
    }

    /// The icon request for `host`, or nil when the provider is off.
    public func requestURL(host: String) -> URL? {
        switch self {
        case .off: nil
        case .duckduckgo: URL(string: "https://icons.duckduckgo.com/ip3/\(host).ico")
        case .google: URL(string: "https://www.google.com/s2/favicons?domain=\(host)&sz=64")
        }
    }
}

/// Host rules: only public DNS names leave the Mac, never an address, a local name or a template.
public enum FaviconHost {
    private static let localSuffixes = [".local", ".localhost", ".internal", ".lan", ".home", ".arpa"]

    /// The lowercased host of an http(s) Quicklink template, or nil when it is not a safe public name.
    public static func host(fromTemplate template: String) -> String? {
        let text = template.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let schemeEnd = text.range(of: "://") else { return nil }
        let scheme = text[..<schemeEnd.lowerBound].lowercased()
        guard scheme == "https" || scheme == "http" else { return nil }
        var authority = text[schemeEnd.upperBound...].prefix { !"/?#".contains($0) }
        if let at = authority.lastIndex(of: "@") {
            authority = authority[authority.index(after: at)...]
        }
        guard !authority.hasPrefix("[") else { return nil }
        let host = String(authority.prefix { $0 != ":" }).lowercased()
        return isSafe(host) ? host : nil
    }

    public static func isSafe(_ host: String) -> Bool {
        guard !host.isEmpty, host.count <= 253, host.contains("."), !host.hasPrefix("."), !host.hasSuffix("."),
            host.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "." || $0 == "-") })
        else { return false }
        // An all-numeric host is an IPv4 address: private ranges must never be named to a provider.
        if host.allSatisfy({ $0.isNumber || $0 == "." }) { return false }
        if host == "localhost" || localSuffixes.contains(where: host.hasSuffix) { return false }
        return true
    }

    /// File name for a host's cached icon; the host itself never appears on disk.
    public static func fileName(for host: String) -> String {
        SHA256.hash(data: Data(host.utf8)).map { String(format: "%02x", $0) }.joined() + ".png"
    }
}

/// Fetches one favicon; URLSession in the app, a fake in the tests.
public protocol FaviconFetcher: Sendable {
    func fetch(_ url: URL) async -> Data?
}

public struct URLSessionFaviconFetcher: FaviconFetcher {
    /// A favicon is a few kilobytes; anything far larger is not one.
    static let maxIconBytes = 524_288
    private static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.urlCache = nil
        config.timeoutIntervalForRequest = 5
        return URLSession(configuration: config)
    }()

    public init() {}

    public func fetch(_ url: URL) async -> Data? {
        guard let (data, response) = try? await Self.session.data(from: url),
            (response as? HTTPURLResponse)?.statusCode == 200, data.count <= Self.maxIconBytes
        else { return nil }
        return data
    }
}

/// Quicklink favicons in memory and in `<caches>/favicons/`. Lookups never wait: a miss starts a
/// background load and `onImageReady` asks the rows to draw again. With the provider off nothing
/// is fetched or shown.
@MainActor
public final class FaviconCache {
    public var provider: FaviconProvider = .off {
        didSet {
            guard provider != oldValue else { return }
            failed.removeAll()
        }
    }
    public var onImageReady: (@MainActor () -> Void)?
    public private(set) var loadCount = 0

    private let folder: URL
    private let fetcher: FaviconFetcher
    private var memory: [String: NSImage] = [:]
    private var pending: Set<String> = []
    private var failed: Set<String> = []

    public init(folder: URL, fetcher: FaviconFetcher = URLSessionFaviconFetcher()) {
        self.folder = folder
        self.fetcher = fetcher
    }

    public func image(forURLTemplate template: String) -> NSImage? {
        guard provider != .off, let host = FaviconHost.host(fromTemplate: template) else { return nil }
        if let image = memory[host] { return image }
        load(host)
        return nil
    }

    /// Waits for every started load (tests).
    public func settle() async {
        while !pending.isEmpty { await Task.yield() }
    }

    private func load(_ host: String) {
        guard !pending.contains(host), !failed.contains(host), let url = provider.requestURL(host: host) else { return }
        pending.insert(host)
        let file = folder.appending(path: FaviconHost.fileName(for: host))
        let folder = folder
        let fetcher = fetcher
        loadCount += 1
        Task { [weak self] in
            let data = await Self.cachedOrFetched(file: file, folder: folder, url: url, fetcher: fetcher)
            guard let self else { return }
            self.pending.remove(host)
            guard let data, let image = NSImage(data: data), image.size.width > 0 else {
                self.failed.insert(host)
                return
            }
            self.memory[host] = image
            self.onImageReady?()
        }
    }

    private nonisolated static func cachedOrFetched(
        file: URL, folder: URL, url: URL, fetcher: FaviconFetcher
    ) async -> Data? {
        if let data = try? Data(contentsOf: file) { return data }
        guard let fetched = await fetcher.fetch(url), let image = NSImage(data: fetched),
            let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
            let png = rep.representation(using: .png, properties: [:])
        else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? png.write(to: file, options: .atomic)
        return png
    }
}
