import AppKit
import Observation
import SwiftUI

/// What the "Open System Settings" press did.
public enum PermissionPress: Equatable, Sendable {
    /// The accessibility trust prompt (the listen check failed).
    case promptedListen
    /// The post-events prompt (only the post check failed).
    case promptedPost
    /// The Screen Recording access prompt.
    case promptedScreenRecording
    /// The prompt for the failing check was already used this launch: the pane opened instead.
    case openedPane
    /// Both checks pass already.
    case nothing
}

/// The prompts a launch has used, shared by the welcome window and the first-use sheet: each prompt
/// is shown at most once per launch, and a second press opens the pane instead. The prompt and the
/// pane never go together in one press: the trust prompt is asynchronous, so a pane opened with it
/// would race it.
@MainActor
public final class PermissionPrompts {
    public let access: PostEventAccess
    public let gate: PostEventGate
    public let screenAccess: any ScreenCaptureAccess
    public private(set) var hasPromptedListen = false
    public private(set) var hasPromptedScreenRecording = false
    private let openURL: @MainActor (URL) -> Void
    public var panes: PaneNames

    public init(
        access: PostEventAccess, gate: PostEventGate,
        screenAccess: any ScreenCaptureAccess = SystemScreenCaptureAccess(),
        panes: PaneNames = .current,
        openURL: @escaping @MainActor (URL) -> Void = { NSWorkspace.shared.open($0) }
    ) {
        self.access = access
        self.gate = gate
        self.screenAccess = screenAccess
        self.panes = panes
        self.openURL = openURL
    }

    public var isGranted: Bool { access.canListen && access.canPost }
    public var isScreenRecordingGranted: Bool { screenAccess.isGranted }

    /// Prompts for the failing check only; the pane when that prompt was already used this launch.
    public func press() -> PermissionPress {
        if !access.canListen {
            if !hasPromptedListen {
                hasPromptedListen = true
                access.requestListen()
                return .promptedListen
            }
        } else if !access.canPost {
            if gate.requestPostOnce() {
                return .promptedPost
            }
        } else {
            return .nothing
        }
        openURL(panes.accessibilityURL)
        return .openedPane
    }

    public func openAccessibilityPane() {
        openURL(panes.accessibilityURL)
    }

    public func openPasteboardPane() {
        openURL(panes.pasteboardURL)
    }

    public func openAutomationPane() {
        openURL(panes.automationURL)
    }

    /// Prompts for Screen Recording access once per launch; a later press opens its pane.
    public func pressScreenRecording() -> PermissionPress {
        if screenAccess.isGranted {
            return .nothing
        }
        if !hasPromptedScreenRecording {
            hasPromptedScreenRecording = true
            _ = screenAccess.request()
            return .promptedScreenRecording
        }
        openURL(panes.screenRecordingURL)
        return .openedPane
    }
}

/// The first-use permission sheet's state.
@MainActor
@Observable
public final class OnboardingModel {
    public static let title = "Allow Flash to type and paste for you"
    public static let neverStores = "macOS hides most password fields from every app; Flash never stores what you type."
    public static let onlyCompares = "Flash only compares the last few characters with your snippet keywords."
    public static let waiting = "Waiting for the switch in System Settings…"
    public static let quitLine = "then open Flash again"

    public var clipboardStep: String {
        "To paste long snippets without losing what you copied, and to keep clipboard history, set Flash to Allow in Privacy & Security → \(prompts.panes.pasteboardName). macOS asks you to quit and reopen Flash after that change."
    }

    public var screenRecordingStep: String {
        "To capture and read text across your screen, allow Flash in Privacy & Security → \(prompts.panes.screenRecordingName). macOS asks you to quit and reopen Flash after that change."
    }

    @ObservationIgnored public let prompts: PermissionPrompts
    public var isWaiting = false
    /// Shown only for a clipboard need under "Ask" or "Deny": an app in "Default" is not even listed
    /// in that pane.
    public var showsClipboardStep: Bool
    /// Shown when a capture command runs without Screen Recording permission.
    public var showsScreenRecordingStep: Bool
    @ObservationIgnored public var onClose: (@MainActor () -> Void)?
    @ObservationIgnored public var onQuit: (@MainActor () -> Void)?

