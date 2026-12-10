import AppKit
import Foundation

/// Draws a blurred album-art image aspect-filled across the view in `draw(_:)` so AppKit
/// never wipes the backing layer contents on redraw.
@MainActor
public final class MediaAmbientBackdropView: NSView {
    private var backdropImage: NSImage?
    private var imageAlpha: CGFloat = SurfaceCraftMetrics.mediaBackdropAlphaDark

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func setBackdrop(_ image: NSImage?, alpha: CGFloat) {
        backdropImage = image
        imageAlpha = alpha
        needsDisplay = true
    }

    public func setAlpha(_ alpha: CGFloat) {
        imageAlpha = alpha
        needsDisplay = true
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard let image = backdropImage, image.size.width > 0, image.size.height > 0,
            bounds.width > 0, bounds.height > 0, imageAlpha > 0
        else { return }
        let scale = max(bounds.width / image.size.width, bounds.height / image.size.height)
        let drawW = image.size.width * scale
        let drawH = image.size.height * scale
        let dest = NSRect(
            x: (bounds.width - drawW) / SurfaceCraftMetrics.mediaHalfRadiusDivisor,
            y: (bounds.height - drawH) / SurfaceCraftMetrics.mediaHalfRadiusDivisor,
            width: drawW,
            height: drawH
        )
        image.draw(in: dest, from: .zero, operation: .sourceOver, fraction: imageAlpha)
    }
}

/// Auto-sizing gradient scrim view layered over the blurred album art backdrop.
@MainActor
public final class MediaBackdropScrimView: NSView {
    private let gradient = CAGradientLayer()

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        gradient.startPoint = VisualPrimitiveMetrics.backdropStartPoint
        gradient.endPoint = VisualPrimitiveMetrics.backdropEndPoint
        layer?.addSublayer(gradient)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public func setColors(_ colors: [CGColor]) {
        gradient.colors = colors
    }

    public override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        gradient.frame = bounds
        CATransaction.commit()
    }
}

/// Flipped vertical stack so `y = 0` is always the top lyric line inside `FlippedClipView`.
@MainActor
final class FlippedLyricsStackView: NSStackView {
    override var isFlipped: Bool { true }
}

extension MediaControllerSurfaceView {
    func setupAudioBar() {
        audioDivider.wantsLayer = true
        audioDivider.translatesAutoresizingMaskIntoConstraints = false

        muteButton.isBordered = false
        muteButton.bezelStyle = .regularSquare
        muteButton.title = ""
        muteButton.refusesFirstResponder = true
        muteButton.target = self
        muteButton.action = #selector(muteClicked)
        muteButton.setAccessibilityLabel("Toggle Mute")
        muteButton.translatesAutoresizingMaskIntoConstraints = false

        volumeSlider.isContinuous = true
        volumeSlider.refusesFirstResponder = true
        volumeSlider.target = self
        volumeSlider.action = #selector(volumeSlid(_:))
        volumeSlider.setAccessibilityIdentifier("flash.media.volume")
        volumeSlider.setAccessibilityLabel("Output Volume")
        volumeSlider.translatesAutoresizingMaskIntoConstraints = false

        volumePercentLabel.font = SurfaceCraftMetrics.mediaVolumeFont
        volumePercentLabel.textColor = FlashColor.textSecondary
        volumePercentLabel.alignment = .right
        volumePercentLabel.translatesAutoresizingMaskIntoConstraints = false

        outputPopup.font = SurfaceCraftMetrics.mediaPillFont
        outputPopup.refusesFirstResponder = true
        outputPopup.target = self
        outputPopup.action = #selector(outputDevicePicked(_:))
        outputPopup.setAccessibilityIdentifier("flash.media.outputDevice")
        outputPopup.setAccessibilityLabel("Audio Output Device")
        outputPopup.translatesAutoresizingMaskIntoConstraints = false
    }

