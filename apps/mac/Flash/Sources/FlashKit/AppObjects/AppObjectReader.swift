import CFlash
import FlashCore
import Foundation

/// One selected file or folder returned by `AppObjectReading`.
public struct SelectionReadItem: Equatable, Sendable {
    public var path: String
    public var isDirectory: Bool
    public var isPackage: Bool
    public var isCurrentFolder: Bool

    public init(path: String, isDirectory: Bool = false, isPackage: Bool = false, isCurrentFolder: Bool = false) {
        self.path = path
        self.isDirectory = isDirectory
        self.isPackage = isPackage
        self.isCurrentFolder = isCurrentFolder
    }

    public func toCoreRecord() -> FileSelectionRecord {
        var flags: FileSelectionFlags = []
        if isDirectory { flags.insert(.dir) }
        if isPackage { flags.insert(.package) }
        if isCurrentFolder { flags.insert(.currentFolder) }
        return FileSelectionRecord(path: path, flags: flags)
    }
}

/// Outcome of reading the front file manager's selection.
public enum SelectionReadResult: Equatable, Sendable {
    case items([SelectionReadItem], skipped: Int, durationMs: Int)
    case emptyRoute
    case tooMany
    case noFiles
    case denied
    case notRunning
    case timedOut
    case failed(Int32)
}

/// Reads other apps' objects on scope entry; live, fixture, and test doubles conform to this seam.
@MainActor
public protocol AppObjectReading: AnyObject {
    func readSelection(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    )

    func readFrontTab(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (FrontTabReadResult) -> Void
    )

    func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void)

    /// Starts reading open tabs across running browsers and streams updates until final or cancelled.
    @discardableResult
    func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void
}

/// Live object reader combining Finder selection and browser tab readers.
@MainActor
public final class LiveAppObjectReader: AppObjectReading {
    private let selectionReader: FinderSelectionReader
    private let tabReader: FrontTabReader
    private let nowPlayingReader: NowPlayingReader
    private let browserTabsReader: BrowserTabsReader

    public init(
        channel: AppleEventChannel,
        consentReader: ConsentReader,
        scheduler: Scheduler,
        log: LogSink
    ) {
        self.selectionReader = FinderSelectionReader(channel: channel)
        self.tabReader = FrontTabReader(channel: channel)
        self.nowPlayingReader = NowPlayingReader(channel: channel)
        self.browserTabsReader = BrowserTabsReader(
            channel: channel, consentReader: consentReader, scheduler: scheduler, log: log)
    }

    public func readSelection(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        selectionReader.readSelection(route: route, front: front, done: done)
    }

    public func readFrontTab(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (FrontTabReadResult) -> Void
    ) {
        tabReader.readFrontTab(route: route, front: front, done: done)
    }

    public func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void) {
        nowPlayingReader.readPlayers(done: done)
    }

    @discardableResult
    public func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void {
        browserTabsReader.readTabs(onUpdate: onUpdate)
    }
}

/// Parses `--app-objects-fixture` lines and answers without sending any Apple event.
@MainActor
public final class FixtureAppObjectReader: AppObjectReading {
    private let fixtureURL: URL

    public init(fixtureURL: URL) {
        self.fixtureURL = fixtureURL
    }

