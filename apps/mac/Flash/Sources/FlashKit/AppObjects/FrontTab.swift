import CFlash
import Carbon
import CoreServices
import FlashCore
import Foundation

/// Active browser tab returned by `AppObjectReading`.
public struct FrontTabReadItem: Equatable, Sendable {
    public var title: String
    public var url: String
    public var bundleID: String
    public var canReadingList: Bool

    public init(title: String, url: String, bundleID: String, canReadingList: Bool) {
        self.title = title
        self.url = url
        self.bundleID = bundleID
        self.canReadingList = canReadingList
    }

    /// Converts to the core feed record, truncating overly long titles at a UTF-8 character boundary.
    public func toCoreRecord() -> TabRecord {
        let clampedTitle = Self.truncateUTF8(title, maxBytes: Int(FLASH_APP_MAX_STRING_BYTES))
        var flags: TabFlags = []
        if canReadingList {
            flags.insert(.canReadingList)
        }
        return TabRecord(title: clampedTitle, url: url, iconKey: bundleID, flags: flags)
    }

    /// Truncates `text` to at most `maxBytes` UTF-8 bytes on a character boundary.
    public static func truncateUTF8(_ text: String, maxBytes: Int) -> String {
        guard text.utf8.count > maxBytes else { return text }
        var bytes = 0
        var end = text.startIndex
        for idx in text.indices {
            let next = text.index(after: idx)
            let charBytes = text[idx..<next].utf8.count
            if bytes + charBytes > maxBytes {
                break
            }
            bytes += charBytes
            end = next
        }
        return String(text[..<end])
    }
}

/// Outcome of reading the frontmost browser's active tab.
public enum FrontTabReadResult: Equatable, Sendable {
    case tab(FrontTabReadItem, durationMs: Int)
    case emptyRoute
    case noWindow(browserName: String)
    case denied(browserName: String)
    case notRunning(browserName: String)
    case timedOut(browserName: String)
    case urlTooLong
    case failed(Int32)
}

/// Live browser active-tab reader over `AppleEventChannel` (`flash.appobjects` serial queue).
@MainActor
public final class FrontTabReader {
    private static let safariBundleID = "com.apple.Safari"
    private static let chromeBundleID = "com.google.Chrome"

    private let channel: AppleEventChannel

    public init(channel: AppleEventChannel) {
        self.channel = channel
    }

    /// Builds the `core/getd` request for the active tab's URL without sending it.
    public static func urlRequest(route: String, bundleID: String) -> AppleEventRequest? {
        let steps: [SpecifierStep]
        switch route {
        case "safari":
            steps = [
                .element(fourCharCode("cwin"), index: 1),
                .property(fourCharCode("cTab")),
                .property(fourCharCode("pURL")),
            ]
        case "chromium":
            steps = [
                .element(fourCharCode("cwin"), index: 1),
                .property(fourCharCode("acTa")),
                .property(fourCharCode("URL ")),
            ]
        default:
            return nil
        }
        return AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .frontApp(bundleID),
            waitsForReply: true,
            directObject: .specifier(SpecifierPath(root: .application, steps: steps)),
            expectedReply: .text,
            queue: .appObjects)
    }

    /// Builds the `core/getd` request for the active tab's title without sending it.
    public static func titleRequest(route: String, bundleID: String) -> AppleEventRequest? {
        let steps: [SpecifierStep]
        switch route {
        case "safari":
            steps = [
                .element(fourCharCode("cwin"), index: 1),
                .property(fourCharCode("cTab")),
                .property(fourCharCode("pnam")),
            ]
        case "chromium":
            steps = [
                .element(fourCharCode("cwin"), index: 1),
                .property(fourCharCode("acTa")),
                .property(fourCharCode("pnam")),
            ]
        default:
            return nil
        }
        return AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .frontApp(bundleID),
            waitsForReply: true,
            directObject: .specifier(SpecifierPath(root: .application, steps: steps)),
            expectedReply: .text,
            queue: .appObjects)
    }

    /// Reads the active tab's URL and title from the captured browser.
    public func readFrontTab(
        route: String,
        front: FrontApp?,
        done: @escaping @MainActor (FrontTabReadResult) -> Void
    ) {
        guard !route.isEmpty else {
            done(.emptyRoute)
            return
        }
        let bundleID = Self.resolvedBundleID(route: route, front: front)
        let browserName = Self.resolvedBrowserName(route: route, front: front)
        guard let urlReq = Self.urlRequest(route: route, bundleID: bundleID),
            let titleReq = Self.titleRequest(route: route, bundleID: bundleID)
        else {
            done(.emptyRoute)
            return
        }
        let startedAt = uptimeNanoseconds()
        channel.send(urlReq) { [weak self] urlOutcome in
            guard let self else { return }
            switch urlOutcome {
            case .sent(let reply):
                let url = reply.text ?? ""
                if url.isEmpty {
                    done(.noWindow(browserName: browserName))
                    return
                }
                if url.utf8.count > Int(FLASH_TAB_URL_MAX_BYTES) {
                    done(.urlTooLong)
                    return
                }
                self.channel.send(titleReq) { titleOutcome in
                    let elapsedMs = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
                    switch titleOutcome {
                    case .sent(let titleReply):
                        let item = FrontTabReadItem(
                            title: titleReply.text ?? "",
                            url: url,
                            bundleID: bundleID,
                            canReadingList: route == "safari")
                        done(.tab(item, durationMs: elapsedMs))
                    default:
                        done(Self.mapFailure(titleOutcome, browserName: browserName))
                    }
                }
            default:
                done(Self.mapFailure(urlOutcome, browserName: browserName))
            }
        }
    }

    private static func resolvedBundleID(route: String, front: FrontApp?) -> String {
        if let id = front?.bundleID, !id.isEmpty {
            return id
        }
        return route == "safari" ? safariBundleID : chromeBundleID
    }

    private static func resolvedBrowserName(route: String, front: FrontApp?) -> String {
        if let name = front?.name, !name.isEmpty {
            return name
        }
        return route == "safari" ? "Safari" : "Google Chrome"
    }

    private static func mapFailure(_ outcome: SendOutcome, browserName: String) -> FrontTabReadResult {
        switch outcome {
        case .sent:
            return .failed(Int32(errAECoercionFail))
        case .denied:
            return .denied(browserName: browserName)
        case .notRunning:
            return .notRunning(browserName: browserName)
        case .didNotStart:
            return .failed(Int32(procNotFound))
        case .failed(let code):
            if code == Int32(errAENoSuchObject) {
                return .noWindow(browserName: browserName)
            }
            if code == Int32(errAETimeout) {
                return .timedOut(browserName: browserName)
            }
            if code == Int32(procNotFound) {
                return .notRunning(browserName: browserName)
            }
            return .failed(code)
        }
    }
}

