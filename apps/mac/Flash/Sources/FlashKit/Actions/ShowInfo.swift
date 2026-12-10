import AppKit
import Carbon
import CoreServices
import Foundation

/// Outcome of requesting Finder's Get Info window (`Show Info`, Cmd+I).
public enum ShowInfoOutcome: Equatable, Sendable {
    case succeeded(shownCount: Int, capped: Bool)
    case denied(String, target: String)
    case failed(String)
}

/// Opens Finder's information window for one or more file, folder, or app paths.
@MainActor
public final class ShowInfoPerformer {
    /// Maximum info windows opened from a single summary-row Show Info action: Finder opens one
    /// window per item, so opening more than ten buries the screen.
    public static let summaryItemCap = 10

    private static let finderBundleID = "com.apple.finder"

    private let channel: AppleEventChannel
    private let recordMode: Bool
    private let hidePanel: @MainActor () -> Void
    private let activateFinder: @MainActor () -> Void
    private let timingLine: (@Sendable (String) -> Void)?
    private let panes: PaneNames

    public init(
        channel: AppleEventChannel,
        recordMode: Bool,
        hidePanel: @escaping @MainActor () -> Void,
        activateFinder: @escaping @MainActor () -> Void = ShowInfoPerformer.defaultActivateFinder,
        timingLine: (@Sendable (String) -> Void)? = nil,
        panes: PaneNames = .current
    ) {
        self.channel = channel
        self.recordMode = recordMode
        self.hidePanel = hidePanel
        self.activateFinder = activateFinder
        self.timingLine = timingLine
        self.panes = panes
    }

    /// Default Finder activation path using `NSWorkspace.shared.openApplication(at:configuration:)`.
    public static func defaultActivateFinder() {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: finderBundleID) else { return }
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        NSWorkspace.shared.openApplication(at: url, configuration: config, completionHandler: nil)
    }

    /// Builds the `aevt/odoc` request targeting `information window` (`iwnd`) of each file URL.
    public static func makeRequest(paths: [String]) -> AppleEventRequest {
        let specifiers = paths.map { path in
            SpecifierPath(
                root: .fileURL(URL(fileURLWithPath: path)),
                steps: [.property(fourCharCode("iwnd"))])
        }
        return AppleEventRequest(
            eventClass: AEEventClass(kCoreEventClass),
            eventID: AEEventID(kAEOpenDocuments),
            target: .bundle(finderBundleID),
            waitsForReply: true,
            directObject: .specifiers(specifiers),
            expectedReply: .none,
            queue: .system)
    }

    /// Opens Finder's Get Info window(s) for `paths`. Caps at `summaryItemCap` when `capForSummary` is true.
    public func showInfo(
        paths: [String],
        capForSummary: Bool = false,
        done: @escaping @MainActor (ShowInfoOutcome) -> Void
    ) {
        let nonEmpty = paths.filter { !$0.isEmpty }
        guard !nonEmpty.isEmpty else {
            done(.failed("Show Info failed"))
            return
        }
        let capped = capForSummary && nonEmpty.count > Self.summaryItemCap
        let effective = capped ? Array(nonEmpty.prefix(Self.summaryItemCap)) : nonEmpty

        if recordMode {
            timingLine?("app_object show_info items=\(effective.count)")
            hidePanel()
            done(.succeeded(shownCount: effective.count, capped: capped))
            return
        }

        hidePanel()
        let request = Self.makeRequest(paths: effective)
        let target = AutomationTarget.byID(AutomationTarget.finderID)
        channel.send(request, startsWithoutWindow: false) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent:
                self.activateFinder()
                done(.succeeded(shownCount: effective.count, capped: capped))
            case .denied:
                let message =
                    target.map { AutomationText.deniedStatus(target: $0, panes: self.panes) }
                    ?? "Flash needs permission to control Finder."
                done(.denied(message, target: AutomationTarget.finderID))
            case .notRunning, .didNotStart:
                let message = target.map { AutomationText.notRunning($0) } ?? "Finder is not running"
                done(.failed(message))
            case .failed(let code):
                done(.failed("Show Info failed (error \(code))"))
            }
        }
    }
}
