import AVFAudio
import AppKit
import Foundation

/// Non-activating, draggable Space Black Matte mini mixer `NSPanel` for Offline Synthesized Ambient
/// Focus Noise. Exposes Play/Pause, 3 studio presets, 4 layer sliders, master volume, and sleep timer.
@MainActor
public final class AmbientNoiseOverlayPanel: NSPanel {
    private let contentViewBox: AmbientNoiseContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var onTogglePlayPause: (@MainActor () -> Void)? {
        get { contentViewBox.onTogglePlayPause }
        set { contentViewBox.onTogglePlayPause = newValue }
    }

    public var onSelectPreset: (@MainActor (AmbientPreset) -> Void)? {
        get { contentViewBox.onSelectPreset }
        set { contentViewBox.onSelectPreset = newValue }
    }

    public var onSetLayerVolume: (@MainActor (AmbientLayer, Int) -> Void)? {
        get { contentViewBox.onSetLayerVolume }
        set { contentViewBox.onSetLayerVolume = newValue }
    }

    public var onSetMasterVolume: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onSetMasterVolume }
        set { contentViewBox.onSetMasterVolume = newValue }
    }

    public var onSelectSleepTimer: (@MainActor (AmbientSleepTimer) -> Void)? {
        get { contentViewBox.onSelectSleepTimer }
        set { contentViewBox.onSelectSleepTimer = newValue }
    }

    public var onClose: (@MainActor () -> Void)? {
        get { contentViewBox.onClose }
        set { contentViewBox.onClose = newValue }
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        self.ordersOnScreen = ordersOnScreen
        let initialRect = NSRect(
            x: 0,
            y: 0,
            width: AmbientNoiseMetrics.panelWidth,
            height: AmbientNoiseMetrics.panelHeight
        )
        self.contentViewBox = AmbientNoiseContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = true
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.ambientnoise.panel")
        setAccessibilityLabel("Ambient Focus Noise Mixer")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: AmbientNoiseSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(AmbientNoiseModel.topRightFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
    }

    public func tearDown() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: AmbientNoiseMetrics.fallbackScreenWidth,
                height: AmbientNoiseMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte mini mixer view hosting presets, 4 layer sliders, master bus, and sleep timer.
@MainActor
private final class AmbientNoiseContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Ambient Focus Noise")
    private let playButton = NSButton()
    private let closeButton = NSButton()
    private var presetButtons: [(preset: AmbientPreset, button: NSButton)] = []
    private var layerRows: [(layer: AmbientLayer, label: NSTextField, slider: NSSlider, value: NSTextField)] = []
    private let masterLabel = NSTextField(labelWithString: "Master")
    private let masterSlider = NSSlider()
    private let masterValue = NSTextField(labelWithString: "45%")
    private var sleepButtons: [(timer: AmbientSleepTimer, button: NSButton)] = []
    private let sleepStatusLabel = NSTextField(labelWithString: "")

    var onTogglePlayPause: (@MainActor () -> Void)?
    var onSelectPreset: (@MainActor (AmbientPreset) -> Void)?
    var onSetLayerVolume: (@MainActor (AmbientLayer, Int) -> Void)?
    var onSetMasterVolume: (@MainActor (Int) -> Void)?
    var onSelectSleepTimer: (@MainActor (AmbientSleepTimer) -> Void)?
    var onClose: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = AmbientNoiseMetrics.panelCornerRadius
        layer?.borderWidth = AmbientNoiseMetrics.borderWidth
        layer?.backgroundColor = AmbientNoiseMetrics.panelBackground(for: self)
        layer?.borderColor = AmbientNoiseMetrics.panelBorder(for: self)

        titleLabel.font = AmbientNoiseMetrics.titleFont
        titleLabel.textColor = AmbientNoiseMetrics.primaryTextColor

        configureButton(playButton, action: #selector(handleTogglePlay))
        applyButtonStyle(playButton, title: "Play", selected: false)

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Ambient Mixer"
        )?.withSymbolConfiguration(AmbientNoiseMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = AmbientNoiseMetrics.secondaryTextColor

        addSubview(titleLabel)
        addSubview(playButton)
        addSubview(closeButton)

        for (index, preset) in AmbientPreset.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handlePreset(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: preset.title, selected: false)
            addSubview(btn)
            presetButtons.append((preset: preset, button: btn))
        }

        for (index, layer) in AmbientLayer.allCases.enumerated() {
            let label = NSTextField(labelWithString: layer.title)
            label.font = AmbientNoiseMetrics.controlFont
            label.textColor = AmbientNoiseMetrics.secondaryTextColor

            let slider = makeVolumeSlider(tag: index, action: #selector(handleLayerSlider(_:)))
            let value = NSTextField(labelWithString: "0%")
            value.font = AmbientNoiseMetrics.valueFont
            value.textColor = AmbientNoiseMetrics.primaryTextColor
            value.alignment = .right

            addSubview(label)
            addSubview(slider)
            addSubview(value)
            layerRows.append((layer: layer, label: label, slider: slider, value: value))
        }

        masterLabel.font = AmbientNoiseMetrics.selectedControlFont
        masterLabel.textColor = AmbientNoiseMetrics.primaryTextColor
        configureSlider(masterSlider, tag: 0, action: #selector(handleMasterSlider(_:)))
        masterValue.font = AmbientNoiseMetrics.valueFont
        masterValue.textColor = AmbientNoiseMetrics.accentTextColor
        masterValue.alignment = .right

        addSubview(masterLabel)
        addSubview(masterSlider)
        addSubview(masterValue)

        for (index, timer) in AmbientSleepTimer.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handleSleep(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: timer.title, selected: false)
            addSubview(btn)
            sleepButtons.append((timer: timer, button: btn))
        }

        sleepStatusLabel.font = AmbientNoiseMetrics.valueFont
        sleepStatusLabel.textColor = AmbientNoiseMetrics.secondaryTextColor
        sleepStatusLabel.alignment = .right
        addSubview(sleepStatusLabel)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: AmbientNoiseSnapshot) {
        applyButtonStyle(
            playButton,
            title: snapshot.isPlaying ? "Pause" : "Play",
            selected: snapshot.isPlaying
        )
        for entry in presetButtons {
            applyButtonStyle(
                entry.button,
                title: entry.preset.title,
                selected: snapshot.activePreset == entry.preset
            )
        }
        for row in layerRows {
            let vol = snapshot.levels.volume(for: row.layer)
            row.slider.integerValue = vol
            row.value.stringValue = "\(vol)%"
        }
        masterSlider.integerValue = snapshot.levels.master
        masterValue.stringValue = "\(snapshot.levels.master)%"

        for entry in sleepButtons {
            applyButtonStyle(
                entry.button,
                title: entry.timer.title,
                selected: snapshot.sleepTimer == entry.timer
            )
        }
        sleepStatusLabel.stringValue = snapshot.sleepRemainingFormatted ?? ""
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func makeVolumeSlider(tag: Int, action: Selector) -> NSSlider {
        let slider = NSSlider()
        configureSlider(slider, tag: tag, action: action)
        return slider
    }

    private func configureSlider(_ slider: NSSlider, tag: Int, action: Selector) {
        slider.minValue = Double(AmbientNoiseMetrics.minVolume)
        slider.maxValue = Double(AmbientNoiseMetrics.maxVolume)
        slider.isContinuous = true
        slider.tag = tag
        slider.target = self
        slider.action = action
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = AmbientNoiseMetrics.buttonCornerRadius
        button.layer?.backgroundColor = AmbientNoiseMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? AmbientNoiseMetrics.selectedBackground(for: self)
            : AmbientNoiseMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? AmbientNoiseMetrics.selectedControlFont : AmbientNoiseMetrics.controlFont,
                .foregroundColor: selected
                    ? AmbientNoiseMetrics.accentTextColor
                    : AmbientNoiseMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = AmbientNoiseMetrics.padding
        let gap = AmbientNoiseMetrics.itemGap
        let innerWidth = bounds.width - pad * AmbientNoiseMetrics.halfDivisor

        // Top header row: Title + Play/Pause + Close.
        let headerY = bounds.height - pad - AmbientNoiseMetrics.headerHeight
        let closeX = bounds.width - pad - AmbientNoiseMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: AmbientNoiseMetrics.iconButtonWidth,
            height: AmbientNoiseMetrics.headerHeight
        )
        let playX = closeX - gap - AmbientNoiseMetrics.playButtonWidth
        playButton.frame = NSRect(
            x: playX,
            y: headerY,
            width: AmbientNoiseMetrics.playButtonWidth,
            height: AmbientNoiseMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((AmbientNoiseMetrics.headerHeight - titleLabel.frame.height) / AmbientNoiseMetrics.halfDivisor).rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: max(0, playX - gap - pad),
            height: titleLabel.frame.height
        )

        // 3 studio preset buttons.
        let presetsY = headerY - AmbientNoiseMetrics.rowGap - AmbientNoiseMetrics.buttonHeight
        let presetW =
            ((innerWidth - gap * AmbientNoiseMetrics.twoGapCount) / AmbientNoiseMetrics.threeColumnCount)
            .rounded(.down)
        for (index, entry) in presetButtons.enumerated() {
            let x = pad + CGFloat(index) * (presetW + gap)
            entry.button.frame = NSRect(x: x, y: presetsY, width: presetW, height: AmbientNoiseMetrics.buttonHeight)
        }

        // 4 layer sliders + Master slider.
        let rowH = AmbientNoiseMetrics.sliderRowHeight
        let labelW = AmbientNoiseMetrics.sliderLabelWidth
        let valW = AmbientNoiseMetrics.sliderValueWidth
        let sliderX = pad + labelW + gap
        let sliderW = max(0, innerWidth - labelW - valW - gap * AmbientNoiseMetrics.twoGapCount)
        let valX = bounds.width - pad - valW

        var cursorY = presetsY - AmbientNoiseMetrics.rowGap - rowH
        for row in layerRows {
            layoutSliderRow(
                label: row.label,
                slider: row.slider,
                value: row.value,
                y: cursorY,
                pad: pad,
                labelW: labelW,
                sliderX: sliderX,
                sliderW: sliderW,
                valX: valX,
                valW: valW,
                rowH: rowH
            )
            cursorY -= rowH + gap
        }

        layoutSliderRow(
            label: masterLabel,
            slider: masterSlider,
            value: masterValue,
            y: cursorY,
            pad: pad,
            labelW: labelW,
            sliderX: sliderX,
            sliderW: sliderW,
            valX: valX,
            valW: valW,
            rowH: rowH
        )

        // Sleep timer row at bottom.
        let sleepY = pad
        let sleepW =
            ((innerWidth - gap * AmbientNoiseMetrics.threeGapCount) / AmbientNoiseMetrics.fourColumnCount)
            .rounded(.down)
        for (index, entry) in sleepButtons.enumerated() {
            let x = pad + CGFloat(index) * (sleepW + gap)
            entry.button.frame = NSRect(x: x, y: sleepY, width: sleepW, height: AmbientNoiseMetrics.buttonHeight)
        }
        sleepStatusLabel.frame = NSRect(
            x: pad,
            y: sleepY + AmbientNoiseMetrics.buttonHeight,
            width: innerWidth,
            height: AmbientNoiseMetrics.rowGap
        )
    }

    private func layoutSliderRow(
        label: NSTextField,
        slider: NSSlider,
        value: NSTextField,
        y: CGFloat,
        pad: CGFloat,
        labelW: CGFloat,
        sliderX: CGFloat,
        sliderW: CGFloat,
        valX: CGFloat,
        valW: CGFloat,
        rowH: CGFloat
    ) {
        label.sizeToFit()
        let labelY = y + ((rowH - label.frame.height) / AmbientNoiseMetrics.halfDivisor).rounded()
        label.frame = NSRect(x: pad, y: labelY, width: labelW, height: label.frame.height)
        slider.frame = NSRect(x: sliderX, y: y, width: sliderW, height: rowH)
        value.sizeToFit()
        let valY = y + ((rowH - value.frame.height) / AmbientNoiseMetrics.halfDivisor).rounded()
        value.frame = NSRect(x: valX, y: valY, width: valW, height: value.frame.height)
    }

    @objc private func handleTogglePlay() { onTogglePlayPause?() }
    @objc private func handleClose() { onClose?() }

    @objc private func handlePreset(_ sender: NSButton) {
        let all = AmbientPreset.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectPreset?(all[sender.tag])
    }

    @objc private func handleLayerSlider(_ sender: NSSlider) {
        let all = AmbientLayer.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSetLayerVolume?(all[sender.tag], sender.integerValue)
    }

    @objc private func handleMasterSlider(_ sender: NSSlider) {
        onSetMasterVolume?(sender.integerValue)
    }

    @objc private func handleSleep(_ sender: NSButton) {
        let all = AmbientSleepTimer.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectSleepTimer?(all[sender.tag])
    }
}

