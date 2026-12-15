import AppKit
import Foundation
import QuartzCore

/// Sleek 5-bar live animated equalizer indicator for the Now Playing mini-player.
/// Uses CoreAnimation so playback bars stay silky smooth while visible and playing,
/// and removes all animations for zero CPU overhead when paused, hidden, or under Reduce Motion.
@MainActor
public final class NowPlayingEqualizerView: NSView {
    private var barLayers: [CALayer] = []
    private var isPlaying = false
    private var isVisible = false
    public private(set) var isAnimating = false

    public override init(frame frameRect: NSRect) {
        super.init(
            frame: NSRect(
                x: 0, y: 0,
                width: SurfaceCraftMetrics.mediaEqWidth,
                height: SurfaceCraftMetrics.mediaEqHeight
            ))
        setupBars()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    public override var intrinsicContentSize: NSSize {
        NSSize(width: SurfaceCraftMetrics.mediaEqWidth, height: SurfaceCraftMetrics.mediaEqHeight)
    }

    private func setupBars() {
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Paused")
        for _ in 0..<SurfaceCraftMetrics.mediaEqBarCount {
            let bar = CALayer()
            bar.cornerRadius = SurfaceCraftMetrics.mediaEqBarRadius
            bar.anchorPoint = SurfaceCraftMetrics.mediaEqAnchorPoint
            layer?.addSublayer(bar)
            barLayers.append(bar)
        }
        layoutBars()
        applyColors()
    }

    public func setState(isPlaying: Bool, isVisible: Bool) {
        self.isPlaying = isPlaying
        self.isVisible = isVisible
        setAccessibilityLabel(isPlaying ? "Playing" : "Paused")
        applyColors()
        syncAnimation()
    }

    public override func layout() {
        super.layout()
        layoutBars()
        if isAnimating {
            isAnimating = false
            syncAnimation()
        }
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    private func applyColors() {
        let tint = isPlaying ? SurfaceCraftMetrics.mediaPlayingDot : FlashColor.textTertiary
        let cg = FlashColor.cgColor(tint, for: self)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for bar in barLayers {
            bar.backgroundColor = cg
        }
        CATransaction.commit()
    }

    private func layoutBars() {
        let totalHeight = bounds.height > 0 ? bounds.height : SurfaceCraftMetrics.mediaEqHeight
        let barW = SurfaceCraftMetrics.mediaEqBarWidth
        let gap = SurfaceCraftMetrics.mediaEqBarGap
        let count = barLayers.count
        let totalW = CGFloat(count) * barW + CGFloat(max(0, count - 1)) * gap
        let startX = max(0, (bounds.width - totalW) / SurfaceCraftMetrics.mediaHalfRadiusDivisor)
        let ratios = isPlaying ? SurfaceCraftMetrics.mediaEqActiveRatios : SurfaceCraftMetrics.mediaEqPausedRatios

        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (idx, bar) in barLayers.enumerated() {
            let ratio = idx < ratios.count ? ratios[idx] : SurfaceCraftMetrics.mediaEqMinRatio
            let h = max(barW, totalHeight * ratio)
            let x = startX + CGFloat(idx) * (barW + gap) + barW / SurfaceCraftMetrics.mediaHalfRadiusDivisor
            bar.position = CGPoint(x: x, y: 0)
            bar.bounds = CGRect(x: 0, y: 0, width: barW, height: h)
        }
        CATransaction.commit()
    }

    private func syncAnimation() {
        let shouldAnimate = isPlaying && isVisible && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if !shouldAnimate {
            for bar in barLayers {
                bar.removeAllAnimations()
            }
            isAnimating = false
            layoutBars()
            return
        }

        guard !isAnimating else { return }
        let totalHeight = bounds.height > 0 ? bounds.height : SurfaceCraftMetrics.mediaEqHeight
        let minH = max(SurfaceCraftMetrics.mediaEqBarWidth, totalHeight * SurfaceCraftMetrics.mediaEqMinRatio)
        for (idx, bar) in barLayers.enumerated() {
            let activeRatios = SurfaceCraftMetrics.mediaEqActiveRatios
            let durations = SurfaceCraftMetrics.mediaEqBarDurations
            let offsets = SurfaceCraftMetrics.mediaEqBarPhaseOffsets
            let maxRatio = idx < activeRatios.count ? activeRatios[idx] : 1
            let maxH = max(minH, totalHeight * maxRatio)

            let anim = CABasicAnimation(keyPath: "bounds.size.height")
            anim.fromValue = minH
            anim.toValue = maxH
            anim.duration = idx < durations.count ? durations[idx] : SurfaceCraftMetrics.mediaMenuPanelOpenDuration
            anim.autoreverses = true
            anim.repeatCount = .infinity
            anim.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            anim.timeOffset = idx < offsets.count ? offsets[idx] : 0
            anim.isRemovedOnCompletion = false
            bar.add(anim, forKey: "flash.media.eq.bar")
        }
        isAnimating = true
    }
}

/// Rich Apple Control Center-inspired Now Playing widget hosted inside the macOS top-right
/// floating `NowPlayingMenuPanel`: blurred album-art glow, real cover artwork with crossfades,
/// bold track metadata, live 5-bar equalizer, tactile transport buttons, live seekable scrubber,
/// and Studio jump.
@MainActor
public final class NowPlayingMenuWidgetView: NSView {
    public var onPrevious: (@MainActor () -> Void)?
    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onNext: (@MainActor () -> Void)?
    public var onSeek: (@MainActor (Double) -> Void)?
    public var onOpenStudio: (@MainActor () -> Void)?
    public var onHideMenuBar: (@MainActor () -> Void)?

    public private(set) var isPanelVisible = false
    public var isEqualizerAnimating: Bool { equalizerView.isAnimating }
    public var isProgressSliderContinuous: Bool { progressSlider.isContinuous }

    private let backdropView = MediaAmbientBackdropView()
    private let scrimView = MediaBackdropScrimView()
    private let artworkContainer = NSView()
    private let artworkView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let equalizerView = NowPlayingEqualizerView()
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
    private var isScrubbing = false
    private var artworkKey: String?
    private var hasDisplayedArtwork = false
    private var lastArtworkBundleID: String?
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

        artworkView.wantsLayer = true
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

        equalizerView.translatesAutoresizingMaskIntoConstraints = false

        let metaTextStack = NSStackView(views: [titleLabel, subtitleLabel])
        metaTextStack.orientation = .vertical
        metaTextStack.alignment = .leading
        metaTextStack.spacing = DashboardMetrics.smallGap
        metaTextStack.translatesAutoresizingMaskIntoConstraints = false
        metaTextStack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let headerRow = NSStackView(views: [metaTextStack, equalizerView])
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

        progressSlider.isContinuous = true
        progressSlider.refusesFirstResponder = true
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
        openButton.refusesFirstResponder = true
        openButton.font = SurfaceCraftMetrics.mediaMenuFooterFont
        openButton.contentTintColor = FlashColor.textPrimary
        openButton.target = self
        openButton.action = #selector(openClicked)
        openButton.translatesAutoresizingMaskIntoConstraints = false

        hideButton.title = "Hide"
        hideButton.isBordered = false
        hideButton.refusesFirstResponder = true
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

            equalizerView.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaEqWidth),
            equalizerView.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaEqHeight),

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
        button.refusesFirstResponder = true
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

