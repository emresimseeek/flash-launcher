import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Scrolling Capture Stitcher HUD controller stored on `model`.
    public var scrollStitcher: ScrollStitcherController? {
        get { model.scrollStitcher }
        set { model.scrollStitcher = newValue }
    }

    /// Wires Scrolling Capture Stitcher into `AppDelegate` with zero idle panels or timers.
    func wireScrollStitcher(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any ScrollStitcherDriver
        if isRecordMode {
            driver = RecordingScrollStitcherDriver()
        } else {
            driver = LiveScrollStitcherDriver()
        }
        let stitcher = ScrollStitcherController(
            driver: driver,
            log: services.log
        )
        stitcher.onStateChange = { [weak self] snapshot, action in
            self?.model.isScrollStitcherVisible = snapshot.isShown
            self?.model.scrollStitcherSummary =
                self?.scrollStitcher?.summaryText ?? ScrollStitcherModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write(
                    "scroll_stitcher shown=\(shownFlag) frames=\(snapshot.frames.count) height=\(snapshot.estimatedHeight) overlap=\(snapshot.totalOverlapPx) action=\(action)"
                )
            }
        }
        stitcher.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        scrollStitcher = stitcher
        model.isScrollStitcherVisible = stitcher.isShown
        model.scrollStitcherSummary = stitcher.summaryText
    }

    /// Toggles the Scrolling Capture Stitcher HUD visibility.
    public func toggleScrollStitcher() {
        _ = scrollStitcher?.toggle()
    }

    /// Opens the Scrolling Capture Stitcher and appends the current clipboard image if present.
    public func pasteFrameIntoScrollStitcher() {
        _ = scrollStitcher?.addFromClipboard()
    }

    /// Unconditionally releases queued frames, destroys HUD panel, and clears references on shutdown.
    func shutdownScrollStitcher() {
        scrollStitcher?.shutdown()
        scrollStitcher = nil
        model.isScrollStitcherVisible = false
        model.scrollStitcherSummary = ScrollStitcherModel().summaryText
    }
}
