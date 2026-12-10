import Foundation

/// Callbacks and state connecting `LauncherController` to app-object scopes and actions.
@MainActor
public struct AppObjectsHooks {
    public var frontAppOverride: String?
    public var shownOverBundleID: String?
    public var pendingSelectionRoute: String = ""
    public var pendingTabRoute: String = ""
    public var fileSelectionEmptyText: String = "Reading the Finder selection\u{2026}"
    public var frontTabEmptyText: String = "Reading the current tab\u{2026}"
    public var nowPlayingEmptyText: String = "Reading players\u{2026}"
    public var browserTabsEmptyText: String = "Reading tabs\u{2026}"
    public var onFileSelectionScope: (@MainActor (_ route: String, _ front: FrontApp?) -> Void)?
    public var onLeaveFileSelectionScope: (@MainActor () -> Void)?
    public var onFileSelectionReRead: (@MainActor () -> Void)?
    public var onFrontTabScope: (@MainActor (_ route: String, _ front: FrontApp?) -> Void)?
    public var onLeaveFrontTabScope: (@MainActor () -> Void)?
    public var onNowPlayingScope: (@MainActor () -> Void)?
    public var onLeaveNowPlayingScope: (@MainActor () -> Void)?
    public var onBrowserTabsScope: (@MainActor () -> Void)?
    public var onLeaveBrowserTabsScope: (@MainActor () -> Void)?
    public var onBrowserTabsReRead: (@MainActor () -> Void)?
    public var showInfoPerformer: ShowInfoPerformer?
    public var selectionActions: SelectionActions?
    public var readingListPerformer: ReadingListPerformer?
    public var playerActions: PlayerActionPerformer?
    public var tabCommands: TabCommands?
    public var keptSelectionPaths: (@MainActor () -> [String])?
    public var keptFrontTab: (@MainActor () -> FrontTabReadItem?)?
    public var keptTracks: (@MainActor () -> [NowPlayingTrackItem])?
    public var keptBrowserTabs: (@MainActor () -> [KeptBrowserTab])?
    public var onAutomationDenied: (@MainActor (_ message: String, _ target: String, _ title: String) -> Void)?

    public init() {}
}
