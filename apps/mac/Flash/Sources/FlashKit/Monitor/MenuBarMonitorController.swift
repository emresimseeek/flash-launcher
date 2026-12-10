import AppKit
import FlashCore
import Foundation

/// Headless test seam over a transient menu bar status item so logic tests never touch `NSStatusBar.system`.
@MainActor
public protocol MenuBarMonitorStatusPresenting: AnyObject {
    var isVisible: Bool { get }
    func show(title: String, symbolName: String, isHighLoad: Bool, toolTip: String, menu: NSMenu)
    func hide()
}

/// Live presenter backed by `StatusItemHost`, inheriting autosave naming and timing probe lines.
@MainActor
public final class StatusHostMenuBarMonitorPresenter: MenuBarMonitorStatusPresenting {
    private let statusHost: StatusItemHost
    private let key: String

    public init(statusHost: StatusItemHost, key: String = MenuBarMonitorMetrics.statusItemKey) {
        self.statusHost = statusHost
        self.key = key
    }

    public var isVisible: Bool {
        statusHost.isShown(key: key)
    }

    public func show(title: String, symbolName: String, isHighLoad: Bool, toolTip: String, menu: NSMenu) {
        let image = NSImage(systemSymbolName: symbolName, accessibilityDescription: "System Monitor")
        image?.isTemplate = !isHighLoad
        statusHost.show(key: key, title: title, image: image, toolTip: toolTip, menu: menu)
    }

    public func hide() {
        statusHost.hide(key: key)
    }
}

/// Headless recording presenter used in logic tests and `--system-runner record` runs.
@MainActor
public final class RecordingMenuBarMonitorPresenter: MenuBarMonitorStatusPresenting {
    public private(set) var isVisible = false
    public private(set) var showCount = 0
    public private(set) var hideCount = 0
    public private(set) var lastTitle: String?
    public private(set) var lastSymbolName: String?
    public private(set) var lastIsHighLoad = false
    public private(set) var lastToolTip: String?
    public private(set) var lastMenu: NSMenu?

    public init() {}

    public func show(title: String, symbolName: String, isHighLoad: Bool, toolTip: String, menu: NSMenu) {
        isVisible = true
        showCount += 1
        lastTitle = title
        lastSymbolName = symbolName
        lastIsHighLoad = isHighLoad
        lastToolTip = toolTip
        lastMenu = menu
    }

    public func hide() {
        guard isVisible else { return }
        isVisible = false
        hideCount += 1
        lastTitle = nil
        lastSymbolName = nil
        lastIsHighLoad = false
        lastToolTip = nil
        lastMenu = nil
    }
}

/// Drives the opt-in Menu Bar Mini System Monitor.
/// When disabled (the default), zero timers are scheduled and zero status bar items exist.
@MainActor
public final class MenuBarMonitorController: NSObject {
    public typealias SampleExecutor =
        @MainActor (
            @escaping @Sendable () -> MonitorSample,
            @escaping @MainActor @Sendable (MonitorSample) -> Void
        ) -> Void

    private let sampler: any SystemSampler
    private let presenter: any MenuBarMonitorStatusPresenting
    private let scheduler: Scheduler
    private let sampleExecutor: SampleExecutor

    public private(set) var model: MenuBarMonitorModel
    public private(set) var sampleCount = 0

    private var sessionID: UInt64 = 0
    private var isSampling = false
    private var previousSample: MonitorSample?
    private var nextTick: (any ScheduledWork)?

    /// Invoked whenever enabled state, display mode, or the latest snapshot changes.
    public var onStateChange: (@MainActor (MenuBarMonitorModel) -> Void)?
    /// Invoked when the user clicks "Open System Monitor" in the dropdown menu.
    public var onOpenSystemMonitor: (@MainActor () -> Void)?

    public var isEnabled: Bool { model.isEnabled }
    public var mode: MenuBarMonitorMode { model.mode }
    public var hasScheduledTick: Bool { nextTick != nil }

    public init(
        model: MenuBarMonitorModel = MenuBarMonitorModel(),
        sampler: any SystemSampler = MacSystemSampler(),
        presenter: any MenuBarMonitorStatusPresenting,
        scheduler: Scheduler = MainScheduler(),
        sampleExecutor: SampleExecutor? = nil
    ) {
        self.model = model
        self.sampler = sampler
        self.presenter = presenter
        self.scheduler = scheduler
        self.sampleExecutor = sampleExecutor ?? Self.makeDefaultSampleExecutor()
        super.init()
    }

    private static func makeDefaultSampleExecutor() -> SampleExecutor {
        let queue = DispatchQueue(label: "flash.menubar.monitor", qos: .utility)
        return { work, deliver in
            queue.async {
                let sample = work()
                Task { @MainActor in
                    deliver(sample)
                }
            }
        }
    }