    public init(
        prompts: PermissionPrompts,
        showsClipboardStep: Bool,
        showsScreenRecordingStep: Bool = false
    ) {
        self.prompts = prompts
        self.showsClipboardStep = showsClipboardStep
        self.showsScreenRecordingStep = showsScreenRecordingStep
    }

    /// True when the sheet is showing Screen Recording and Screen Recording is still missing, so the
    /// prompt copy and primary "Open System Settings" button target Screen Recording.
    public var usesScreenRecordingPrimary: Bool {
        showsScreenRecordingStep && !prompts.isScreenRecordingGranted
    }

    public var why: String {
        if usesScreenRecordingPrimary {
            return "Flash needs \(prompts.panes.screenRecordingName) to capture and read text from your screen."
        }
        return "Flash needs \(prompts.panes.accessibilityName) to expand snippets and paste into other apps."
    }

    @discardableResult
    public func openSystemSettings() -> PermissionPress {
        let pressed = usesScreenRecordingPrimary ? prompts.pressScreenRecording() : prompts.press()
        if pressed == .openedPane { isWaiting = true }
        return pressed
    }

    public func notNow() { onClose?() }
}

/// Borderless Stitch Permission Denied sheet (`460 x 250`) matching `Permission Denied Sheet` HTML.
struct OnboardingView: View {
    @Bindable var model: OnboardingModel

    var body: some View {
        StitchWindowShell(
            width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight, showSheen: false
        ) { isDark in
            VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
                HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
                    ZStack {
                        let iconBox = RoundedRectangle(
                            cornerRadius: OnboardingMetrics.permIconRadius, style: .continuous)
                        iconBox
                            .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                            .overlay(
                                iconBox.strokeBorder(
                                    FlashStyle.onboardingCapsuleBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth)
                            )
                        Image(systemName: "lock.fill")
                            .font(FlashTextStyle.onboardingPermGlyph)
                            .foregroundStyle(FlashStyle.textPrimary)
                    }
                    .frame(width: SettingsMetrics.sheetIconBox, height: SettingsMetrics.sheetIconBox)

                    VStack(alignment: .leading, spacing: OnboardingMetrics.smallGap) {
                        Text(OnboardingModel.title)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .accessibilityAddTraits(.isHeader)
                        Text(model.why)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                        Text(OnboardingModel.neverStores)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                        if model.isWaiting {
                            Text(OnboardingModel.waiting)
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .accessibilityIdentifier("flash.onboarding.waiting")
                        }
                    }
                }

                if model.showsClipboardStep {
                    StitchDivider(isDark: isDark, onboarding: true)
                    Text(model.clipboardStep)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                    ClipboardPaneButtons(
                        paneName: model.prompts.panes.pasteboardName,
                        onOpenPane: { model.prompts.openPasteboardPane() },
                        onQuit: { model.onQuit?() },
                        trailingNote: OnboardingModel.quitLine)
                }

                if model.showsScreenRecordingStep {
                    StitchDivider(isDark: isDark, onboarding: true)
                    Text(model.screenRecordingStep)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        StitchPillButton(title: "Quit Flash", isDark: isDark) { model.onQuit?() }
                        Text(OnboardingModel.quitLine)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }

                Spacer(minLength: 0)

                HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Not now", isDark: isDark, identifier: "flash.onboarding.notnow") {
                        // Defer sheet teardown past the current turn so AXPress returns `.success`
                        // before `endSheet` / `orderOut` deallocates the hosting window.
                        DispatchQueue.main.async { model.notNow() }
                    }
                    .keyboardShortcut(.cancelAction)

