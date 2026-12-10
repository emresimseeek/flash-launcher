import CFlash
import Carbon
import CoreServices
import Foundation

/// Live Finder selection reader over `AppleEventChannel` (`flash.appobjects` serial queue).
@MainActor
public final class FinderSelectionReader {
    /// Which Finder Apple-event route reads the selection: `urlProperty` asks for `pURL` of `sele`
    /// directly; `aliasList` is the named fallback asking for `sele as alias list`.
    public enum Route: Equatable, Sendable {
        case urlProperty
        case aliasList
    }

    /// Active route chosen for live reads.
    public static let route: Route = .urlProperty

    private static let finderBundleID = "com.apple.finder"
    private let channel: AppleEventChannel
    private let route: Route
    private let statQueue = DispatchQueue(label: "flash.appobjects.stat", qos: .utility)

    public init(channel: AppleEventChannel, route: Route = FinderSelectionReader.route) {
        self.channel = channel
        self.route = route
    }

    /// Builds the selection `core/getd` request for `route` without sending it.
    public static func selectionRequest(route: Route) -> AppleEventRequest {
        switch route {
        case .urlProperty:
            return AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAEGetData),
                target: .bundle(finderBundleID),
                waitsForReply: true,
                directObject: .specifier(
                    SpecifierPath(
                        root: .application,
                        steps: [.property(fourCharCode("sele")), .property(fourCharCode("pURL"))])),
                expectedReply: .texts,
                queue: .appObjects)
        case .aliasList:
            return AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAEGetData),
                target: .bundle(finderBundleID),
                waitsForReply: true,
                directObject: .specifier(
                    SpecifierPath(root: .application, steps: [.property(fourCharCode("sele"))])),
                requestedType: fourCharCode("alst"),
                expectedReply: .fileURLs,
                queue: .appObjects)
        }
    }

    /// Builds the insertion-location (`pins`) `core/getd` request used when nothing is selected.
    public static func insertionLocationRequest(route: Route) -> AppleEventRequest {
        switch route {
        case .urlProperty:
            return AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAEGetData),
                target: .bundle(finderBundleID),
                waitsForReply: true,
                directObject: .specifier(
                    SpecifierPath(
                        root: .application,
                        steps: [.property(fourCharCode("pins")), .property(fourCharCode("pURL"))])),
                expectedReply: .texts,
                queue: .appObjects)
        case .aliasList:
            return AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAEGetData),
                target: .bundle(finderBundleID),
                waitsForReply: true,
                directObject: .specifier(
                    SpecifierPath(root: .application, steps: [.property(fourCharCode("pins"))])),
                requestedType: fourCharCode("alis"),
                expectedReply: .fileURLs,
                queue: .appObjects)
        }
    }

    public func readSelection(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        let _ = front
        guard route == "finder" else {
            done(.emptyRoute)
            return
        }
        let started = ContinuousClock.now
        let request = Self.selectionRequest(route: self.route)
        channel.send(request, startsWithoutWindow: false) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent(let reply):
                let parsed = Self.extractURLs(from: reply, route: self.route)
                if parsed.totalCount > Int(FLASH_FILE_SELECTION_MAX_ITEMS) {
                    done(.tooMany)
                    return
                }
                if parsed.totalCount == 0 {
                    self.readInsertionLocation(started: started, done: done)
                    return
                }
                if parsed.urls.isEmpty {
                    done(.noFiles)
                    return
                }
                self.statURLs(
                    parsed.urls, isCurrentFolder: false, skipped: parsed.skipped, started: started, done: done)
            case .denied:
                done(.denied)
            case .notRunning:
                done(.notRunning)
            case .didNotStart:
                done(.notRunning)
            case .failed(let code):
                done(Self.mapFailureCode(code))
            }
        }
    }

    private func readInsertionLocation(
        started: ContinuousClock.Instant,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        let request = Self.insertionLocationRequest(route: self.route)
        channel.send(request, startsWithoutWindow: false) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent(let reply):
                let parsed = Self.extractURLs(from: reply, route: self.route)
                guard let folderURL = parsed.urls.first else {
                    done(.noFiles)
                    return
                }
                self.statURLs([folderURL], isCurrentFolder: true, skipped: 0, started: started, done: done)
            case .denied:
                done(.denied)
            case .notRunning, .didNotStart:
                done(.notRunning)
            case .failed(let code):
                done(Self.mapFailureCode(code))
            }
        }
    }

    private func statURLs(
        _ urls: [URL],
        isCurrentFolder: Bool,
        skipped: Int,
        started: ContinuousClock.Instant,
        done: @escaping @MainActor (SelectionReadResult) -> Void
    ) {
        statQueue.async {
            let items: [SelectionReadItem] = urls.map { url in
                let values = try? url.resourceValues(forKeys: [.isDirectoryKey, .isPackageKey])
                let isDir = isCurrentFolder || (values?.isDirectory ?? false)
                let isPkg = values?.isPackage ?? false
                return SelectionReadItem(
                    path: url.path,
                    isDirectory: isDir,
                    isPackage: isPkg,
                    isCurrentFolder: isCurrentFolder
                )
            }
            let elapsed = started.duration(to: .now)
            let oneMillisecond = Duration.milliseconds(1)
            let ms = Int(elapsed / oneMillisecond)
            Task { @MainActor in
                done(.items(items, skipped: skipped, durationMs: max(0, ms)))
            }
        }
    }

    private static func extractURLs(from reply: AppleEventReply, route: Route) -> (
        urls: [URL], skipped: Int, totalCount: Int
    ) {
        switch route {
        case .urlProperty:
            let texts = reply.texts ?? []
            var urls: [URL] = []
            var skipped = 0
            for text in texts {
                if let url = URL(string: text), url.isFileURL {
                    urls.append(url)
                } else {
                    skipped += 1
                }
            }
            return (urls, skipped, texts.count)
        case .aliasList:
            let raw = reply.fileURLs ?? []
            let urls = raw.filter(\.isFileURL)
            return (urls, raw.count - urls.count, raw.count)
        }
    }

    private static func mapFailureCode(_ code: Int32) -> SelectionReadResult {
        switch code {
        case Int32(errAEEventNotPermitted):
            return .denied
        case Int32(procNotFound):
            return .notRunning
        case Int32(errAETimeout):
            return .timedOut
        default:
            return .failed(code)
        }
    }
}