    /// Enables live sampling every 2 seconds and shows the transient status bar item.
    public func enable() {
        guard !model.isEnabled else { return }
        sessionID &+= 1
        let activeSession = sessionID
        previousSample = nil
        isSampling = false
        nextTick?.cancel()
        nextTick = nil
        model.enable()
        runTick(session: activeSession)
        if model.isEnabled, !presenter.isVisible {
            render()
        }
        onStateChange?(model)
    }

    /// Stops sampling immediately, cancels any pending tick, and removes the status bar item.
    public func disable() {
        let wasEnabled = model.isEnabled
        sessionID &+= 1
        isSampling = false
        nextTick?.cancel()
        nextTick = nil
        previousSample = nil
        model.disable()
        presenter.hide()
        if wasEnabled {
            onStateChange?(model)
        }
    }

    /// Toggles the Menu Bar Mini System Monitor on or off.
    public func toggle() {
        if model.isEnabled {
            disable()
        } else {
            enable()
        }
    }

    /// Switches the compact menu bar formatting mode and refreshes the status item immediately if visible.
    public func setMode(_ mode: MenuBarMonitorMode) {
        guard model.mode != mode else { return }
        model.setMode(mode)
        if model.isEnabled {
            render()
        }
        onStateChange?(model)
    }

    /// Stops all timers, hides the status item, and clears callbacks during app shutdown.
    public func shutdown() {
        disable()
        onStateChange = nil
        onOpenSystemMonitor = nil
    }

    /// Builds the compact dropdown menu showing live CPU, memory, network metrics, mode selector, and controls.
    public func buildMenu() -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false

        for line in [model.cpuMenuLine, model.memoryMenuLine, model.networkMenuLine] {
            let item = NSMenuItem(title: line, action: nil, keyEquivalent: "")
            item.isEnabled = false
            menu.addItem(item)
        }

        menu.addItem(.separator())

        let openItem = NSMenuItem(
            title: "Open System Monitor",
            action: #selector(handleOpenSystemMonitor(_:)),
            keyEquivalent: ""
        )
        openItem.target = self
        menu.addItem(openItem)

        let modeMenu = NSMenu()
        modeMenu.autoenablesItems = false
        for candidate in MenuBarMonitorMode.allCases {
            let modeItem = NSMenuItem(
                title: candidate.title,
                action: #selector(handleSelectMode(_:)),
                keyEquivalent: ""
            )
            modeItem.target = self
            modeItem.representedObject = candidate.rawValue
            modeItem.state = candidate == model.mode ? .on : .off
            modeMenu.addItem(modeItem)
        }
        let modeRoot = NSMenuItem(title: "Mode", action: nil, keyEquivalent: "")
        modeRoot.submenu = modeMenu
        menu.addItem(modeRoot)

        menu.addItem(.separator())

        let hideItem = NSMenuItem(
            title: "Hide Menu Bar Monitor",
            action: #selector(handleHideMonitor(_:)),
            keyEquivalent: ""
        )
        hideItem.target = self
        menu.addItem(hideItem)

        return menu
    }

    // MARK: Sampling

    private func runTick(session: UInt64) {
        guard model.isEnabled, session == sessionID, !isSampling else { return }
        isSampling = true
        nextTick = nil
        let sampler = self.sampler
        sampleExecutor(
            { sampler.sample(includeSlow: false) },
            { [weak self] sample in
                self?.finishTick(session: session, sample: sample)
            }
        )
    }

    private func finishTick(session: UInt64, sample: MonitorSample) {
        isSampling = false
        guard model.isEnabled, session == sessionID else { return }
        sampleCount += 1
        let snapshot = MenuBarMonitorSnapshot.from(previous: previousSample, current: sample)
        previousSample = sample
        model.update(snapshot: snapshot)
        render()
        onStateChange?(model)
        nextTick = scheduler.schedule(
            after: MenuBarMonitorMetrics.sampleInterval,
            tolerance: MenuBarMonitorMetrics.sampleTolerance
        ) { [weak self] in
            self?.runTick(session: session)
        }
    }

    private func render() {
        presenter.show(
            title: model.barTitle,
            symbolName: model.symbolName,
            isHighLoad: model.isHighLoad,
            toolTip: model.toolTip,
            menu: buildMenu()
        )
    }

    // MARK: Menu Actions

    @objc private func handleOpenSystemMonitor(_ sender: NSMenuItem) {
        onOpenSystemMonitor?()
    }

    @objc private func handleSelectMode(_ sender: NSMenuItem) {
        guard let raw = sender.representedObject as? String,
            let selected = MenuBarMonitorMode(rawValue: raw)
        else { return }
        setMode(selected)
    }

    @objc private func handleHideMonitor(_ sender: NSMenuItem) {
        disable()
    }
}
