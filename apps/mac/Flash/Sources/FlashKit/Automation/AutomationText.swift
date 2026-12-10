import Foundation

/// Single home for all user-facing strings about macOS Automation permissions and refused commands.
/// Every string that names a System Settings pane has two complete sentences (one when pane names
/// are known for this macOS version, one generic fallback) so no sentence ever embeds the generic
/// fallback inside a pane path.
public enum AutomationText {
    /// Status line when macOS refused an Apple event for `target`.
    public static func deniedStatus(target: AutomationTarget, panes: PaneNames) -> String {
        if target.isSystemPower {
            return panes.areNamesKnown
                ? "Flash needs permission to restart, shut down or log out: System Settings > Privacy & Security > \(panes.automationName)"
                : "Flash needs permission to restart, shut down or log out: allow it in \(panes.automationName)"
        }
        return deniedStatus(appName: target.shownName, panes: panes)
    }

    /// Status line when macOS refused an Apple event for a dynamically addressed app (such as a browser).
    public static func deniedStatus(appName: String, panes: PaneNames) -> String {
        panes.areNamesKnown
            ? "Flash needs permission to control \(appName): System Settings > Privacy & Security > \(panes.automationName)"
            : "Flash needs permission to control \(appName): allow it in \(panes.automationName)"
    }

    public static func notRunning(_ target: AutomationTarget) -> String {
        "\(target.shownName) is not running"
    }

    public static let didNotStart = "System Events did not start"

    public static func didNotStart(for target: AutomationTarget) -> String {
        "\(target.shownName) did not start"
    }

    public static let checking = "Checking…"
    public static let waitingForMacOS = "Waiting for macOS…"

    public static func stateLabel(_ state: ConsentState) -> String {
        switch state {
        case .allowed: return "Allowed"
        case .notAsked: return "Not asked yet"
        case .denied: return "Not allowed"
        case .notRunning: return "Not running"
        case .noAnswer: return "macOS did not answer"
        case .failed(let code): return "Could not check (error \(code))"
        }
    }

    public static func rowNote(for state: ConsentState, target: AutomationTarget, panes: PaneNames) -> String? {
        switch state {
        case .notAsked:
            return "macOS asks the first time you use it"
        case .denied:
            if target.isSystemPower {
                return "Allow restart, shut down and log out for Flash in \(panes.automationName)"
            }
            return "Switch Flash's \(target.shownName) on in \(panes.automationName)"
        case .notRunning:
            return target.canStartHidden
                ? "Its state shows once it runs. Allow… starts it in the background first."
                : "Its state shows once it runs"
        case .allowed, .noAnswer, .failed:
            return nil
        }
    }

    public static func pageFooter(panes: PaneNames) -> String {
        panes.areNamesKnown
            ? "Flash lists only the apps its commands use. System Settings > Privacy & Security > \(panes.automationName) holds every app's switch."
            : "Flash lists only the apps its commands use. \(panes.automationName) hold every app's switch."
    }

    public static func deniedSheetTitle(target: AutomationTarget) -> String {
        target.isSystemPower
            ? "Flash may not restart, shut down or log out"
            : "Flash may not control \(target.shownName)"
    }

    public static func deniedSheetBody(commandTitle: String, target: AutomationTarget, panes: PaneNames) -> String {
        if target.isSystemPower {
            return panes.areNamesKnown
                ? "\(commandTitle) needs it. Allow it for Flash in System Settings > Privacy & Security > \(panes.automationName)."
                : "\(commandTitle) needs it. Allow it for Flash in \(panes.automationName)."
        }
        return panes.areNamesKnown
            ? "\(commandTitle) needs it. Switch Flash's \(target.shownName) on in System Settings > Privacy & Security > \(panes.automationName)."
            : "\(commandTitle) needs it. Switch Flash's \(target.shownName) on in \(panes.automationName)."
    }
}
