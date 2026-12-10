import AppKit
import Foundation

/// Rich Apple Control Center-inspired Now Playing widget hosted inside the macOS top-right
/// menu bar `NSMenu` (`NSMenuItem.view`): blurred album-art glow, real cover artwork,
/// bold track metadata, tactile transport buttons, live seekable scrubber, and Studio jump.
@MainActor
public final class NowPlayingMenuWidgetView: NSView {
    public var onPrevious: (@MainActor () -> Void)?
    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onNext: (@MainActor () -> Void)?
    public var onSeek: (@MainActor (Double) -> Void)?
    public var onOpenStudio: (@MainActor () -> Void)?
    public var onHideMenuBar: (@MainActor () -> Void)?

    private let backdropView = MediaAmbientBackdropView()
    private let scrimView = MediaBackdropScrimView()
    private let artworkContainer = NSView()
    private let artworkView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let waveView = NSImageView()
    private let prevButton = NSButton()
    private let playPauseButton = NSButton()
    private let nextButton = NSButton()
    private let progressSlider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let elapsedLabel = NSTextField(labelWithString: "0:00")
    private let remainingLabel = NSTextField(labelWithString: "-0:00")
    private let divider = NSView()
    private let openButton = NSButton()
    private let hideButton = NSButton()

    private var trackDuration: Double = 0
    private var anchorPosition: Double = 0
    private var anchorWallTime = Date()
    private var isPlaying = false
    private var artworkKey: String?
    private var artworkTask: Task<Void, Never>?
    private var tickTimer: Timer?

