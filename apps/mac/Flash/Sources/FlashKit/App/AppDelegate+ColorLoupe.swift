import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Exposes the Screen Color Loupe & Live Contrast Checker controller stored on `model`.
    public var colorLoupe: ColorLoupeController? {
        get { model.colorLoupe }
        set { model.colorLoupe = newValue }
    }

    /// Wires Screen Color Loupe & Live Contrast Checker into `AppDelegate` with zero timers while off.
    func wireColorLoupe(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any ColorLoupeDriver
        if isRecordMode {
            driver = RecordingColorLoupeDriver()
        } else {
            driver = LiveColorLoupeDriver()
        }
        let pasteboard = services.pasteboard
        let loupe = ColorLoupeController(
            driver: driver,
            copyText: { text in
                pasteboard.copy(text)
            },
            log: services.log
        )
        loupe.onStateChange = { [weak self] snapshot in
            self?.model.isColorLoupeVisible = snapshot.isShown
            let summary = "\(snapshot.formattedActiveColor) \u{00B7} \(snapshot.contrast.formatLine())"
            self?.model.colorLoupeSummary = summary
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let fmt = snapshot.format.rawValue
                let wcag = snapshot.contrast.level.rawValue
                self?.probe.write("color_loupe shown=\(shownFlag) format=\(fmt) wcag=\(wcag)")
            }
        }
        loupe.onStatus = { [weak controller] text in
            controller?.handlePluginToast(
                PluginToastEvent(
                    plugin: "native.color",
                    style: .success,
                    isHud: true,
                    title: text,
                    icon: "check"
                ))
        }
        colorLoupe = loupe
        model.isColorLoupeVisible = loupe.isShown
        model.colorLoupeSummary = loupe.summaryText
    }

    /// Toggles the Screen Color Loupe & Contrast panel visibility.
    public func toggleColorLoupe() {
        _ = colorLoupe?.toggle()
    }

    /// Launches the zero-permission `NSColorSampler` magnifier for `target`.
    public func pickColorLoupe(target: ColorLoupePickTarget = .active) {
        colorLoupe?.pick(target: target)
    }

    /// Cycles the active Color Loupe format (`HEX -> RGB -> HSL`).
    public func cycleColorLoupeFormat() {
        _ = colorLoupe?.cycleFormat()
    }

    /// Swaps the pinned Foreground / Background contrast pair.
    public func swapColorLoupePair() {
        colorLoupe?.swapContrastPair()
    }

    /// Hides the Color Loupe panel and clears references cleanly on app shutdown.
    func shutdownColorLoupe() {
        colorLoupe?.shutdown()
        colorLoupe = nil
        model.isColorLoupeVisible = false
        model.colorLoupeSummary = ColorLoupeModel().summaryText
    }
}
