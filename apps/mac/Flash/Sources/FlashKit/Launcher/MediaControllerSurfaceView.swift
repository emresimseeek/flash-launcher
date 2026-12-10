import AppKit
import FlashCore

/// Dedicated 2-column native Media Controller (`mc` / `Now Playing`) studio surface:
/// Left: real album artwork, track info, live seekable scrubber, and tactile transport controls.
/// Right: real-time synced (clickable-to-seek) or plain lyrics fetched via `MediaEnrichmentService`.
/// Bottom: live CoreAudio volume slider, mute toggle, and system output device selector.
@MainActor
public final class MediaControllerSurfaceView: NSView {
    public struct AudioOutputItem: Equatable, Sendable {
        public let uid: String
        public let name: String
        public let isDefault: Bool

        public init(uid: String, name: String, isDefault: Bool) {
            self.uid = uid
            self.name = name
            self.isDefault = isDefault
        }
    }

    public var onTogglePlayPause: (@MainActor (NowPlayingTrackItem) -> Void)?
    public var onNextTrack: (@MainActor (NowPlayingTrackItem) -> Void)?
    public var onPreviousTrack: (@MainActor (NowPlayingTrackItem) -> Void)?
    public var onToggleFavorite: (@MainActor (NowPlayingTrackItem) -> Void)?
    public var onSeek: (@MainActor (NowPlayingTrackItem, Double) -> Void)?
    public var onShowInApp: (@MainActor (NowPlayingTrackItem) -> Void)?
    public var onLaunchApp: (@MainActor (String) -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onVolumeChange: (@MainActor (Float) -> Void)?
    public var onToggleMute: (@MainActor () -> Void)?
    public var onSelectOutputDevice: (@MainActor (String, String) -> Void)?

    public private(set) var tracks: [NowPlayingTrackItem] = []
    public private(set) var selectedTrackIndex: Int = 0
    private var outputDevices: [AudioOutputItem] = []
    private var isReading = false
    private var statusMessage: String?

    private let enrichment = MediaEnrichmentService.shared
    private var loadedArtworkKey: String?
    private var loadedLyricsKey: String?
    private var artworkTask: Task<Void, Never>?
    private var lyricsTask: Task<Void, Never>?
    var syncedLines: [SyncedLyricLine] = []
    var syncedButtons: [NSButton] = []
    var highlightedLyricIndex: Int?

    // Local playback clock anchored to the last Apple Event snapshot (zero background polling).
    var anchorPositionSeconds: Double = 0
    var anchorWallTime: Date = Date()
    var trackDurationSeconds: Double = 0
    var isActivelyPlaying = false
    var playbackTimer: Timer?

    // Ambient album-art blurred backdrop + matte vignette scrim (drawn in draw(_:) so AppKit never clears it)
    private let backdropView = MediaAmbientBackdropView()
    private let scrimView = MediaBackdropScrimView()
    private var leftPaneSplitWidth: NSLayoutConstraint?
    private var leftPaneFullWidth: NSLayoutConstraint?
    private var showsLyricsPane: Bool = NowPlayingPreferences.showLyrics
    private var prefObserver: NSObjectProtocol?

    // Left stage
    private let leftPane = NSView()
    private let statusDot = NSView()
    private let eyebrowLabel = NSTextField(labelWithString: "")
    private let playerSwitcherStack = NSStackView()
    private let lyricsToggleButton = NSButton()
    private let openAppButton = NSButton()
    private let refreshButton = NSButton()
    private let artworkShadowWrap = NSView()
    private let artworkContainer = NSView()
    private let artworkImageView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let scrubberRow = NSStackView()
    let elapsedLabel = NSTextField(labelWithString: "")
    let progressSlider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    let durationLabel = NSTextField(labelWithString: "")
    private let transportRow = NSStackView()
    private let prevButton = NSButton()
    private let playPauseButton = NSButton()
    private let nextButton = NSButton()
    private let favoriteButton = NSButton()
    private let launchStack = NSStackView()

    // Center divider + Right lyrics stage
    private let centerDivider = NSView()
    private let rightPane = NSView()
    let lyricsEyebrow = NSTextField(labelWithString: "LYRICS")
    let lyricsModeBadge = NSTextField(labelWithString: "")
    let lyricsScroll = NSScrollView()
    let lyricsStack: NSStackView = FlippedLyricsStackView()
    let lyricsStatusLabel = NSTextField(wrappingLabelWithString: "")

    // Bottom audio bar
    let audioDivider = NSView()
    let muteButton = NSButton()
    let volumeSlider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    let volumePercentLabel = NSTextField(labelWithString: "")
    let outputPopup = NSPopUpButton(frame: .zero, pullsDown: false)

    public var selectedTrack: NowPlayingTrackItem? {
        guard tracks.indices.contains(selectedTrackIndex) else { return tracks.first }
        return tracks[selectedTrackIndex]
    }

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        layer?.masksToBounds = true
        setAccessibilityIdentifier("flash.media.controller")

        backdropView.translatesAutoresizingMaskIntoConstraints = false

        scrimView.translatesAutoresizingMaskIntoConstraints = false

        leftPane.translatesAutoresizingMaskIntoConstraints = false
        centerDivider.wantsLayer = true
        centerDivider.translatesAutoresizingMaskIntoConstraints = false
        rightPane.translatesAutoresizingMaskIntoConstraints = false

        setupLeftPane()
        setupRightLyricsPane()
        setupAudioBar()

        addSubview(backdropView)
        addSubview(scrimView)
        addSubview(leftPane)
        addSubview(centerDivider)
        addSubview(rightPane)
        addSubview(audioDivider)

        let audioBar = buildAudioBarStack()
        addSubview(audioBar)

        let splitW = leftPane.widthAnchor.constraint(
            equalTo: widthAnchor, multiplier: SurfaceCraftMetrics.mediaLeftPaneRatio)
        let fullW = leftPane.widthAnchor.constraint(equalTo: widthAnchor)
        leftPaneSplitWidth = splitW
        leftPaneFullWidth = fullW

        NSLayoutConstraint.activate([
            backdropView.leadingAnchor.constraint(equalTo: leadingAnchor),
            backdropView.trailingAnchor.constraint(equalTo: trailingAnchor),
            backdropView.topAnchor.constraint(equalTo: topAnchor),
            backdropView.bottomAnchor.constraint(equalTo: bottomAnchor),

            scrimView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrimView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrimView.topAnchor.constraint(equalTo: topAnchor),
            scrimView.bottomAnchor.constraint(equalTo: bottomAnchor),

            leftPane.leadingAnchor.constraint(equalTo: leadingAnchor),
            leftPane.topAnchor.constraint(equalTo: topAnchor),
            leftPane.bottomAnchor.constraint(equalTo: audioDivider.topAnchor),

            centerDivider.leadingAnchor.constraint(equalTo: leftPane.trailingAnchor),
            centerDivider.topAnchor.constraint(equalTo: topAnchor, constant: SurfaceCraftMetrics.mediaPadV),
            centerDivider.bottomAnchor.constraint(
                equalTo: audioDivider.topAnchor, constant: -SurfaceCraftMetrics.mediaPadV),
            centerDivider.widthAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            rightPane.leadingAnchor.constraint(equalTo: centerDivider.trailingAnchor),
            rightPane.trailingAnchor.constraint(equalTo: trailingAnchor),
            rightPane.topAnchor.constraint(equalTo: topAnchor),
            rightPane.bottomAnchor.constraint(equalTo: audioDivider.topAnchor),

            audioDivider.leadingAnchor.constraint(equalTo: leadingAnchor, constant: SurfaceCraftMetrics.mediaPadH),
            audioDivider.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -SurfaceCraftMetrics.mediaPadH),
            audioDivider.bottomAnchor.constraint(equalTo: audioBar.topAnchor),
            audioDivider.heightAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            audioBar.leadingAnchor.constraint(equalTo: leadingAnchor, constant: SurfaceCraftMetrics.mediaPadH),
            audioBar.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -SurfaceCraftMetrics.mediaPadH),
            audioBar.bottomAnchor.constraint(equalTo: bottomAnchor),
            audioBar.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaAudioBarHeight),
        ])

        applyLyricsVisibility()
        prefObserver = NotificationCenter.default.addObserver(
            forName: NowPlayingPreferences.didChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                guard let self else { return }
                let desired = NowPlayingPreferences.showLyrics
                if self.showsLyricsPane != desired {
                    self.showsLyricsPane = desired
                    self.applyLyricsVisibility()
                }
            }
        }
        applyPalette()
        renderTrackState()
    }

    private func setupLeftPane() {
        statusDot.wantsLayer = true
        statusDot.layer?.cornerRadius =
            SurfaceCraftMetrics.mediaStatusDotSize / SurfaceCraftMetrics.mediaHalfRadiusDivisor
        statusDot.translatesAutoresizingMaskIntoConstraints = false

        eyebrowLabel.font = SurfaceCraftMetrics.mediaEyebrowFont
        eyebrowLabel.textColor = FlashColor.textSecondary
        eyebrowLabel.lineBreakMode = .byTruncatingTail
        eyebrowLabel.translatesAutoresizingMaskIntoConstraints = false

        playerSwitcherStack.orientation = .horizontal
        playerSwitcherStack.alignment = .centerY
        playerSwitcherStack.spacing = SurfaceCraftMetrics.gridTabGap
        playerSwitcherStack.translatesAutoresizingMaskIntoConstraints = false

        configureCircleButton(
            lyricsToggleButton,
            symbol: "quote.bubble.fill",
            pointSize: SurfaceCraftMetrics.mediaSmallGlyphSize,
            size: SurfaceCraftMetrics.mediaSmallButtonSize,
            accessibility: "Toggle Lyrics",
            action: #selector(lyricsToggleClicked)
        )
        lyricsToggleButton.setAccessibilityIdentifier("flash.media.toggleLyrics")
        configureCircleButton(
            openAppButton,
            symbol: "arrow.up.right",
            pointSize: SurfaceCraftMetrics.mediaSmallGlyphSize,
            size: SurfaceCraftMetrics.mediaSmallButtonSize,
            accessibility: "Show in Player",
            action: #selector(openAppClicked)
        )
        configureCircleButton(
            refreshButton,
            symbol: "arrow.clockwise",
            pointSize: SurfaceCraftMetrics.mediaSmallGlyphSize,
            size: SurfaceCraftMetrics.mediaSmallButtonSize,
            accessibility: "Refresh Media State",
            action: #selector(refreshClicked)
        )

        let topSpacer = NSView()
        topSpacer.translatesAutoresizingMaskIntoConstraints = false
        let topRow = NSStackView(
            views: [
                statusDot, eyebrowLabel, playerSwitcherStack, topSpacer,
                lyricsToggleButton, openAppButton, refreshButton,
            ])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.spacing = DashboardMetrics.smallGap
        topRow.translatesAutoresizingMaskIntoConstraints = false

        // Artwork shadow wrapper + rounded clipped image container
        artworkShadowWrap.wantsLayer = true
        artworkShadowWrap.layer?.shadowColor = SurfaceCraftMetrics.mediaArtworkShadowColor.cgColor
        artworkShadowWrap.layer?.shadowRadius = SurfaceCraftMetrics.mediaArtworkShadowRadius
        artworkShadowWrap.layer?.shadowOpacity = SurfaceCraftMetrics.mediaArtworkShadowOpacity
        artworkShadowWrap.layer?.shadowOffset = CGSize(
            width: SurfaceCraftMetrics.mediaZeroBorderWidth,
            height: SurfaceCraftMetrics.mediaArtworkShadowOffsetY)
        artworkShadowWrap.translatesAutoresizingMaskIntoConstraints = false

        artworkContainer.wantsLayer = true
        artworkContainer.layer?.cornerRadius = SurfaceCraftMetrics.mediaArtworkRadius
        artworkContainer.layer?.masksToBounds = true
        artworkContainer.layer?.borderWidth = PanelMetrics.dividerWidth
        artworkContainer.translatesAutoresizingMaskIntoConstraints = false

        artworkImageView.imageScaling = .scaleProportionallyUpOrDown
        artworkImageView.translatesAutoresizingMaskIntoConstraints = false
        artworkContainer.addSubview(artworkImageView)
        artworkShadowWrap.addSubview(artworkContainer)

        titleLabel.font = SurfaceCraftMetrics.mediaTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.alignment = .center
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.maximumNumberOfLines = 1
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.setAccessibilityIdentifier("flash.media.title")

        subtitleLabel.font = SurfaceCraftMetrics.mediaSubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.alignment = .center
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.maximumNumberOfLines = 1
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        elapsedLabel.font = SurfaceCraftMetrics.mediaTimeFont
        elapsedLabel.textColor = FlashColor.textTertiary
        elapsedLabel.alignment = .right
        elapsedLabel.translatesAutoresizingMaskIntoConstraints = false

        progressSlider.isContinuous = false
        progressSlider.refusesFirstResponder = true
        progressSlider.target = self
        progressSlider.action = #selector(scrubberMoved(_:))
        progressSlider.setAccessibilityIdentifier("flash.media.scrubber")
        progressSlider.setAccessibilityLabel("Track Position")
        progressSlider.translatesAutoresizingMaskIntoConstraints = false

        durationLabel.font = SurfaceCraftMetrics.mediaTimeFont
        durationLabel.textColor = FlashColor.textTertiary
        durationLabel.alignment = .left
        durationLabel.translatesAutoresizingMaskIntoConstraints = false

        scrubberRow.orientation = .horizontal
        scrubberRow.alignment = .centerY
        scrubberRow.spacing = SurfaceCraftMetrics.mediaScrubberGap
        scrubberRow.translatesAutoresizingMaskIntoConstraints = false
        for v in [elapsedLabel, progressSlider, durationLabel] as [NSView] {
            scrubberRow.addArrangedSubview(v)
        }

        configureCircleButton(
            prevButton,
            symbol: "backward.fill",
            pointSize: SurfaceCraftMetrics.mediaStepGlyphSize,
            size: SurfaceCraftMetrics.mediaStepButtonSize,
            accessibility: "Previous Track",
            action: #selector(prevClicked)
        )
        prevButton.setAccessibilityIdentifier("flash.media.prev")

        configureCircleButton(
            playPauseButton,
            symbol: "play.fill",
            pointSize: SurfaceCraftMetrics.mediaPlayGlyphSize,
            size: SurfaceCraftMetrics.mediaPlayButtonSize,
            accessibility: "Play or Pause",
            action: #selector(playPauseClicked)
        )
        playPauseButton.setAccessibilityIdentifier("flash.media.playPause")

        configureCircleButton(
            nextButton,
            symbol: "forward.fill",
            pointSize: SurfaceCraftMetrics.mediaStepGlyphSize,
            size: SurfaceCraftMetrics.mediaStepButtonSize,
            accessibility: "Next Track",
            action: #selector(nextClicked)
        )
        nextButton.setAccessibilityIdentifier("flash.media.next")

        configureCircleButton(
            favoriteButton,
            symbol: "heart",
            pointSize: SurfaceCraftMetrics.mediaStepGlyphSize,
            size: SurfaceCraftMetrics.mediaStepButtonSize,
            accessibility: "Favorite Track",
            action: #selector(favoriteClicked)
        )
        favoriteButton.setAccessibilityIdentifier("flash.media.favorite")

        transportRow.orientation = .horizontal
        transportRow.alignment = .centerY
        transportRow.spacing = SurfaceCraftMetrics.mediaTransportGap
        transportRow.translatesAutoresizingMaskIntoConstraints = false
        for button in [prevButton, playPauseButton, nextButton, favoriteButton] {
            transportRow.addArrangedSubview(button)
        }

        launchStack.orientation = .horizontal
        launchStack.alignment = .centerY
        launchStack.spacing = DashboardMetrics.elementGap
        launchStack.translatesAutoresizingMaskIntoConstraints = false
        launchStack.addArrangedSubview(makeLaunchPill(title: "Open Spotify", bundleID: SpotifyPlayer.bundleIdentifier))
        launchStack.addArrangedSubview(
            makeLaunchPill(title: "Open Music", bundleID: AppleMusicPlayer.bundleIdentifier))

        let titleStack = NSStackView(views: [titleLabel, subtitleLabel])
        titleStack.orientation = .vertical
        titleStack.alignment = .centerX
        titleStack.spacing = DashboardMetrics.smallGap
        titleStack.translatesAutoresizingMaskIntoConstraints = false

        let centerColumn = NSStackView(views: [artworkShadowWrap, titleStack, scrubberRow, transportRow, launchStack])
        centerColumn.orientation = .vertical
        centerColumn.alignment = .centerX
        centerColumn.spacing = SurfaceCraftMetrics.mediaSectionGap
        centerColumn.translatesAutoresizingMaskIntoConstraints = false

        let preferredColWidth = centerColumn.widthAnchor.constraint(
            equalToConstant: SurfaceCraftMetrics.mediaCenterMaxWidth)
        preferredColWidth.priority = .defaultHigh
        preferredColWidth.isActive = true

        leftPane.addSubview(topRow)
        leftPane.addSubview(centerColumn)

        NSLayoutConstraint.activate([
            statusDot.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaStatusDotSize),
            statusDot.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaStatusDotSize),

            topRow.leadingAnchor.constraint(equalTo: leftPane.leadingAnchor, constant: SurfaceCraftMetrics.mediaPadH),
            topRow.trailingAnchor.constraint(
                equalTo: leftPane.trailingAnchor, constant: -SurfaceCraftMetrics.mediaPadH),
            topRow.topAnchor.constraint(equalTo: leftPane.topAnchor, constant: SurfaceCraftMetrics.mediaPadV),

            artworkShadowWrap.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaArtworkSize),
            artworkShadowWrap.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaArtworkSize),
            artworkContainer.leadingAnchor.constraint(equalTo: artworkShadowWrap.leadingAnchor),
            artworkContainer.trailingAnchor.constraint(equalTo: artworkShadowWrap.trailingAnchor),
            artworkContainer.topAnchor.constraint(equalTo: artworkShadowWrap.topAnchor),
            artworkContainer.bottomAnchor.constraint(equalTo: artworkShadowWrap.bottomAnchor),
            artworkImageView.leadingAnchor.constraint(equalTo: artworkContainer.leadingAnchor),
            artworkImageView.trailingAnchor.constraint(equalTo: artworkContainer.trailingAnchor),
            artworkImageView.topAnchor.constraint(equalTo: artworkContainer.topAnchor),
            artworkImageView.bottomAnchor.constraint(equalTo: artworkContainer.bottomAnchor),

            titleStack.widthAnchor.constraint(equalTo: centerColumn.widthAnchor),
            titleLabel.widthAnchor.constraint(lessThanOrEqualTo: titleStack.widthAnchor),
            subtitleLabel.widthAnchor.constraint(lessThanOrEqualTo: titleStack.widthAnchor),
            scrubberRow.widthAnchor.constraint(equalTo: centerColumn.widthAnchor),
            elapsedLabel.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaTimeLabelWidth),
            durationLabel.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaTimeLabelWidth),

            centerColumn.centerXAnchor.constraint(equalTo: leftPane.centerXAnchor),
            centerColumn.leadingAnchor.constraint(
                greaterThanOrEqualTo: leftPane.leadingAnchor, constant: SurfaceCraftMetrics.mediaPadH),
            centerColumn.trailingAnchor.constraint(
                lessThanOrEqualTo: leftPane.trailingAnchor, constant: -SurfaceCraftMetrics.mediaPadH),
            centerColumn.widthAnchor.constraint(lessThanOrEqualToConstant: SurfaceCraftMetrics.mediaCenterMaxWidth),
            centerColumn.centerYAnchor.constraint(
                equalTo: leftPane.centerYAnchor, constant: SurfaceCraftMetrics.mediaStageGap),
        ])
    }

    private func setupRightLyricsPane() {
        lyricsEyebrow.font = SurfaceCraftMetrics.mediaEyebrowFont
        lyricsEyebrow.textColor = FlashColor.textSecondary
        lyricsEyebrow.translatesAutoresizingMaskIntoConstraints = false

        lyricsModeBadge.font = SurfaceCraftMetrics.mediaEyebrowFont
        lyricsModeBadge.textColor = FlashColor.textTertiary
        lyricsModeBadge.alignment = .right
        lyricsModeBadge.translatesAutoresizingMaskIntoConstraints = false

        let headerSpacer = NSView()
        headerSpacer.translatesAutoresizingMaskIntoConstraints = false
        let headerRow = NSStackView(views: [lyricsEyebrow, headerSpacer, lyricsModeBadge])
        headerRow.orientation = .horizontal
        headerRow.alignment = .centerY
        headerRow.translatesAutoresizingMaskIntoConstraints = false

        lyricsStack.orientation = .vertical
        lyricsStack.alignment = .leading
        lyricsStack.spacing = SurfaceCraftMetrics.mediaLyricsLineGap
        lyricsStack.edgeInsets = NSEdgeInsets(
            top: SurfaceCraftMetrics.mediaStageGap,
            left: SurfaceCraftMetrics.mediaZeroBorderWidth,
            bottom: SurfaceCraftMetrics.mediaPadV,
            right: SurfaceCraftMetrics.mediaStageGap
        )
        lyricsStack.translatesAutoresizingMaskIntoConstraints = false

        let clip = FlippedClipView()
        clip.drawsBackground = false
        lyricsScroll.contentView = clip
        lyricsScroll.documentView = lyricsStack
        lyricsScroll.hasVerticalScroller = true
        lyricsScroll.hasHorizontalScroller = false
        lyricsScroll.autohidesScrollers = true
        lyricsScroll.scrollerStyle = .overlay
        lyricsScroll.drawsBackground = false
        lyricsScroll.borderType = .noBorder
        lyricsScroll.translatesAutoresizingMaskIntoConstraints = false
        lyricsScroll.setAccessibilityIdentifier("flash.media.lyrics")

        lyricsStatusLabel.font = SurfaceCraftMetrics.mediaLyricsPlainFont
        lyricsStatusLabel.textColor = FlashColor.textTertiary
        lyricsStatusLabel.alignment = .left
        lyricsStatusLabel.translatesAutoresizingMaskIntoConstraints = false

        rightPane.addSubview(headerRow)
        rightPane.addSubview(lyricsScroll)

        NSLayoutConstraint.activate([
            headerRow.leadingAnchor.constraint(
                equalTo: rightPane.leadingAnchor, constant: SurfaceCraftMetrics.mediaLyricsPadH),
            headerRow.trailingAnchor.constraint(
                equalTo: rightPane.trailingAnchor, constant: -SurfaceCraftMetrics.mediaLyricsPadH),
            headerRow.topAnchor.constraint(equalTo: rightPane.topAnchor, constant: SurfaceCraftMetrics.mediaPadV),
            headerRow.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaLyricsHeaderHeight),

            lyricsScroll.leadingAnchor.constraint(
                equalTo: rightPane.leadingAnchor, constant: SurfaceCraftMetrics.mediaLyricsPadH),
            lyricsScroll.trailingAnchor.constraint(
                equalTo: rightPane.trailingAnchor, constant: -SurfaceCraftMetrics.mediaLyricsPadH),
            lyricsScroll.topAnchor.constraint(equalTo: headerRow.bottomAnchor, constant: DashboardMetrics.smallGap),
            lyricsScroll.bottomAnchor.constraint(
                equalTo: rightPane.bottomAnchor, constant: -SurfaceCraftMetrics.mediaLyricsPadV),

            lyricsStack.leadingAnchor.constraint(equalTo: clip.leadingAnchor),
            lyricsStack.trailingAnchor.constraint(equalTo: clip.trailingAnchor),
            lyricsStack.topAnchor.constraint(equalTo: clip.topAnchor),
        ])
    }

    private func configureCircleButton(
        _ button: NSButton,
        symbol: String,
        pointSize: CGFloat,
        size: CGFloat,
        accessibility: String,
        action: Selector
    ) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.title = ""
        button.wantsLayer = true
        button.layer?.cornerRadius = size / SurfaceCraftMetrics.mediaHalfRadiusDivisor
        button.layer?.borderWidth = PanelMetrics.dividerWidth
        button.refusesFirstResponder = true
        button.target = self
        button.action = action
        button.setAccessibilityLabel(accessibility)
        let config = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: pointSize, bold: true)
        button.image = NSImage(systemSymbolName: symbol, accessibilityDescription: accessibility)?
            .withSymbolConfiguration(config)
        button.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            button.widthAnchor.constraint(equalToConstant: size),
            button.heightAnchor.constraint(equalToConstant: size),
        ])
    }

    private func makeLaunchPill(title: String, bundleID: String) -> NSButton {
        let button = NSButton(title: title, target: self, action: #selector(launchPillClicked(_:)))
        button.identifier = NSUserInterfaceItemIdentifier(bundleID)
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = SurfaceCraftMetrics.mediaPillRadius
        button.layer?.borderWidth = PanelMetrics.dividerWidth
        button.font = SurfaceCraftMetrics.mediaPillFont
        button.refusesFirstResponder = true
        button.translatesAutoresizingMaskIntoConstraints = false
        button.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.mediaPillHeight).isActive = true
        return button
    }

    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window == nil {
            stopPlaybackTimer()
        } else {
            syncPlaybackTimer()
        }
    }

    /// Updates displayed tracks, scrubber timing, album cover fetch, and synced lyrics fetch.
    public func configure(tracks: [NowPlayingTrackItem], isReading: Bool, statusMessage: String?) {
        let previousToken = selectedTrack?.token
        self.tracks = tracks
        self.isReading = isReading
        self.statusMessage = statusMessage
        if let prev = previousToken, let idx = tracks.firstIndex(where: { $0.token == prev }) {
            selectedTrackIndex = idx
        } else {
            selectedTrackIndex = 0
        }
        renderTrackState()
        applyPalette()
    }

    /// Updates the live system volume slider, mute icon, and output device popup.
    public func configureAudio(volume: Float?, isMuted: Bool, devices: [AudioOutputItem]) {
        self.outputDevices = devices
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        if let volume {
            let clamped = min(max(Double(volume), 0), 1)
            volumeSlider.isEnabled = true
            volumeSlider.doubleValue = clamped
            let pct = Int((clamped * SurfaceCraftMetrics.mediaVolumePercentScale).rounded())
            volumePercentLabel.stringValue = isMuted ? "Mute" : "\(pct)%"
        } else {
            volumeSlider.isEnabled = false
            volumeSlider.doubleValue = 0
            volumePercentLabel.stringValue = "—"
        }
        let symbolName =
            isMuted || (volume ?? 0) <= 0.001
            ? "speaker.slash.fill"
            : ((volume ?? 0) < 0.45 ? "speaker.wave.1.fill" : "speaker.wave.2.fill")
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.mediaStepGlyphSize, bold: false)
        muteButton.image = NSImage(systemSymbolName: symbolName, accessibilityDescription: "Mute")?
            .withSymbolConfiguration(cfg)
        muteButton.contentTintColor = isMuted ? SurfaceCraftMetrics.mediaFavoriteActive : FlashColor.textSecondary

        outputPopup.removeAllItems()
        if devices.isEmpty {
            outputPopup.addItem(withTitle: "System Output")
            outputPopup.isEnabled = false
        } else {
            outputPopup.isEnabled = true
            var defaultIdx = 0
            for (idx, dev) in devices.enumerated() {
                outputPopup.addItem(withTitle: dev.name)
                if dev.isDefault { defaultIdx = idx }
            }
            outputPopup.selectItem(at: defaultIdx)
        }
        audioDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
    }

    /// Cycles to the next active player when multiple music apps are running.
    @discardableResult
    public func selectNextPlayer() -> Bool {
        guard tracks.count > 1 else { return false }
        selectedTrackIndex = (selectedTrackIndex + 1) % tracks.count
        renderTrackState()
        applyPalette()
        return true
    }

    private func renderTrackState() {
        for sub in playerSwitcherStack.arrangedSubviews {
            playerSwitcherStack.removeArrangedSubview(sub)
            sub.removeFromSuperview()
        }
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua

        if tracks.count > 1 {
            for (idx, item) in tracks.enumerated() {
                let pill = NSButton(
                    title: "  \(item.appName)  ", target: self, action: #selector(playerPillClicked(_:)))
                pill.tag = idx
                pill.isBordered = false
                pill.wantsLayer = true
                pill.layer?.cornerRadius = SurfaceCraftMetrics.gridTabRadius
                pill.font = SurfaceCraftMetrics.gridTabFont
                pill.contentTintColor = idx == selectedTrackIndex ? FlashColor.textPrimary : FlashColor.textSecondary
                pill.layer?.backgroundColor =
                    idx == selectedTrackIndex
                    ? SurfaceCraftMetrics.gridTabActive(dark: dark).cgColor
                    : VisualPrimitiveMetrics.clearColor.cgColor
                pill.refusesFirstResponder = true
                playerSwitcherStack.addArrangedSubview(pill)
            }
            playerSwitcherStack.isHidden = false
        } else {
            playerSwitcherStack.isHidden = true
        }

        guard let track = selectedTrack else {
            isActivelyPlaying = false
            trackDurationSeconds = 0
            anchorPositionSeconds = 0
            stopPlaybackTimer()
            loadedArtworkKey = nil
            loadedLyricsKey = nil
            artworkTask?.cancel()
            lyricsTask?.cancel()

            statusDot.layer?.backgroundColor = SurfaceCraftMetrics.mediaIdleDot.cgColor
            eyebrowLabel.stringValue = isReading ? "READING" : "IDLE"
            titleLabel.stringValue = isReading ? "Checking players\u{2026}" : "Nothing Playing"
            subtitleLabel.stringValue = statusMessage ?? "Launch Spotify or Apple Music below"
            setFallbackArtwork(bundleID: nil)
            setAmbientBackdrop(nil)

            openAppButton.isHidden = true
            scrubberRow.isHidden = true
            transportRow.isHidden = true
            launchStack.isHidden = isReading
            showLyricsPlaceholder(
                badge: "",
                message: isReading
                    ? "Checking Spotify and Apple Music\u{2026}"
                    : "Start a track in Spotify or Apple Music to see live album art, synced lyrics, and playback controls."
            )
            return
        }

        statusDot.layer?.backgroundColor =
            track.isPlaying ? SurfaceCraftMetrics.mediaPlayingDot.cgColor : SurfaceCraftMetrics.mediaPausedDot.cgColor
        eyebrowLabel.stringValue = "\(track.appName.uppercased()) · \(track.isPlaying ? "PLAYING" : "PAUSED")"
        titleLabel.stringValue = track.title.isEmpty ? "Unknown Track" : track.title
        let subParts = [track.artist, track.album].filter { !$0.isEmpty }
        subtitleLabel.stringValue = subParts.isEmpty ? track.appName : subParts.joined(separator: " · ")

        // Scrubber anchor
        isActivelyPlaying = track.isPlaying
        trackDurationSeconds = track.durationSeconds ?? 0
        anchorPositionSeconds = track.positionSeconds ?? 0
        anchorWallTime = Date()
        scrubberRow.isHidden = trackDurationSeconds <= 0
        updateScrubberDisplay()
        syncPlaybackTimer()

        // Artwork loading
        let artKey = track.artworkURL ?? "bundle:\(track.bundleID)"
        if loadedArtworkKey != artKey {
            loadedArtworkKey = artKey
            artworkTask?.cancel()
            setFallbackArtwork(bundleID: track.bundleID)
            setAmbientBackdrop(nil)
            if let artURL = track.artworkURL, !artURL.isEmpty {
                artworkTask = Task { @MainActor [weak self] in
                    guard let self, let image = await self.enrichment.loadArtwork(urlString: artURL) else { return }
                    guard self.loadedArtworkKey == artKey else { return }
                    self.artworkImageView.image = image
                    self.artworkImageView.imageScaling = .scaleProportionallyUpOrDown
                    self.artworkImageView.contentTintColor = nil
                    if let ambient = self.enrichment.ambientBackdrop(for: image, cacheKey: artKey) {
                        self.setAmbientBackdrop(ambient)
                    }
                }
            }
        }

        // Lyrics loading
        let lyrKey = "\(track.token)|\(track.title)|\(track.artist)|\(track.album)"
        if loadedLyricsKey != lyrKey {
            loadedLyricsKey = lyrKey
            lyricsTask?.cancel()
            syncedLines = []
            syncedButtons = []
            highlightedLyricIndex = nil
            showLyricsPlaceholder(badge: "LOADING", message: "Fetching lyrics\u{2026}")
            let title = track.title
            let artist = track.artist
            let album = track.album
            let dur = track.durationSeconds
            let embedded = track.embeddedLyrics
            lyricsTask = Task { @MainActor [weak self] in
                guard let self else { return }
                let result = await self.enrichment.loadLyrics(
                    title: title, artist: artist, album: album, durationSeconds: dur, embeddedLyrics: embedded)
                guard self.loadedLyricsKey == lyrKey else { return }
                self.renderLyrics(result, for: track)
            }
        }

        let playSymbol = track.isPlaying ? "pause.fill" : "play.fill"
        let playCfg = SurfaceCraftMetrics.mediaSymbolConfig(
            pointSize: SurfaceCraftMetrics.mediaPlayGlyphSize, bold: true)
        playPauseButton.image = NSImage(systemSymbolName: playSymbol, accessibilityDescription: playSymbol)?
            .withSymbolConfiguration(playCfg)
        playPauseButton.setAccessibilityLabel(track.isPlaying ? "Pause" : "Play")

        favoriteButton.isHidden = !track.canFavorite
        let favSymbol = track.isFavorited ? "heart.fill" : "heart"
        let favCfg = SurfaceCraftMetrics.mediaSymbolConfig(
            pointSize: SurfaceCraftMetrics.mediaStepGlyphSize, bold: true)
        favoriteButton.image = NSImage(systemSymbolName: favSymbol, accessibilityDescription: "Favorite")?
            .withSymbolConfiguration(favCfg)
        favoriteButton.contentTintColor =
            track.isFavorited ? SurfaceCraftMetrics.mediaFavoriteActive : FlashColor.textPrimary

        openAppButton.isHidden = false
        transportRow.isHidden = false
        launchStack.isHidden = true
    }

    private func setFallbackArtwork(bundleID: String?) {
        if let bundleID, !bundleID.isEmpty,
            let appURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID)
        {
            artworkImageView.image = NSWorkspace.shared.icon(forFile: appURL.path)
            artworkImageView.imageScaling = .scaleProportionallyUpOrDown
            artworkImageView.contentTintColor = nil
        } else {
            let cfg = SurfaceCraftMetrics.mediaSymbolConfig(
                pointSize: SurfaceCraftMetrics.mediaArtworkGlyphSize, bold: false)
            artworkImageView.image = NSImage(systemSymbolName: "music.note", accessibilityDescription: "Media")?
                .withSymbolConfiguration(cfg)
            artworkImageView.imageScaling = .scaleNone
            artworkImageView.contentTintColor = FlashColor.textTertiary
        }
    }

    private func setAmbientBackdrop(_ image: NSImage?) {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        backdropView.setBackdrop(image, alpha: SurfaceCraftMetrics.mediaBackdropAlpha(dark: dark))
    }

    private func applyLyricsVisibility() {
        rightPane.isHidden = !showsLyricsPane
        centerDivider.isHidden = !showsLyricsPane
        leftPaneSplitWidth?.isActive = showsLyricsPane
        leftPaneFullWidth?.isActive = !showsLyricsPane

        let symbol = showsLyricsPane ? "quote.bubble.fill" : "quote.bubble"
        let cfg = SurfaceCraftMetrics.mediaSymbolConfig(pointSize: SurfaceCraftMetrics.mediaSmallGlyphSize, bold: true)
        lyricsToggleButton.image = NSImage(systemSymbolName: symbol, accessibilityDescription: "Toggle Lyrics")?
            .withSymbolConfiguration(cfg)
        lyricsToggleButton.toolTip = showsLyricsPane ? "Hide Lyrics" : "Show Lyrics"
        lyricsToggleButton.contentTintColor = showsLyricsPane ? FlashColor.accentFill : FlashColor.textSecondary
        if showsLyricsPane {
            DispatchQueue.main.async { [weak self] in
                self?.updateSyncedLyricHighlight(forceScroll: true)
            }
        }
    }

    @objc private func lyricsToggleClicked() {
        showsLyricsPane.toggle()
        NowPlayingPreferences.showLyrics = showsLyricsPane
        applyLyricsVisibility()
    }

    private func applyPalette() {
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = SurfaceCraftMetrics.ooklaBg(dark: dark).cgColor
        scrimView.setColors(SurfaceCraftMetrics.mediaScrimColors(dark: dark))
        backdropView.setAlpha(SurfaceCraftMetrics.mediaBackdropAlpha(dark: dark))
        artworkContainer.layer?.backgroundColor = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        artworkContainer.layer?.borderColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        centerDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        audioDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor

        let surfaceFill = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: false).cgColor
        let surfaceBorder = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
        for button in [prevButton, nextButton, favoriteButton, lyricsToggleButton, openAppButton, refreshButton] {
            button.layer?.backgroundColor = surfaceFill
            button.layer?.borderColor = surfaceBorder
            if button === lyricsToggleButton {
                button.contentTintColor = showsLyricsPane ? FlashColor.accentFill : FlashColor.textSecondary
            } else if button !== favoriteButton || selectedTrack?.isFavorited != true {
                button.contentTintColor = FlashColor.textPrimary
            }
        }
        playPauseButton.layer?.backgroundColor = SurfaceCraftMetrics.mediaPlayFill(dark: dark).cgColor
        playPauseButton.layer?.borderColor = VisualPrimitiveMetrics.clearColor.cgColor
        playPauseButton.layer?.borderWidth = SurfaceCraftMetrics.mediaZeroBorderWidth
        playPauseButton.contentTintColor = SurfaceCraftMetrics.mediaPlayIcon(dark: dark)

        for case let pill as NSButton in launchStack.arrangedSubviews {
            pill.layer?.backgroundColor = surfaceFill
            pill.layer?.borderColor = surfaceBorder
            pill.contentTintColor = FlashColor.textPrimary
            let title = pill.title.trimmingCharacters(in: .whitespaces)
            pill.title = "   \(title)   "
        }
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyPalette()
        renderTrackState()
    }

    @objc private func playPauseClicked() {
        guard let track = selectedTrack else { return }
        onTogglePlayPause?(track)
    }

    @objc private func prevClicked() {
        guard let track = selectedTrack else { return }
        onPreviousTrack?(track)
    }

    @objc private func nextClicked() {
        guard let track = selectedTrack else { return }
        onNextTrack?(track)
    }

    @objc private func favoriteClicked() {
        guard let track = selectedTrack else { return }
        onToggleFavorite?(track)
    }

    @objc private func scrubberMoved(_ sender: NSSlider) {
        guard let track = selectedTrack, trackDurationSeconds > 0 else { return }
        let target = min(max(sender.doubleValue, 0), 1) * trackDurationSeconds
        anchorPositionSeconds = target
        anchorWallTime = Date()
        updateScrubberDisplay()
        updateSyncedLyricHighlight(forceScroll: true)
        onSeek?(track, target)
    }

    @objc func syncedLineClicked(_ sender: NSButton) {
        guard let track = selectedTrack, syncedLines.indices.contains(sender.tag) else { return }
        let target = syncedLines[sender.tag].timeSeconds
        anchorPositionSeconds = target
        anchorWallTime = Date()
        updateScrubberDisplay()
        updateSyncedLyricHighlight(forceScroll: true)
        onSeek?(track, target)
    }

    @objc private func openAppClicked() {
        guard let track = selectedTrack else { return }
        onShowInApp?(track)
    }

    @objc private func refreshClicked() {
        onRefresh?()
    }

    @objc private func playerPillClicked(_ sender: NSButton) {
        guard tracks.indices.contains(sender.tag) else { return }
        selectedTrackIndex = sender.tag
        renderTrackState()
        applyPalette()
    }

    @objc private func launchPillClicked(_ sender: NSButton) {
        guard let bundleID = sender.identifier?.rawValue, !bundleID.isEmpty else { return }
        onLaunchApp?(bundleID)
    }

    @objc func muteClicked() {
        onToggleMute?()
    }

    @objc func volumeSlid(_ sender: NSSlider) {
        let value = Float(sender.doubleValue)
        onVolumeChange?(value)
    }

    @objc func outputDevicePicked(_ sender: NSPopUpButton) {
        let idx = sender.indexOfSelectedItem
        guard outputDevices.indices.contains(idx) else { return }
        let dev = outputDevices[idx]
        onSelectOutputDevice?(dev.uid, dev.name)
    }
}