    public override init(frame frameRect: NSRect) {
        super.init(
            frame: NSRect(
                x: 0, y: 0,
                width: SurfaceCraftMetrics.mediaMenuWidth,
                height: SurfaceCraftMetrics.mediaMenuHeight
            ))
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        layer?.masksToBounds = true

        backdropView.translatesAutoresizingMaskIntoConstraints = false
        scrimView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(backdropView)
        addSubview(scrimView)

        artworkContainer.wantsLayer = true
        artworkContainer.layer?.cornerRadius = SurfaceCraftMetrics.mediaMenuArtRadius
        artworkContainer.layer?.masksToBounds = true
        artworkContainer.layer?.borderWidth = PanelMetrics.dividerWidth
        artworkContainer.translatesAutoresizingMaskIntoConstraints = false

        artworkView.imageScaling = .scaleProportionallyUpOrDown
        artworkView.translatesAutoresizingMaskIntoConstraints = false
        artworkContainer.addSubview(artworkView)

        titleLabel.font = SurfaceCraftMetrics.mediaMenuTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        subtitleLabel.font = SurfaceCraftMetrics.mediaMenuSubFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        let waveCfg = SurfaceCraftMetrics.mediaSymbolConfig(
            pointSize: SurfaceCraftMetrics.mediaMenuWaveGlyphSize, bold: true)
        waveView.image = NSImage(systemSymbolName: "waveform", accessibilityDescription: "Playing")?
            .withSymbolConfiguration(waveCfg)
        waveView.contentTintColor = FlashColor.textSecondary
        waveView.translatesAutoresizingMaskIntoConstraints = false

        let metaTextStack = NSStackView(views: [titleLabel, subtitleLabel])
        metaTextStack.orientation = .vertical
        metaTextStack.alignment = .leading
        metaTextStack.spacing = DashboardMetrics.smallGap
        metaTextStack.translatesAutoresizingMaskIntoConstraints = false
        metaTextStack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let headerRow = NSStackView(views: [metaTextStack, waveView])
        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.spacing = DashboardMetrics.smallGap
        headerRow.translatesAutoresizingMaskIntoConstraints = false

        configureTransportButton(
            prevButton,
            symbol: "backward.fill",
            pointSize: SurfaceCraftMetrics.mediaMenuStepGlyphSize,
            accessibility: "Previous Track",
            action: #selector(prevClicked)
        )
        configureTransportButton(
            playPauseButton,
            symbol: "pause.fill",
            pointSize: SurfaceCraftMetrics.mediaMenuPlayGlyphSize,
            accessibility: "Play or Pause",
            action: #selector(playPauseClicked)
        )
        configureTransportButton(
            nextButton,
            symbol: "forward.fill",
            pointSize: SurfaceCraftMetrics.mediaMenuStepGlyphSize,
            accessibility: "Next Track",
            action: #selector(nextClicked)
        )

        let transportRow = NSStackView(views: [prevButton, playPauseButton, nextButton])
        transportRow.orientation = .horizontal
        transportRow.alignment = .centerY
        transportRow.spacing = SurfaceCraftMetrics.mediaMenuTransportGap
        transportRow.translatesAutoresizingMaskIntoConstraints = false

        progressSlider.isContinuous = false
        progressSlider.target = self
        progressSlider.action = #selector(scrubberChanged(_:))
        progressSlider.translatesAutoresizingMaskIntoConstraints = false

        elapsedLabel.font = SurfaceCraftMetrics.mediaTimeFont
        elapsedLabel.textColor = FlashColor.textSecondary
        elapsedLabel.alignment = .left
        elapsedLabel.translatesAutoresizingMaskIntoConstraints = false

        remainingLabel.font = SurfaceCraftMetrics.mediaTimeFont
        remainingLabel.textColor = FlashColor.textSecondary
        remainingLabel.alignment = .right
        remainingLabel.translatesAutoresizingMaskIntoConstraints = false

        let timeSpacer = NSView()
        timeSpacer.translatesAutoresizingMaskIntoConstraints = false
        let timeRow = NSStackView(views: [elapsedLabel, timeSpacer, remainingLabel])
        timeRow.orientation = .horizontal
        timeRow.alignment = .centerY
        timeRow.translatesAutoresizingMaskIntoConstraints = false

        let progressStack = NSStackView(views: [progressSlider, timeRow])
        progressStack.orientation = .vertical
        progressStack.alignment = .leading
        progressStack.spacing = DashboardMetrics.smallGap
        progressStack.translatesAutoresizingMaskIntoConstraints = false

        let rightStack = NSStackView(views: [headerRow, transportRow, progressStack])
        rightStack.orientation = .vertical
        rightStack.alignment = .centerX
        rightStack.spacing = SurfaceCraftMetrics.mediaAudioGap
        rightStack.translatesAutoresizingMaskIntoConstraints = false

        let mainRow = NSStackView(views: [artworkContainer, rightStack])
        mainRow.orientation = .horizontal
        mainRow.alignment = .centerY
        mainRow.spacing = SurfaceCraftMetrics.mediaMenuGap
        mainRow.translatesAutoresizingMaskIntoConstraints = false

        divider.wantsLayer = true
        divider.translatesAutoresizingMaskIntoConstraints = false

        openButton.title = "Open Media Controller"
        openButton.isBordered = false
        openButton.font = SurfaceCraftMetrics.mediaMenuFooterFont
        openButton.contentTintColor = FlashColor.textPrimary
        openButton.target = self
        openButton.action = #selector(openClicked)
        openButton.translatesAutoresizingMaskIntoConstraints = false

        hideButton.title = "Hide"
        hideButton.isBordered = false
        hideButton.font = SurfaceCraftMetrics.mediaMenuFooterFont
        hideButton.contentTintColor = FlashColor.textSecondary
        hideButton.target = self
        hideButton.action = #selector(hideClicked)
        hideButton.translatesAutoresizingMaskIntoConstraints = false

        let footerSpacer = NSView()
        footerSpacer.translatesAutoresizingMaskIntoConstraints = false
        let footerRow = NSStackView(views: [openButton, footerSpacer, hideButton])
        footerRow.orientation = .horizontal
        footerRow.alignment = .centerY
        footerRow.translatesAutoresizingMaskIntoConstraints = false

        addSubview(mainRow)
        addSubview(divider)
        addSubview(footerRow)

        let pad = SurfaceCraftMetrics.mediaMenuPad
        NSLayoutConstraint.activate([
            backdropView.leadingAnchor.constraint(equalTo: leadingAnchor),
            backdropView.trailingAnchor.constraint(equalTo: trailingAnchor),
            backdropView.topAnchor.constraint(equalTo: topAnchor),
            backdropView.bottomAnchor.constraint(equalTo: bottomAnchor),

            scrimView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrimView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrimView.topAnchor.constraint(equalTo: topAnchor),
            scrimView.bottomAnchor.constraint(equalTo: bottomAnchor),

            artworkContainer.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaMenuArtSize),
            artworkContainer.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaMenuArtSize),
            artworkView.leadingAnchor.constraint(equalTo: artworkContainer.leadingAnchor),
            artworkView.trailingAnchor.constraint(equalTo: artworkContainer.trailingAnchor),
            artworkView.topAnchor.constraint(equalTo: artworkContainer.topAnchor),
            artworkView.bottomAnchor.constraint(equalTo: artworkContainer.bottomAnchor),

            headerRow.widthAnchor.constraint(equalTo: rightStack.widthAnchor),
            progressStack.widthAnchor.constraint(equalTo: rightStack.widthAnchor),
            progressSlider.widthAnchor.constraint(equalTo: progressStack.widthAnchor),
            timeRow.widthAnchor.constraint(equalTo: progressStack.widthAnchor),

            mainRow.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            mainRow.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            mainRow.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            mainRow.bottomAnchor.constraint(equalTo: divider.topAnchor, constant: -SurfaceCraftMetrics.mediaAudioGap),

            divider.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            divider.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            divider.bottomAnchor.constraint(equalTo: footerRow.topAnchor),
            divider.heightAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            footerRow.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            footerRow.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            footerRow.bottomAnchor.constraint(equalTo: bottomAnchor),
            footerRow.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaMenuFooterHeight),
        ])
        applyPalette()
    }

    private func configureTransportButton(
        _ button: NSButton,
        symbol: String,
        pointSize: CGFloat,
        accessibility: String,
        action: Selector
    ) {
        button.isBordered = false
        button.title = ""
        button.target = self
        button.action = action
        button.setAccessibilityLabel(accessibility)
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: pointSize, bold: true)
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: accessibility)?
            .withSymbolConfiguration(cfg)
        button.contentTintColor = FlashColor.textPrimary
        button.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            button.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaMenuTransportSize),
            button.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaMenuTransportSize),
        ])
    }

    public func configure(track: NowPlayingTrackItem) {
        titleLabel.stringValue = track.title.isEmpty ? "Unknown Track" : track.title
        let subParts = [track.artist, track.album].filter { !$0.isEmpty }
        subtitleLabel.stringValue = subParts.isEmpty ? track.appName : subParts.joined(separator: " · ")

        isPlaying = track.isPlaying
        trackDuration = track.durationSeconds ?? 0
        anchorPosition = track.positionSeconds ?? 0
        anchorWallTime = Date()
        waveView.contentTintColor = isPlaying ? SurfaceCraftMetrics.mediaPlayingDot : FlashColor.textTertiary

        let playSymbol = isPlaying ? "pause.fill" : "play.fill"
        let playCfg = SurfaceCraftMetrics.mediaSymbolConfig(
            pointSize: SurfaceCraftMetrics.mediaMenuPlayGlyphSize, bold: true)
        playPauseButton.image = NSImage(systemSymbolName: playSymbol, accessibilityDescription: playSymbol)?
            .withSymbolConfiguration(playCfg)

        let hasTiming = trackDuration > 0
        progressSlider.isEnabled = hasTiming
        updateTimingLabels()

        let key = track.artworkURL ?? "bundle:\(track.bundleID)"
        if artworkKey != key {
            artworkKey = key
            artworkTask?.cancel()
            applyFallbackArt(bundleID: track.bundleID)
            backdropView.setBackdrop(nil, alpha: 0)
            if let artURL = track.artworkURL, !artURL.isEmpty {
                artworkTask = Task { @MainActor [weak self] in
                    guard let self, let image = await MediaEnrichmentService.shared.loadArtwork(urlString: artURL)
                    else { return }
                    guard self.artworkKey == key else { return }
                    self.artworkView.image = image
                    if let ambient = MediaEnrichmentService.shared.ambientBackdrop(for: image, cacheKey: key) {
                        let dark = self.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
                        self.backdropView.setBackdrop(
                            ambient, alpha: SurfaceCraftMetrics.mediaBackdropAlpha(dark: dark))
                    }
                }
            }
        }
        applyPalette()
        syncTimer()
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            tickTimer?.invalidate()
            tickTimer = nil
        } else {
            syncTimer()
        }
    }

    private func syncTimer() {
        tickTimer?.invalidate()
        tickTimer = nil
        guard window != nil, isPlaying, trackDuration > 0 else { return }
        let timer = Timer(
            timeInterval: SurfaceCraftMetrics.mediaLyricsTickInterval, repeats: true
        ) { [weak self] _ in
            Task { @MainActor in
                self?.updateTimingLabels()
            }
        }
        // Run in `.common` mode so the scrubber keeps ticking while the NSMenu is open!
        RunLoop.main.add(timer, forMode: .common)
        tickTimer = timer
    }

    private func updateTimingLabels() {
        guard trackDuration > 0 else {
            elapsedLabel.stringValue = "0:00"
            remainingLabel.stringValue = ""
            progressSlider.doubleValue = 0
            return
        }
        let elapsed = isPlaying ? Date().timeIntervalSince(anchorWallTime) : 0
        let pos = min(max(0, anchorPosition + elapsed), trackDuration)
        let rem = max(0, trackDuration - pos)
        elapsedLabel.stringValue = Self.formatClock(pos)
        remainingLabel.stringValue = "-\(Self.formatClock(rem))"
        progressSlider.doubleValue = pos / trackDuration
    }

    private static func formatClock(_ seconds: Double) -> String {
        let clamped = max(0, Int(seconds.rounded(.down)))
        let mins = clamped / SurfaceCraftMetrics.mediaSecondsPerMinute
        let secs = clamped % SurfaceCraftMetrics.mediaSecondsPerMinute
        return String(format: "%d:%02d", mins, secs)
    }

    private func applyFallbackArt(bundleID: String) {
        if !bundleID.isEmpty, let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            artworkView.image = NSWorkspace.shared.icon(forFile: url.path)
        } else {
            artworkView.image = NSImage(systemSymbolName: "music.note", accessibilityDescription: "Media")
        }
    }

    private func applyPalette() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        scrimView.setColors(SurfaceCraftMetrics.mediaScrimColors(dark: dark))
        backdropView.setAlpha(SurfaceCraftMetrics.mediaBackdropAlpha(dark: dark))
        artworkContainer.layer?.borderColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        divider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
    }

    @objc private func prevClicked() { onPrevious?() }
    @objc private func playPauseClicked() { onTogglePlayPause?() }
    @objc private func nextClicked() { onNext?() }

    @objc private func scrubberChanged(_ sender: NSSlider) {
        guard trackDuration > 0 else { return }
        let target = min(max(sender.doubleValue, 0), 1) * trackDuration
        anchorPosition = target
        anchorWallTime = Date()
        updateTimingLabels()
        onSeek?(target)
    }

    @objc private func openClicked() {
        enclosingMenuItem?.menu?.cancelTracking()
        onOpenStudio?()
    }

    @objc private func hideClicked() {
        enclosingMenuItem?.menu?.cancelTracking()
        onHideMenuBar?()
    }
}