/// Outcome of adding a page to Safari's Reading List.
public enum ReadingListOutcome: Equatable, Sendable {
    case succeeded
    case denied(String, target: String)
    case failed(String)
}

/// Performs `RowActionKind.addToReadingList` via Safari's `sfri/arli` Apple event on `flash.system`.
@MainActor
public final class ReadingListPerformer {
    public static let safariBundleID = "com.apple.Safari"

    private let channel: AppleEventChannel
    private let recordMode: Bool
    private let timingLine: (@Sendable (String) -> Void)?

    public init(
        channel: AppleEventChannel,
        recordMode: Bool = false,
        timingLine: (@Sendable (String) -> Void)? = nil
    ) {
        self.channel = channel
        self.recordMode = recordMode
        self.timingLine = timingLine
    }

    /// Builds the `sfri/arli` Apple event request for Safari without sending it.
    public static func request(url: String, title: String, bundleID: String = safariBundleID) -> AppleEventRequest {
        var params: [FourCharCode: AppleEventValue] = [:]
        if !title.isEmpty {
            params[fourCharCode("rlit")] = .text(title)
        }
        return AppleEventRequest(
            eventClass: AEEventClass(fourCharCode("sfri")),
            eventID: AEEventID(fourCharCode("arli")),
            target: .frontApp(bundleID),
            waitsForReply: true,
            directObject: .text(url),
            parameters: params,
            expectedReply: .none,
            queue: .system)
    }

    /// Adds `url` (with optional `title`) to Safari's Reading List. Keeps the panel open.
    public func add(
        url: String,
        title: String,
        bundleID: String = safariBundleID,
        done: @escaping @MainActor (ReadingListOutcome) -> Void
    ) {
        guard !url.isEmpty else {
            done(.failed("Add to Reading List failed"))
            return
        }
        if recordMode {
            timingLine?("app_object reading_list items=1")
            done(.succeeded)
            return
        }
        let targetBundle = bundleID.isEmpty ? Self.safariBundleID : bundleID
        let req = Self.request(url: url, title: title, bundleID: targetBundle)
        channel.send(req) { outcome in
            switch outcome {
            case .sent:
                done(.succeeded)
            case .denied:
                let message = AutomationText.deniedStatus(appName: "Safari", panes: .current)
                done(.denied(message, target: AutomationTarget.browsersID))
            case .notRunning:
                done(.failed("Safari is not running"))
            case .didNotStart:
                done(.failed("Safari is not running"))
            case .failed(let code):
                done(.failed("Add to Reading List failed (error \(code))"))
            }
        }
    }
}