                    StitchInvertedButton(
                        title: "Open System Settings", keycap: nil, identifier: "flash.onboarding.open"
                    ) {
                        _ = model.openSystemSettings()
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
            .padding(SettingsMetrics.sheetPaddingCompact)
        }
        // A container, so its buttons keep their own identifiers instead of inheriting this one.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.onboarding")
    }
}

/// Shared "Open <Pasteboard Pane>" / "Quit Flash" button row used by the onboarding sheet and
/// welcome window.
struct ClipboardPaneButtons: View {
    let paneName: String
    let onOpenPane: () -> Void
    let onQuit: () -> Void
    var trailingNote: String? = nil

    var body: some View {
        HStack {
            Button("Open \(paneName)", action: onOpenPane)
            Button("Quit Flash", action: onQuit)
            if let trailingNote {
                Text(trailingNote).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
    }
}

/// Polls both checks once a second while a permission window is visible, and once more when Flash
/// becomes active; never while nothing is shown.
@MainActor
public final class GrantPoller {
    public static let interval: Duration = .seconds(1)
    public static let tolerance: Duration = .milliseconds(200)

    private let prompts: PermissionPrompts
    private let timers: RepeatingTimers
    public private(set) var requiresAccessibility: Bool
    public private(set) var requiresScreenRecording: Bool
    private var timer: (any ScheduledWork)?
    private var activeObserver: NSObjectProtocol?
    private let onGranted: @MainActor () -> Void

    public init(
        prompts: PermissionPrompts,
        timers: RepeatingTimers,
        requiresAccessibility: Bool = true,
        requiresScreenRecording: Bool = false,
        onGranted: @escaping @MainActor () -> Void
    ) {
        self.prompts = prompts
        self.timers = timers
        self.requiresAccessibility = requiresAccessibility
        self.requiresScreenRecording = requiresScreenRecording
        self.onGranted = onGranted
    }

    public var isPolling: Bool { timer != nil }

    /// Updates which grants must pass before the poller invokes `onGranted`.
    public func updateRequirements(accessibility: Bool, screenRecording: Bool) {
        requiresAccessibility = accessibility
        requiresScreenRecording = screenRecording
    }

    public func start() {
        guard timer == nil else { return }
        timer = timers.start(interval: Self.interval, tolerance: Self.tolerance) { [weak self] in self?.check() }
        activeObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in MainActor.assumeIsolated { self?.check() } }
    }

    public func stop() {
        timer?.cancel()
        timer = nil
        if let activeObserver {
            NotificationCenter.default.removeObserver(activeObserver)
        }
        activeObserver = nil
    }

    public func check() {
        let accGranted = !requiresAccessibility || prompts.isGranted
        let screenGranted = !requiresScreenRecording || prompts.isScreenRecordingGranted
        guard timer != nil, accGranted, screenGranted else { return }
        stop()
        onGranted()
    }
}

/// Continuously refreshes all Welcome permissions (Accessibility, Clipboard, Full Disk Access)
/// once a second and on every app activation until the welcome window closes. Unlike `GrantPoller`,
/// it never stops early when Accessibility passes so the remaining cards keep updating live.
@MainActor
public final class WelcomePermissionPoller {
    public static let interval: Duration = .seconds(1)
    public static let tolerance: Duration = .milliseconds(200)

    private let timers: RepeatingTimers
    private var timer: (any ScheduledWork)?
    private var activeObserver: NSObjectProtocol?
    private let onTick: @MainActor () -> Void

    public init(timers: RepeatingTimers, onTick: @escaping @MainActor () -> Void) {
        self.timers = timers
        self.onTick = onTick
    }

    public var isPolling: Bool { timer != nil }

    public func start() {
        guard timer == nil else { return }
        timer = timers.start(interval: Self.interval, tolerance: Self.tolerance) { [weak self] in
            self?.tick()
        }
        activeObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in MainActor.assumeIsolated { self?.tick() } }
    }

    public func stop() {
        timer?.cancel()
        timer = nil
        if let activeObserver {
            NotificationCenter.default.removeObserver(activeObserver)
        }
        activeObserver = nil
    }