    /// Updates live visibility state so timers and equalizer animations consume zero CPU while hidden.
    public func setPanelVisible(_ visible: Bool) {
        isPanelVisible = visible
        if !visible {
            isScrubbing = false
        }
        equalizerView.setState(isPlaying: isPlaying, isVisible: visible)
        syncTimer()
        if visible {
            updateTimingLabels()
            applyPalette()
        }
    }

    public func configure(track: NowPlayingTrackItem) {
        titleLabel.stringValue = track.title.isEmpty ? "Unknown Track" : track.title
        let subParts = [track.artist, track.album].filter { !$0.isEmpty }
        subtitleLabel.stringValue = subParts.isEmpty ? track.appName : subParts.joined(separator: " · ")

        isPlaying = track.isPlaying
        trackDuration = track.durationSeconds ?? 0
        if !isScrubbing {
            anchorPosition = track.positionSeconds ?? 0
            anchorWallTime = Date()
        }
        equalizerView.setState(isPlaying: isPlaying, isVisible: isPanelVisible)

        let playSymbol = isPlaying ? "pause.fill" : "play.fill"
        let playCfg = SurfaceCraftMetrics.mediaSymbolConfig(
            pointSize: SurfaceCraftMetrics.mediaMenuPlayGlyphSize, bold: true)
        playPauseButton.image = NSImage(systemSymbolName: playSymbol, accessibilityDescription: playSymbol)?
            .withSymbolConfiguration(playCfg)

        let hasTiming = trackDuration > 0
        progressSlider.isEnabled = hasTiming
        updateTimingLabels()

        updateArtwork(for: track)
        applyPalette()
        syncTimer()
    }

