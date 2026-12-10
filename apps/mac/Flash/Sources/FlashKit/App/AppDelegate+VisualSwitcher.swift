import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Visual Window Switcher overlay controller stored on `model`.
    public var visualSwitcher: VisualSwitcherController? {
        get { model.visualSwitcher }
        set { model.visualSwitcher = newValue }
    }

    /// Wires the Visual Window Switcher into `AppDelegate` with zero idle panels, timers, or scans.
    func wireVisualSwitcher(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any VisualSwitcherDriver
        if isRecordMode {
            driver = RecordingVisualSwitcherDriver()
        } else {
            driver = LiveVisualSwitcherDriver()
        }
        let switcher = VisualSwitcherController(
            driver: driver,
            log: services.log
        )
        switcher.onStateChange = { [weak self] snapshot, activated in
            self?.model.isVisualSwitcherVisible = snapshot.isShown
            self?.model.visualSwitcherSummary = self?.visualSwitcher?.summaryText ?? VisualSwitcherModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let activatedFlag = activated ? 1 : 0
                self?.probe.write(
                    "visual_switcher shown=\(shownFlag) total=\(snapshot.totalCount) filtered=\(snapshot.cards.count) activated=\(activatedFlag)"
                )
            }
        }
        switcher.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        visualSwitcher = switcher
        model.isVisualSwitcherVisible = switcher.isShown
        model.visualSwitcherSummary = switcher.summaryText
    }

    /// Toggles the Visual Window Switcher card grid overlay.
    public func toggleVisualSwitcher() {
        _ = visualSwitcher?.toggle()
    }

    /// Opens the Visual Window Switcher (selecting the previous window by default) or advances to the next card.
    public func openOrAdvanceVisualSwitcher() {
        visualSwitcher?.openOrAdvance()
    }

    /// Unconditionally tears down the Visual Window Switcher overlay and clears references on shutdown.
    func shutdownVisualSwitcher() {
        visualSwitcher?.shutdown()
        visualSwitcher = nil
        model.isVisualSwitcherVisible = false
        model.visualSwitcherSummary = VisualSwitcherModel().summaryText
    }
}