/// Real-time CoreAudio DSP state box accessed exclusively inside the single audio render callback thread.
private final class StereoDspRenderBox: @unchecked Sendable {
    var left = AmbientDspEngine(seed: AmbientNoiseMetrics.defaultSeed)
    var right = AmbientDspEngine(seed: AmbientNoiseMetrics.secondarySeed)
}

/// Live driver owning lazy `AVAudioEngine` + `AVAudioSourceNode`, lock-free `AmbientDspGainBridge`,
/// active-only sleep timer, and mini mixer `AmbientNoiseOverlayPanel`.
/// Holds `engine == nil`, zero audio hardware, zero timers, and zero CPU while stopped or hidden.
/// The engine stops itself when the output device's format changes, so the driver rebuilds it then, and a
/// start that keeps failing ends in `onAudioFailure` instead of a silent "playing" panel.
@MainActor
public final class LiveAmbientNoiseDriver: AmbientNoiseDriver {
    public private(set) var panel: AmbientNoiseOverlayPanel?
    public private(set) var engine: AVAudioEngine?
    private var sourceNode: AVAudioSourceNode?
    private let gainBridge = AmbientDspGainBridge()
    private var sleepTimer: Timer?
    private var retryTimer: Timer?
    private var retry = AmbientAudioRetry()
    private var configurationObserver: (any NSObjectProtocol)?
    private var engineGeneration = 0
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let startsAudioEngine: Bool
    private let startsTimer: Bool

    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onSelectPreset: (@MainActor (AmbientPreset) -> Void)?
    public var onSetLayerVolume: (@MainActor (AmbientLayer, Int) -> Void)?
    public var onSetMasterVolume: (@MainActor (Int) -> Void)?
    public var onSelectSleepTimer: (@MainActor (AmbientSleepTimer) -> Void)?
    public var onSleepTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onAudioFailure: (@MainActor (AmbientAudioFailure) -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    /// Read from the engine itself: it can stop on its own (device change) while `engine` is still set.
    public var isAudioRunning: Bool {
        engine?.isRunning == true
    }

    public var hasSleepTimer: Bool {
        sleepTimer != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        startsAudioEngine: Bool = true,
        startsTimer: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.startsAudioEngine = startsAudioEngine
        self.startsTimer = startsTimer
    }

    public func showOrUpdate(snapshot: AmbientNoiseSnapshot) {
        gainBridge.update(levels: snapshot.levels)
        if snapshot.isShown {
            ensurePanel().showOrUpdate(snapshot: snapshot)
        } else {
            panel?.hide()
        }

        if snapshot.isPlaying {
            startAudioIfNeeded()
            if snapshot.sleepTimer != .off {
                startSleepTimerIfNeeded()
            } else {
                stopSleepTimer()
            }
        } else {
            stopAudio()
        }
    }

    public func hidePanel() {
        panel?.hide()
    }

    public func stopAudio() {
        stopSleepTimer()
        retryTimer?.invalidate()
        retryTimer = nil
        retry.reset()
        releaseEngine()
    }

    public func tearDown() {
        stopAudio()
        panel?.tearDown()
        panel = nil
    }

    private func ensurePanel() -> AmbientNoiseOverlayPanel {
        if let panel {
            return panel
        }
        let created = AmbientNoiseOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onTogglePlayPause = { [weak self] in self?.onTogglePlayPause?() }
        created.onSelectPreset = { [weak self] preset in self?.onSelectPreset?(preset) }
        created.onSetLayerVolume = { [weak self] layer, vol in self?.onSetLayerVolume?(layer, vol) }
        created.onSetMasterVolume = { [weak self] vol in self?.onSetMasterVolume?(vol) }
        created.onSelectSleepTimer = { [weak self] timer in self?.onSelectSleepTimer?(timer) }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private func startAudioIfNeeded() {
        guard startsAudioEngine else { return }
        if let engine, !engine.isRunning {
            releaseEngine()
        }
        guard engine == nil, retry.canStart else { return }
        do {
            try startEngine()
            retry.recordSuccess()
        } catch {
            handleStartFailure(errorCode: (error as NSError).code)
        }
    }

    private func startEngine() throws {
        guard
            let format = AVAudioFormat(
                standardFormatWithSampleRate: AmbientNoiseMetrics.sampleRate,
                channels: AmbientNoiseMetrics.stereoChannels
            )
        else {
            throw AmbientAudioStartError.formatUnavailable
        }
        let newEngine = AVAudioEngine()
        let node = Self.makeSourceNode(format: format, gainBridge: gainBridge)
        newEngine.attach(node)
        do {
            #if compiler(>=6.4) && canImport(MediaIntents)
                if #available(macOS 27.0, *) {
                    try newEngine.connectNode(node, to: newEngine.mainMixerNode, format: format)
                } else {
                    newEngine.connect(node, to: newEngine.mainMixerNode, format: format)
                }
            #else
                newEngine.connect(node, to: newEngine.mainMixerNode, format: format)
            #endif
            newEngine.mainMixerNode.outputVolume = AmbientNoiseMetrics.clipBound
            // Watched before start(): a device change right after start() returns stops the engine and posts its
            // only notification, which a later registration would miss, leaving a silent "playing" panel.
            observeConfigurationChange(of: newEngine)
            try newEngine.start()
        } catch {
            removeConfigurationObserver()
            newEngine.stop()
            newEngine.detach(node)
            throw error
        }
        sourceNode = node
        engine = newEngine
    }

    private func handleStartFailure(errorCode: Int) {
        switch retry.recordFailure() {
        case .retry(let delayMs):
            retryTimer = Timer.scheduledTimer(
                withTimeInterval: TimeInterval(delayMs) / AmbientNoiseMetrics.msPerSecondDouble,
                repeats: false
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.retryStart()
                }
            }
        case .giveUp(let attempts):
            // The gate is already closed here, because the controller answers by calling `stopAudio` at once.
            onAudioFailure?(AmbientAudioFailure(attempts: attempts, errorCode: errorCode))
        }
    }