    func buildAudioBarStack() -> NSStackView {
        let volumeGroup = NSStackView(views: [muteButton, volumeSlider, volumePercentLabel])
        volumeGroup.orientation = .horizontal
        volumeGroup.alignment = .centerY
        volumeGroup.spacing = SurfaceCraftMetrics.mediaAudioGap
        volumeGroup.translatesAutoresizingMaskIntoConstraints = false

        let audioSpacer = NSView()
        audioSpacer.translatesAutoresizingMaskIntoConstraints = false

        let audioBar = NSStackView(views: [volumeGroup, audioSpacer, outputPopup])
        audioBar.orientation = .horizontal
        audioBar.alignment = .centerY
        audioBar.spacing = SurfaceCraftMetrics.mediaAudioGap
        audioBar.translatesAutoresizingMaskIntoConstraints = false

        NSLayoutConstraint.activate([
            muteButton.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaSmallButtonSize),
            muteButton.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaSmallButtonSize),
            volumeSlider.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaVolumeSliderWidth),
            volumePercentLabel.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaVolumePctWidth),
            outputPopup.widthAnchor.constraint(
                greaterThanOrEqualToConstant: SurfaceCraftMetrics.mediaDevicePopupMinWidth),
        ])
        return audioBar
    }
    func renderLyrics(_ result: TrackLyricsResult, for track: NowPlayingTrackItem) {
        clearLyricsStack()
        syncedLines = []
        syncedButtons = []
        highlightedLyricIndex = nil

        switch result {
        case .synced(let lines):
            lyricsModeBadge.stringValue = "SYNCED"
            syncedLines = lines
            for (idx, line) in lines.enumerated() {
                let btn = NSButton(title: line.text, target: self, action: #selector(syncedLineClicked(_:)))
                btn.tag = idx
                btn.isBordered = false
                btn.alignment = .left
                btn.lineBreakMode = .byWordWrapping
                btn.font = SurfaceCraftMetrics.mediaLyricsInactiveFont
                btn.contentTintColor = FlashColor.textTertiary
                btn.refusesFirstResponder = true
                btn.translatesAutoresizingMaskIntoConstraints = false
                lyricsStack.addArrangedSubview(btn)
                btn.widthAnchor.constraint(equalTo: lyricsStack.widthAnchor).isActive = true
                syncedButtons.append(btn)
            }
            DispatchQueue.main.async { [weak self] in
                self?.updateSyncedLyricHighlight(forceScroll: true)
            }

        case .plain(let text):
            lyricsModeBadge.stringValue = "PLAIN"
            let label = NSTextField(wrappingLabelWithString: text)
            label.font = SurfaceCraftMetrics.mediaLyricsPlainFont
            label.textColor = FlashColor.textSecondary
            label.isSelectable = true
            label.translatesAutoresizingMaskIntoConstraints = false
            lyricsStack.addArrangedSubview(label)
            label.widthAnchor.constraint(equalTo: lyricsStack.widthAnchor).isActive = true

        case .instrumental:
            showLyricsPlaceholder(badge: "INSTRUMENTAL", message: "Instrumental track — no vocals.")

        case .unavailable:
            let durText = track.durationSeconds.map { Self.formatClock($0) } ?? "—"
            let infoLines = [
                "No lyrics found for this track.",
                "",
                "Artist: \(track.artist.isEmpty ? "—" : track.artist)",
                "Album: \(track.album.isEmpty ? "—" : track.album)",
                "Duration: \(durText)",
                "Source: \(track.appName)",
            ].joined(separator: "\n")
            showLyricsPlaceholder(badge: "INFO", message: infoLines)
        }
    }

    func showLyricsPlaceholder(badge: String, message: String) {
        clearLyricsStack()
        lyricsModeBadge.stringValue = badge
        lyricsStatusLabel.stringValue = message
        lyricsStack.addArrangedSubview(lyricsStatusLabel)
        lyricsStatusLabel.widthAnchor.constraint(equalTo: lyricsStack.widthAnchor).isActive = true
    }

    func clearLyricsStack() {
        for sub in lyricsStack.arrangedSubviews {
            lyricsStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
    }

    func currentPositionSeconds() -> Double {
        let elapsed = isActivelyPlaying ? Date().timeIntervalSince(anchorWallTime) : 0
        let raw = max(0, anchorPositionSeconds + elapsed)
        return trackDurationSeconds > 0 ? min(raw, trackDurationSeconds) : raw
    }

    func syncPlaybackTimer() {
        stopPlaybackTimer()
        guard window != nil, isActivelyPlaying, trackDurationSeconds > 0 else { return }
        playbackTimer = Timer.scheduledTimer(
            withTimeInterval: SurfaceCraftMetrics.mediaLyricsTickInterval,
            repeats: true
        ) { [weak self] _ in
            Task { @MainActor in
                self?.handlePlaybackTick()
            }
        }
    }

    func stopPlaybackTimer() {
        playbackTimer?.invalidate()
        playbackTimer = nil
    }

    func handlePlaybackTick() {
        updateScrubberDisplay()
        updateSyncedLyricHighlight(forceScroll: false)
    }

    func updateScrubberDisplay() {
        guard trackDurationSeconds > 0 else { return }
        let pos = currentPositionSeconds()
        elapsedLabel.stringValue = Self.formatClock(pos)
        durationLabel.stringValue = Self.formatClock(trackDurationSeconds)
        progressSlider.doubleValue = min(max(pos / trackDurationSeconds, 0), 1)
    }

    func updateSyncedLyricHighlight(forceScroll: Bool) {
        guard !syncedLines.isEmpty else { return }
        let pos = currentPositionSeconds()
        guard let activeIdx = MediaEnrichmentService.activeLineIndex(in: syncedLines, at: pos),
            syncedButtons.indices.contains(activeIdx)
        else { return }
        if !forceScroll, highlightedLyricIndex == activeIdx { return }
        let previousIdx = highlightedLyricIndex
        highlightedLyricIndex = activeIdx

        if let prev = previousIdx, syncedButtons.indices.contains(prev) {
            syncedButtons[prev].font = SurfaceCraftMetrics.mediaLyricsInactiveFont
            syncedButtons[prev].contentTintColor = FlashColor.textTertiary
        }
        let activeBtn = syncedButtons[activeIdx]
        activeBtn.font = SurfaceCraftMetrics.mediaLyricsActiveFont
        activeBtn.contentTintColor = FlashColor.textPrimary

        lyricsStack.layoutSubtreeIfNeeded()
        let visibleHeight = lyricsScroll.contentView.bounds.height
        let docHeight = lyricsStack.bounds.height
        let maxScrollY = max(0, docHeight - visibleHeight)
        let lineCenterY =
            lyricsStack.isFlipped ? activeBtn.frame.midY : (docHeight - activeBtn.frame.midY)
        let centeredY = lineCenterY - visibleHeight / SurfaceCraftMetrics.mediaHalfRadiusDivisor
        let targetY = min(max(0, centeredY), maxScrollY)
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = forceScroll ? 0 : SurfaceCraftMetrics.mediaLyricsScrollAnim
            lyricsScroll.contentView.animator().setBoundsOrigin(NSPoint(x: 0, y: targetY))
        }
        lyricsScroll.reflectScrolledClipView(lyricsScroll.contentView)
    }

    static func formatClock(_ seconds: Double) -> String {
        let clamped = max(0, Int(seconds.rounded(.down)))
        let mins = clamped / SurfaceCraftMetrics.mediaSecondsPerMinute
        let secs = clamped % SurfaceCraftMetrics.mediaSecondsPerMinute
        return String(format: "%d:%02d", mins, secs)
    }
}