    public func readSelection(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        let _ = front
        guard !route.isEmpty else {
            done(.emptyRoute)
            return
        }
        guard let text = try? String(contentsOf: fixtureURL, encoding: .utf8) else {
            done(.failed(-1))
            return
        }
        var items: [SelectionReadItem] = []
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let parts = rawLine.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard parts.count >= 2, parts[0] == "selection" else { continue }
            let path = parts[1]
            let flagTokens = parts.count >= 3 ? Set(parts[2].split(separator: ",").map(String.init)) : []
            let isCurrent = flagTokens.contains("current")
            let isDir = isCurrent || flagTokens.contains("dir")
            let isPkg = flagTokens.contains("package")
            items.append(
                SelectionReadItem(path: path, isDirectory: isDir, isPackage: isPkg, isCurrentFolder: isCurrent)
            )
        }
        if items.count > Int(FLASH_FILE_SELECTION_MAX_ITEMS) {
            done(.tooMany)
            return
        }
        done(.items(items, skipped: 0, durationMs: 0))
    }

    public func readFrontTab(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (FrontTabReadResult) -> Void
    ) {
        guard !route.isEmpty else {
            done(.emptyRoute)
            return
        }
        guard let text = try? String(contentsOf: fixtureURL, encoding: .utf8) else {
            done(.failed(-1))
            return
        }
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let parts = rawLine.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard parts.count >= 3, parts[0] == "tab" else { continue }
            let title = parts[1]
            let url = parts[2]
            if url.utf8.count > Int(FLASH_TAB_URL_MAX_BYTES) {
                done(.urlTooLong)
                return
            }
            let flagTokens = parts.count >= 4 ? Set(parts[3].split(separator: ",").map(String.init)) : []
            let canReadingList = flagTokens.contains("reading-list")
            let bundleID = front?.bundleID ?? (route == "safari" ? "com.apple.Safari" : "com.google.Chrome")
            done(
                .tab(
                    FrontTabReadItem(title: title, url: url, bundleID: bundleID, canReadingList: canReadingList),
                    durationMs: 0
                )
            )
            return
        }
        let browserName = front?.name ?? (route == "safari" ? "Safari" : "Google Chrome")
        done(.noWindow(browserName: browserName))
    }

    public func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void) {
        guard let text = try? String(contentsOf: fixtureURL, encoding: .utf8) else {
            done(.failed(-1))
            return
        }
        var items: [NowPlayingTrackItem] = []
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let parts = rawLine.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            guard parts.count >= 7, parts[0] == "track" else { continue }
            let flagTokens = parts.count >= 8 ? Set(parts[7].split(separator: ",").map(String.init)) : []
            items.append(
                NowPlayingTrackItem(
                    token: parts[1],
                    title: parts[2],
                    artist: parts[3],
                    album: parts[4],
                    appName: parts[5],
                    bundleID: parts[6],
                    isPlaying: flagTokens.contains("playing"),
                    canFavorite: flagTokens.contains("can-favorite"),
                    isFavorited: flagTokens.contains("favorited")
                )
            )
        }
        done(.tracks(NowPlayingReader.sortTracks(items), durationMs: 0))
    }

    @discardableResult
    public func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void {
        guard let text = try? String(contentsOf: fixtureURL, encoding: .utf8) else {
            onUpdate(BrowserTabsFeedUpdate(tabs: [], states: [], keptTabs: [], isFinal: true, durationMs: 0))
            return {}
        }
        var keptTabs: [KeptBrowserTab] = []
        var states: [BrowserStateRecord] = []
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let parts = rawLine.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
            if parts.count >= 3, parts[0] == "tabs_state" {
                let state = Self.parseTabsState(parts[2])
                let flagTokens = Set(parts.dropFirst(3).flatMap { $0.split(separator: ",").map(String.init) })
                let flags: BrowserFlags = flagTokens.contains("can-reload") ? [.canReload] : []
                states.append(BrowserStateRecord(app: parts[1], state: state, flags: flags))
            } else if parts.count >= 6, parts[0] == "tabs" {
                let flagTokens = Set(parts.dropFirst(6).flatMap { $0.split(separator: ",").map(String.init) })
                keptTabs.append(
                    KeptBrowserTab(
                        app: parts[1],
                        window: parts[2],
                        tab: parts[3],
                        title: parts[4],
                        url: parts[5],
                        isActive: flagTokens.contains("active"),
                        isFrontWindow: flagTokens.contains("front")))
            }
        }
        let coreTabs = keptTabs.compactMap { $0.toCoreRecord() }
        onUpdate(
            BrowserTabsFeedUpdate(tabs: coreTabs, states: states, keptTabs: keptTabs, isFinal: true, durationMs: 0))
        return {}
    }

    private static func parseTabsState(_ token: String) -> BrowserTabsState {
        switch token {
        case "listed": return .listed
        case "reading": return .reading
        case "not_asked", "not-asked": return .notAsked
        case "denied": return .denied
        case "no_answer", "no-answer": return .noAnswer
        case "failed": return .failed
        default: return .failed
        }
    }
}

/// Timing-mode reader used when `--app-objects-fixture` is absent: never sends an Apple event.
@MainActor
public final class SkippedAppObjectReader: AppObjectReading {
    private let timingLine: (@Sendable (String) -> Void)?

    public init(timingLine: (@Sendable (String) -> Void)? = nil) {
        self.timingLine = timingLine
    }

    public func readSelection(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        let _ = (route, front)
        timingLine?("app_objects read skipped")
        done(.emptyRoute)
    }

    public func readFrontTab(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (FrontTabReadResult) -> Void
    ) {
        let _ = (route, front)
        timingLine?("app_objects read skipped")
        done(.emptyRoute)
    }

    public func readPlayers(done: @escaping @MainActor (NowPlayingReadResult) -> Void) {
        timingLine?("app_objects read skipped")
        done(.tracks([], durationMs: 0))
    }

    @discardableResult
    public func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void {
        timingLine?("app_objects read skipped")
        onUpdate(BrowserTabsFeedUpdate(tabs: [], states: [], keptTabs: [], isFinal: true, durationMs: 0))
        return {}
    }
}