    private func retryStart() {
        retryTimer = nil
        retry.retryDue()
        startAudioIfNeeded()
    }

    private func observeConfigurationChange(of observed: AVAudioEngine) {
        engineGeneration += 1
        let generation = engineGeneration
        configurationObserver = NotificationCenter.default.addObserver(
            forName: NSNotification.Name.AVAudioEngineConfigurationChange,
            object: observed,
            queue: nil
        ) { [weak self] _ in
            // Posted on the engine's internal queue, where tearing the engine down can deadlock: hop first.
            Task { @MainActor [weak self] in
                self?.handleConfigurationChange(generation: generation)
            }
        }
    }

    private func handleConfigurationChange(generation: Int) {
        let rebuilds = AmbientAudioRetry.rebuildsAfterConfigurationChange(
            isCurrentGeneration: generation == engineGeneration,
            hasEngine: engine != nil,
            isEngineRunning: engine?.isRunning == true
        )
        guard rebuilds else { return }
        // The engine has already stopped; a fresh one connects to the new device's format.
        releaseEngine()
        startAudioIfNeeded()
    }

    private func removeConfigurationObserver() {
        if let configurationObserver {
            NotificationCenter.default.removeObserver(configurationObserver)
            self.configurationObserver = nil
        }
    }

    private func releaseEngine() {
        removeConfigurationObserver()
        if let engine {
            engine.stop()
            if let sourceNode {
                engine.detach(sourceNode)
            }
        }
        sourceNode = nil
        engine = nil
    }

