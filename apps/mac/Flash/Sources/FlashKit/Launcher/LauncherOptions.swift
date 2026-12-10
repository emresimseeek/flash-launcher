import Foundation

/// Which screen the launcher panel opens on.
public enum ShowOnPolicy: String, Equatable, Sendable {
    case mouse
    case activeWindow = "active_window"
    case primary
}

/// Effective `[launcher]` settings handed from `AppDelegate` to `LauncherController`.
public struct LauncherOptions: Equatable, Sendable {
    public var showOn: ShowOnPolicy
    public var popToRootSeconds: Int
    public var inputSourceMacOS: String
    public var vimNavigationKeys: Bool

    public init(
        showOn: ShowOnPolicy = .mouse,
        popToRootSeconds: Int = 0,
        inputSourceMacOS: String = "",
        vimNavigationKeys: Bool = false
    ) {
        self.showOn = showOn
        self.popToRootSeconds = popToRootSeconds
        self.inputSourceMacOS = inputSourceMacOS
        self.vimNavigationKeys = vimNavigationKeys
    }
}
