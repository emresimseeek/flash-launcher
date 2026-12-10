import AppKit
import Foundation
import UniformTypeIdentifiers

extension AppDelegate {
    /// Exposes the Fast Video Compressor, Trimmer & Audio Extractor controller stored on `model`.
    public var videoTools: VideoToolsController? {
        get { model.videoTools }
        set { model.videoTools = newValue }
    }

    /// Wires Fast Video Tools HUD into `AppDelegate` with lazy AVFoundation and zero idle sessions.
    func wireVideoTools(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any VideoToolsDriver
        if isRecordMode {
            driver = RecordingVideoToolsDriver()
        } else {
            driver = LiveVideoToolsDriver()
        }
        let tools = VideoToolsController(
            driver: driver,
            pickSourceURL: {
                guard !isRecordMode else { return nil }
                let panel = NSOpenPanel()
                panel.title = "Choose Video File"
                panel.allowedContentTypes = [.movie, .video]
                panel.canChooseFiles = true
                panel.canChooseDirectories = false
                panel.allowsMultipleSelection = false
                return panel.runModal() == .OK ? panel.url : nil
            },
            log: services.log
        )
        tools.onStateChange = { [weak self] snapshot in
            self?.model.isVideoToolsVisible = snapshot.isShown
            self?.model.videoToolsSummary = self?.videoTools?.summaryText ?? VideoToolsModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let durationSec = Int(snapshot.sourceDurationSeconds.rounded())
                self?.probe.write(
                    "video_tools shown=\(shownFlag) mode=\(snapshot.mode.rawValue) preset=\(snapshot.preset.rawValue) durationSec=\(durationSec)"
                )
            }
        }
        tools.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        videoTools = tools
        model.isVideoToolsVisible = tools.isShown
        model.videoToolsSummary = tools.summaryText
    }

    /// Toggles the Fast Video Tools HUD visibility.
    public func toggleVideoTools() {
        _ = videoTools?.toggle()
    }

    /// Opens the Fast Video Tools HUD directly in Compress mode.
    public func openVideoToolsCompress() {
        videoTools?.show(mode: .compress)
    }

    /// Opens the Fast Video Tools HUD directly in Audio (.m4a) extraction mode.
    public func openVideoToolsExtractAudio() {
        videoTools?.show(mode: .extractAudio)
    }

    /// Cancels any active export, destroys the panel, and clears references on app shutdown.
    func shutdownVideoTools() {
        videoTools?.shutdown()
        videoTools = nil
        model.isVideoToolsVisible = false
        model.videoToolsSummary = VideoToolsModel().summaryText
    }
}