    private func startSleepTimerIfNeeded() {
        guard startsTimer, sleepTimer == nil else { return }
        sleepTimer = Timer.scheduledTimer(
            withTimeInterval: AmbientNoiseMetrics.sleepTickIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onSleepTick?()
            }
        }
    }

    private func stopSleepTimer() {
        sleepTimer?.invalidate()
        sleepTimer = nil
    }

    private nonisolated static func makeSourceNode(
        format: AVAudioFormat,
        gainBridge: AmbientDspGainBridge
    ) -> AVAudioSourceNode {
        let dsp = StereoDspRenderBox()
        return AVAudioSourceNode(format: format) { _, _, frameCount, audioBufferList -> OSStatus in
            let gains = gainBridge.readGains()
            let buffers = UnsafeMutableAudioBufferListPointer(audioBufferList)
            let count = Int(frameCount)
            for frame in 0..<count {
                let leftSample = dsp.left.nextMixedSample(
                    master: gains.master,
                    brown: gains.brown,
                    pink: gains.pink,
                    rain: gains.rain,
                    white: gains.white
                )
                let rightSample = dsp.right.nextMixedSample(
                    master: gains.master,
                    brown: gains.brown,
                    pink: gains.pink,
                    rain: gains.rain,
                    white: gains.white
                )
                if buffers.count >= 2 {
                    if let leftPtr = buffers[0].mData?.assumingMemoryBound(to: Float.self) {
                        leftPtr[frame] = leftSample
                    }
                    if let rightPtr = buffers[1].mData?.assumingMemoryBound(to: Float.self) {
                        rightPtr[frame] = rightSample
                    }
                } else if let monoPtr = buffers.first?.mData?.assumingMemoryBound(to: Float.self) {
                    monoPtr[frame] = leftSample
                }
            }
            return noErr
        }
    }
}