    public func tick() {
        guard timer != nil else { return }
        onTick()
    }
}

/// Shows the first-use sheet: on the settings window when a snippet save asked, else in its own
/// small window (the panel has already hidden for the pick). Any close stops the poll.
@MainActor
public final class OnboardingPresenter {
    private let prompts: PermissionPrompts
    private let timers: RepeatingTimers
    private let makeWindow: @MainActor () -> HostedWindowController
    private(set) var standalone: HostedWindowController?
    private var sheet: NSWindow?
    private weak var sheetParent: NSWindow?
    public private(set) var model: OnboardingModel?
    private var poller: GrantPoller?
    private var requiresAccessibility = false
    private var requiresScreenRecording = false
    /// Both checks passed while the sheet was open.
    public var onGranted: (@MainActor () -> Void)?
    public var onQuit: (@MainActor () -> Void)?
    /// Puts a sheet on its parent; the tests keep it off screen.
    public var beginSheet: @MainActor (NSWindow, NSWindow) -> Void = { parent, sheet in
        parent.beginSheet(sheet, completionHandler: nil)
    }

    public init(
        prompts: PermissionPrompts, timers: RepeatingTimers,
        makeWindow: @escaping @MainActor () -> HostedWindowController
    ) {
        self.prompts = prompts
        self.timers = timers
        self.makeWindow = makeWindow
    }

    public var isVisible: Bool { model != nil }
    public var isPolling: Bool { poller?.isPolling == true }

    public func show(on parent: NSWindow?, clipboardStep: Bool, screenRecordingStep: Bool = false) {
        if screenRecordingStep {
            requiresScreenRecording = true
        } else {
            requiresAccessibility = true
        }
        if let model {
            model.showsClipboardStep = model.showsClipboardStep || clipboardStep
            model.showsScreenRecordingStep = model.showsScreenRecordingStep || screenRecordingStep
            syncPoller()
            if let standalone {
                standalone.show(OnboardingView(model: model), model: model)
            }
            return
        }
        let model = OnboardingModel(
            prompts: prompts,
            showsClipboardStep: clipboardStep,
            showsScreenRecordingStep: screenRecordingStep
        )
        model.onClose = { [weak self] in self?.close() }
        model.onQuit = { [weak self] in self?.onQuit?() }
        self.model = model
        syncPoller()
        if let parent {
            let window = NSWindow(
                contentRect: NSRect(
                    origin: .zero,
                    size: NSSize(width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight)),
                styleMask: [.titled], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentViewController = NSHostingController(rootView: OnboardingView(model: model))
            window.setAccessibilityIdentifier("flash.onboarding.sheet")
            sheet = window
            sheetParent = parent
            beginSheet(parent, window)
        } else {
            let host = makeWindow()
            host.onClose = { [weak self] in self?.closed() }
            standalone = host
            host.show(OnboardingView(model: model), model: model)
        }
    }

    public func close() {
        if let sheet, let parent = sheetParent {
            parent.endSheet(sheet)
        }
        sheet?.orderOut(nil)
        sheet = nil
        let host = standalone
        standalone = nil
        host?.close()
        closed()
    }

    private func syncPoller() {
        let needsPoll =
            (requiresAccessibility && !prompts.isGranted)
            || (requiresScreenRecording && !prompts.isScreenRecordingGranted)
        if poller == nil {
            poller = GrantPoller(
                prompts: prompts,
                timers: timers,
                requiresAccessibility: requiresAccessibility,
                requiresScreenRecording: requiresScreenRecording
            ) { [weak self] in
                self?.close()
                self?.onGranted?()
            }
        } else {
            poller?.updateRequirements(
                accessibility: requiresAccessibility,
                screenRecording: requiresScreenRecording
            )
        }
        if needsPoll {
            poller?.start()
        } else {
            poller?.stop()
        }
    }

    private func closed() {
        poller?.stop()
        poller = nil
        model = nil
        requiresAccessibility = false
        requiresScreenRecording = false
    }
}