    private func updateArtwork(for track: NowPlayingTrackItem) {
        if let artURL = track.artworkURL, !artURL.isEmpty {
            let key = artURL
            guard artworkKey != key else { return }
            artworkKey = key
            artworkTask?.cancel()

            if let cached = MediaEnrichmentService.shared.cachedArtwork(urlString: artURL) {
                applyLoadedArtwork(
                    cached, cacheKey: key, bundleID: track.bundleID, animated: hasDisplayedArtwork)
                return
            }

            if !hasDisplayedArtwork || lastArtworkBundleID != track.bundleID {
                applyFallbackArt(bundleID: track.bundleID, animated: false)
                backdropView.setBackdrop(nil, alpha: 0)
            }

            let bundleID = track.bundleID
            artworkTask = Task { @MainActor [weak self] in
                guard let self else { return }
                guard let image = await MediaEnrichmentService.shared.loadArtwork(urlString: artURL) else {
                    guard self.artworkKey == key else { return }
                    self.applyFallbackArt(bundleID: bundleID, animated: self.hasDisplayedArtwork)
                    self.backdropView.setBackdrop(nil, alpha: 0)
                    return
                }
                guard self.artworkKey == key else { return }
                self.applyLoadedArtwork(image, cacheKey: key, bundleID: bundleID, animated: true)
            }
            return
        }

        // Un-enriched quick tracks for the same player keep the previous cover visible until enrichment completes.
        if track.durationSeconds == nil, hasDisplayedArtwork, lastArtworkBundleID == track.bundleID {
            return
        }

        let fallbackKey = "bundle:\(track.bundleID)"
        guard artworkKey != fallbackKey else { return }
        artworkKey = fallbackKey
        artworkTask?.cancel()
        applyFallbackArt(bundleID: track.bundleID, animated: hasDisplayedArtwork)
        crossfadeBackdrop(nil, alpha: 0, animated: hasDisplayedArtwork)
    }

    private func applyLoadedArtwork(_ image: NSImage, cacheKey: String, bundleID: String, animated: Bool) {
        if animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            addCrossfade(to: artworkView.layer)
        }
        artworkView.image = image
        hasDisplayedArtwork = true
        lastArtworkBundleID = bundleID
        if let ambient = MediaEnrichmentService.shared.ambientBackdrop(for: image, cacheKey: cacheKey) {
            let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            crossfadeBackdrop(
                ambient,
                alpha: SurfaceCraftMetrics.mediaBackdropAlpha(dark: dark),
                animated: animated
            )
        }
    }

    private func crossfadeBackdrop(_ image: NSImage?, alpha: CGFloat, animated: Bool) {
        if animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            addCrossfade(to: backdropView.layer)
        }
        backdropView.setBackdrop(image, alpha: alpha)
    }

    private func addCrossfade(to layer: CALayer?) {
        guard let layer else { return }
        let transition = CATransition()
        transition.type = .fade
        transition.duration = SurfaceCraftMetrics.mediaMenuArtCrossfade
        transition.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
        layer.add(transition, forKey: "flash.media.art.crossfade")
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            setPanelVisible(false)
        } else {
            syncTimer()
        }
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyPalette()
    }

    private func syncTimer() {
        tickTimer?.invalidate()
        tickTimer = nil
        guard isPanelVisible, isPlaying, trackDuration > 0 else { return }
        let timer = Timer(
            timeInterval: SurfaceCraftMetrics.mediaLyricsTickInterval, repeats: true
        ) { [weak self] _ in
            Task { @MainActor in
                self?.updateTimingLabels()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        tickTimer = timer
    }

    private func updateTimingLabels() {
        guard trackDuration > 0 else {
            elapsedLabel.stringValue = "0:00"
            remainingLabel.stringValue = ""
            if !isScrubbing {
                progressSlider.doubleValue = 0
            }
            return
        }
        let elapsed = (isPlaying && !isScrubbing) ? Date().timeIntervalSince(anchorWallTime) : 0
        let pos = min(max(0, anchorPosition + elapsed), trackDuration)
        let rem = max(0, trackDuration - pos)
        elapsedLabel.stringValue = Self.formatClock(pos)
        remainingLabel.stringValue = "-\(Self.formatClock(rem))"
        if !isScrubbing {
            progressSlider.doubleValue = pos / trackDuration
        }
    }

    private static func formatClock(_ seconds: Double) -> String {
        let clamped = max(0, Int(seconds.rounded(.down)))
        let mins = clamped / SurfaceCraftMetrics.mediaSecondsPerMinute
        let secs = clamped % SurfaceCraftMetrics.mediaSecondsPerMinute
        return String(format: "%d:%02d", mins, secs)
    }

    private func applyFallbackArt(bundleID: String, animated: Bool) {
        if animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            addCrossfade(to: artworkView.layer)
        }
        if !bundleID.isEmpty, let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
            artworkView.image = NSWorkspace.shared.icon(forFile: url.path)
        } else {
            artworkView.image = NSImage(systemSymbolName: "music.note", accessibilityDescription: "Media")
        }
        lastArtworkBundleID = bundleID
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
        let eventType = NSApp?.currentEvent?.type
        let dragging = eventType == .leftMouseDown || eventType == .leftMouseDragged
        isScrubbing = dragging
        let target = min(max(sender.doubleValue, 0), 1) * trackDuration
        anchorPosition = target
        anchorWallTime = Date()
        updateTimingLabels()
        if !dragging {
            onSeek?(target)
        }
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