private enum AmbientAudioStartError: Error {
    case formatUnavailable
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites without audio hardware.
@MainActor
public final class RecordingAmbientNoiseDriver: AmbientNoiseDriver {
    public private(set) var isShown = false
    public private(set) var isAudioRunning = false
    public private(set) var hasSleepTimer = false
    public private(set) var updateCount = 0
    public private(set) var stopCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: AmbientNoiseSnapshot?

    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onSelectPreset: (@MainActor (AmbientPreset) -> Void)?
    public var onSetLayerVolume: (@MainActor (AmbientLayer, Int) -> Void)?
    public var onSetMasterVolume: (@MainActor (Int) -> Void)?
    public var onSelectSleepTimer: (@MainActor (AmbientSleepTimer) -> Void)?
    public var onSleepTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onAudioFailure: (@MainActor (AmbientAudioFailure) -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: AmbientNoiseSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
        isAudioRunning = snapshot.isPlaying
        hasSleepTimer = snapshot.isPlaying && snapshot.sleepTimer != .off
    }

    public func hidePanel() {
        isShown = false
    }

    public func stopAudio() {
        isAudioRunning = false
        hasSleepTimer = false
        stopCount += 1
    }

    public func tearDown() {
        isShown = false
        isAudioRunning = false
        hasSleepTimer = false
        tearDownCount += 1
    }

    /// Plays the live driver's give-up path: output is gone and the controller is told once.
    public func simulateAudioFailure(_ failure: AmbientAudioFailure) {
        isAudioRunning = false
        onAudioFailure?(failure)
    }
}
