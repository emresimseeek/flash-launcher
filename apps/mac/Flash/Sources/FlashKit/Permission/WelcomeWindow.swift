import AppKit
import Observation
import SwiftUI

/// The one read the welcome window's clipboard row makes on the user's press, to let macOS show its
/// "Paste from Other Apps" alert while the user is looking. A fake in the tests.
@MainActor
public protocol WelcomeClipboard: AnyObject {
    var changeCount: Int { get }
    var accessBehavior: Int { get }
    var hasItems: Bool { get }
    /// Reads the first item's first type and drops the bytes at once; true when anything was read.
    func readOnce() -> Bool
}

extension SystemPasteboard: WelcomeClipboard {
    public var hasItems: Bool { !(general.pasteboardItems ?? []).isEmpty }

    public func readOnce() -> Bool {
        guard let item = general.pasteboardItems?.first, let type = item.types.first else { return false }
        // The bytes go out of scope here: never kept, hashed or logged.
        return item.data(forType: type) != nil
    }
}

/// The 4-step first-launch onboarding wizard: Welcome -> Hotkey -> Optional Permissions -> Press Your Hotkey.
@MainActor
@Observable
public final class WelcomeModel {
    public enum Step: Int, CaseIterable, Sendable {
        case welcome = 0
        case hotkey = 1
        case permissions = 2
        case ready = 3
    }

    public enum HotkeyChoice: Equatable, Sendable {
        case optionSpace
        case commandSpace
        case custom(combo: String, modifierGlyph: String, keyLabel: String)

        public var comboString: String {
            switch self {
            case .optionSpace: "alt+Space"
            case .commandSpace: "cmd+Space"
            case .custom(let combo, _, _): combo
            }
        }

        public var modifierGlyph: String {
            switch self {
            case .optionSpace: "\u{2325}"
            case .commandSpace: "\u{2318}"
            case .custom(_, let mod, _): mod
            }
        }

        public var keyLabel: String {
            switch self {
            case .optionSpace, .commandSpace: "Space"
            case .custom(_, _, let key): key
            }
        }

        public var displayInline: String {
            "\(modifierGlyph) \(keyLabel)"
        }
    }

    public static let storeKey = "welcomeDone"
    public static let resumeStepKey = "welcomeResumeStep"
    public static let title = "Welcome to Flash"
    public static let intro =
        "Flash asks for a few permissions so it can expand snippets, paste, keep clipboard history and find your files. You can skip any of them and turn it on later."
    public static let appActionsText =
        "Some commands control another app, such as Empty Trash in Finder. macOS asks once per app the first time you use one. Settings > App Actions shows what Flash may control."
    public static let typingText =
        "Lets Flash expand snippets and paste into other apps. Flash never stores what you type."
    public static let clipboardText =
        "Lets Flash remember what you copy. Passwords and copies from Passwords and Keychain Access are never kept."
    public static let copyFirst = "Copy any text in another app, then press Allow again"

    public var noAlert: String {
        "macOS did not ask: clipboard history works now. If macOS asks later, you can allow Flash in Privacy & Security \u{2192} \(prompts.panes.pasteboardName)."
    }

    public var fallback: String {
        "Open System Settings \u{2192} Privacy & Security \u{2192} \(prompts.panes.pasteboardName), set Flash to Allow, then quit and reopen Flash"
    }

    public static let filesShownKey = "welcomeFilesShown"
    public static let filesText =
        "Lets Flash find files in Desktop, Documents and Downloads. Flash keeps only file and folder names."
    public static let filesWaiting = "Waiting for Full Disk Access\u{2026}"
    public static let filesSkipped =
        "Skipped: protected folders are not searched. You can allow it later in Settings > Files."

    /// The Full Disk Access row.
    public enum FilesRow: Equatable, Sendable {
        case ask, waiting, allowed, skipped
    }

    public enum ClipboardRow: Equatable, Sendable {
        case ask
        case allowed
        case copyFirst
        case noAlert
        case fallback
        case skipped
    }

    public enum PermissionKind: Equatable, Sendable {
        case typing
        case clipboard
        case files
    }

    public struct PermissionGuidance: Equatable, Sendable {
        public let kind: PermissionKind
        public let message: String
        public let primaryLabel: String?
        public let secondaryLabel: String?
    }

    @ObservationIgnored public let prompts: PermissionPrompts
    @ObservationIgnored private let clipboard: WelcomeClipboard
    @ObservationIgnored private let privacy: PasteboardPrivacy
    @ObservationIgnored private let ownWrites: OwnPasteboardWrites?
    @ObservationIgnored private let probe: TimingProbe?

    public var step: Step = .welcome
    public var hotkeyChoice: HotkeyChoice = .optionSpace
    public var isRecordingHotkey = false
    public var isTypingAllowed: Bool
    public var isTypingWaiting = false
    public var isTypingSkipped = false
    public var clipboardRow: ClipboardRow
    public var filesRow: FilesRow = .ask
    /// Most recently interacted permission that still needs user action, driving the inline tip.
    public var focusedPermission: PermissionKind?
    /// The steps under the files row, from the pane names of this macOS.
    public var filesSteps = ""
    /// Whether Full Disk Access is on now (the probe; nil when file search is off).
    @ObservationIgnored public var filesAccess: (@MainActor () -> Bool?)?
    @ObservationIgnored public var openFilesPane: (@MainActor () -> Void)?
    /// The files row was answered (allowed, skipped, or the window closed).
    @ObservationIgnored public var onFilesAnswered: (@MainActor () -> Void)?
    @ObservationIgnored public var onSelectHotkey: (@MainActor (String) -> Void)?
    @ObservationIgnored public var onStepChanged: (@MainActor (Step) -> Void)?
    @ObservationIgnored public var onDone: (@MainActor () -> Void)?
    @ObservationIgnored public var onOpenLauncher: (@MainActor () -> Void)?
    @ObservationIgnored public var onQuit: (@MainActor () -> Void)?
    @ObservationIgnored public var onRelaunch: (@MainActor () -> Void)?

    public init(
        prompts: PermissionPrompts, clipboard: WelcomeClipboard, privacy: PasteboardPrivacy,
        ownWrites: OwnPasteboardWrites?, probe: TimingProbe?
    ) {
        self.prompts = prompts
        self.clipboard = clipboard
        self.privacy = privacy
        self.ownWrites = ownWrites
        self.probe = probe
        isTypingAllowed = prompts.isGranted
        clipboardRow = clipboard.accessBehavior == PasteboardBehavior.alwaysAllow ? .allowed : .ask
    }

    public func syncInitialHotkey(_ raw: String) {
        let lower = raw.lowercased()
        if lower == "cmd+space" || lower == "command+space" {
            hotkeyChoice = .commandSpace
        } else if lower.isEmpty || lower == "alt+space" || lower == "option+space" {
            hotkeyChoice = .optionSpace
        } else if let parsed = try? Combo(parsing: raw) {
            let parts = parsed.display.split(separator: "+").map(String.init)
            if let key = parts.last, parts.count >= 2 {
                let mods = parts.dropLast().map { mod -> String in
                    switch mod {
                    case "Control": "\u{2303}"
                    case "Option": "\u{2325}"
                    case "Shift": "\u{21E7}"
                    case "Command": "\u{2318}"
                    default: mod
                    }
                }.joined()
                hotkeyChoice = .custom(combo: parsed.text, modifierGlyph: mods, keyLabel: key)
            }
        }
    }

    public func selectHotkey(_ choice: HotkeyChoice) {
        isRecordingHotkey = false
        hotkeyChoice = choice
        onSelectHotkey?(choice.comboString)
    }

    public func restoreStep(_ target: Step) {
        step = target
    }

    public func goNext() {
        isRecordingHotkey = false
        switch step {
        case .welcome:
            step = .hotkey
            onStepChanged?(step)
        case .hotkey:
            step = .permissions
            onStepChanged?(step)
        case .permissions:
            step = .ready
            onStepChanged?(step)
        case .ready:
            if let onOpenLauncher {
                onOpenLauncher()
            } else {
                done()
            }
        }
    }

    public func goBack() {
        if isRecordingHotkey {
            isRecordingHotkey = false
            return
        }
        switch step {
        case .welcome: break
        case .hotkey:
            step = .welcome
            onStepChanged?(step)
        case .permissions:
            step = .hotkey
            onStepChanged?(step)
        case .ready:
            step = .permissions
            onStepChanged?(step)
        }
    }

    public func skipPermissions() {
        if !isTypingAllowed {
            isTypingWaiting = false
            isTypingSkipped = true
        }
        if clipboardRow == .ask || clipboardRow == .copyFirst || clipboardRow == .fallback {
            clipboardRow = .skipped
        }
        if filesRow == .ask || filesRow == .waiting { skipFiles() }
        focusedPermission = nil
        step = .ready
        onStepChanged?(step)
    }

    @discardableResult
    public func allowTyping() -> PermissionPress {
        let pressed = prompts.press()
        if pressed == .nothing {
            isTypingAllowed = true
            isTypingWaiting = false
            isTypingSkipped = false
            if focusedPermission == .typing { focusedPermission = nil }
        } else {
            isTypingWaiting = true
            isTypingSkipped = false
            focusedPermission = .typing
        }
        return pressed
    }

    /// Opens the Accessibility pane directly (used from the waiting pill and inline guidance).
    public func openAccessibilityPane() {
        prompts.openAccessibilityPane()
        if !prompts.isGranted {
            isTypingWaiting = true
            isTypingSkipped = false
            focusedPermission = .typing
        }
    }

    /// Opens the Pasteboard pane directly when clipboard permission needs manual Allow.
    public func openClipboardPane() {
        prompts.openPasteboardPane()
        focusedPermission = .clipboard
    }

    /// Relaunches Flash when macOS requires a restart for a TCC permission change.
    public func relaunchOrQuit() {
        if let onRelaunch {
            onRelaunch()
        } else {
            onQuit?()
        }
    }

    /// True when clipboard history is permitted without further setup.
    public var isClipboardAllowed: Bool {
        clipboardRow == .allowed || clipboardRow == .noAlert
    }

    /// Number of optional permissions currently granted (0...3).
    public var grantedPermissionCount: Int {
        (isTypingAllowed ? 1 : 0) + (isClipboardAllowed ? 1 : 0) + (filesRow == .allowed ? 1 : 0)
    }

    /// Inline actionable guidance for the currently waiting or blocked permission card.
    public var activeGuidance: PermissionGuidance? {
        let ordered: [PermissionKind] =
            if let focused = focusedPermission {
                [focused] + [PermissionKind.typing, .clipboard, .files].filter { $0 != focused }
            } else {
                [.typing, .clipboard, .files]
            }
        for kind in ordered {
            switch kind {
            case .typing where isTypingWaiting && !isTypingAllowed:
                return PermissionGuidance(
                    kind: .typing,
                    message:
                        "Turn on Flash in Privacy & Security \u{2192} \(prompts.panes.accessibilityName). Already on? Switch it off and back on.",
                    primaryLabel: "Open Settings",
                    secondaryLabel: "Check Again")
            case .clipboard where clipboardRow == .copyFirst:
                return PermissionGuidance(
                    kind: .clipboard,
                    message: Self.copyFirst,
                    primaryLabel: "Try Again",
                    secondaryLabel: nil)
            case .clipboard where clipboardRow == .fallback:
                return PermissionGuidance(
                    kind: .clipboard,
                    message:
                        "Set Flash to Allow in Privacy & Security \u{2192} \(prompts.panes.pasteboardName), then reopen Flash.",
                    primaryLabel: "Open Settings",
                    secondaryLabel: "Quit & Reopen")
            case .files where filesRow == .waiting:
                return PermissionGuidance(
                    kind: .files,
                    message:
                        "Enable Flash in Privacy & Security \u{2192} Full Disk Access. If macOS asks to reopen, you\u{2019}ll return here.",
                    primaryLabel: "Open Settings",
                    secondaryLabel: "Check Again")
            default:
                continue
            }
        }
        return nil
    }

    /// Runs the primary action button on the active inline guidance bar.
    public func triggerGuidancePrimary() {
        guard let guidance = activeGuidance else { return }
        switch guidance.kind {
        case .typing:
            openAccessibilityPane()
        case .clipboard:
            if clipboardRow == .copyFirst {
                allowClipboard()
            } else {
                openClipboardPane()
            }
        case .files:
            allowFiles()
        }
    }

    /// Runs the secondary action button on the active inline guidance bar.
    public func triggerGuidanceSecondary() {
        guard let guidance = activeGuidance else { return }
        switch guidance.kind {
        case .clipboard where clipboardRow == .fallback:
            relaunchOrQuit()
        default:
            refresh()
        }
    }

    /// The poll's check: flips the rows once their checks pass.
    public func refresh() {
        let typing = prompts.isGranted
        isTypingAllowed = typing
        if typing {
            isTypingWaiting = false
            isTypingSkipped = false
            if focusedPermission == .typing { focusedPermission = nil }
        }
        if clipboard.accessBehavior == PasteboardBehavior.alwaysAllow {
            clipboardRow = .allowed
            if focusedPermission == .clipboard { focusedPermission = nil }
        }
        if filesAccess?() == true, filesRow != .allowed {
            filesRow = .allowed
            if focusedPermission == .files { focusedPermission = nil }
            onFilesAnswered?()
        }
    }

    /// The row's question is open: the first scan waits for it.
    public var isFilesUnanswered: Bool { filesRow == .ask || filesRow == .waiting }

    /// "Allow…": the pane opens and the row waits.
    public func allowFiles() {
        openFilesPane?()
        filesRow = .waiting
        focusedPermission = .files
    }

    public func skipFiles() {
        filesRow = .skipped
        if focusedPermission == .files { focusedPermission = nil }
        onFilesAnswered?()
    }

    /// Exactly one content read, on main, with the behaviour read before and after it.
    public func allowClipboard() {
        guard clipboard.hasItems, ownWrites?.isOwnWrite(clipboard.changeCount) != true else {
            clipboardRow = .copyFirst
            focusedPermission = .clipboard
            return
        }
        let before = clipboard.accessBehavior
        _ = clipboard.readOnce()
        let after = clipboard.accessBehavior
        probe?.write("welcome clipboard before=\(before) after=\(after)")
        privacy.observe(after)
        if after == PasteboardBehavior.alwaysAllow {
            clipboardRow = .allowed
            if focusedPermission == .clipboard { focusedPermission = nil }
        } else if before == PasteboardBehavior.default, after == PasteboardBehavior.default {
            privacy.proveSilentRead()
            clipboardRow = .noAlert
            if focusedPermission == .clipboard { focusedPermission = nil }
        } else {
            clipboardRow = .fallback
            focusedPermission = .clipboard
        }
    }

    public func skipClipboard() { clipboardRow = .skipped }
    public func done() { onDone?() }
}

/// Borderless 820x540 smoked-obsidian 4-step Onboarding window matching Stitch.
struct WelcomeView: View {
    @Bindable var model: WelcomeModel
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var closeHovered = false

    private var isDark: Bool { true }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: OnboardingMetrics.windowCornerRadius, style: .continuous)
        ZStack {
            shape.fill(FlashStyle.onboardingWindowFill(dark: isDark))

            stepAura

            VStack(spacing: 0) {
                stepTopSpacer
                stepContent
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .animation(
                        reduceMotion ? nil : .easeOut(duration: OnboardingMetrics.stepTransitionSeconds),
                        value: model.step)
                OnboardingFooter(model: model, isDark: isDark)
            }
            .padding(.horizontal, OnboardingMetrics.padH)
            .padding(.vertical, OnboardingMetrics.padV)

            VStack {
                HStack {
                    Spacer()
                    Button {
                        model.done()
                    } label: {
                        Image(systemName: "xmark")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(closeHovered ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                            .frame(
                                width: OnboardingMetrics.closeButtonSize,
                                height: OnboardingMetrics.closeButtonSize
                            )
                            .background(
                                Circle()
                                    .fill(FlashStyle.onboardingCloseFill(dark: isDark, hovered: closeHovered))
                            )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .onHover { closeHovered = $0 }
                    .accessibilityLabel("Close")
                    .accessibilityIdentifier("flash.welcome.close")
                }
                Spacer()
            }
            .padding(OnboardingMetrics.closeButtonInset)

            shape
                .strokeBorder(FlashStyle.onboardingWindowBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                .allowsHitTesting(false)

            shape
                .inset(by: PageMetrics.dividerWidth)
                .strokeBorder(
                    FlashStyle.onboardingWindowInnerHighlight(dark: isDark), lineWidth: PageMetrics.dividerWidth
                )
                .allowsHitTesting(false)

            OnboardingBeamBorder(
                cornerRadius: OnboardingMetrics.windowCornerRadius,
                duration: OnboardingMetrics.windowBeamDuration,
                isDark: isDark,
                intense: false
            )
            .allowsHitTesting(false)
        }
        .frame(width: OnboardingMetrics.width, height: OnboardingMetrics.height)
        .clipShape(shape)
        .foregroundStyle(FlashStyle.textPrimary)
        .preferredColorScheme(.dark)
    }

    @ViewBuilder private var stepTopSpacer: some View {
        let height =
            model.step == .permissions ? OnboardingMetrics.permTopSpacer : OnboardingMetrics.topSpacer
        FlashStyle.clear.frame(height: height)
    }

    @ViewBuilder private var stepAura: some View {
        switch model.step {
        case .welcome:
            OnboardingBreathingAura(
                stops: FlashStyle.onboardingStep1Aura(dark: isDark),
                width: OnboardingMetrics.heroAuraWidth,
                height: OnboardingMetrics.heroAuraHeight,
                blur: OnboardingMetrics.heroAuraBlur,
                duration: OnboardingMetrics.breatheDuration,
                reduceMotion: reduceMotion)
        case .hotkey:
            VStack {
                Ellipse()
                    .fill(
                        RadialGradient(
                            stops: FlashStyle.onboardingStep2Aura(dark: isDark),
                            center: .center,
                            startRadius: 0,
                            endRadius: OnboardingMetrics.hotkeyAuraWidth / 2)
                    )
                    .frame(width: OnboardingMetrics.hotkeyAuraWidth, height: OnboardingMetrics.hotkeyAuraHeight)
                    .blur(radius: OnboardingMetrics.heroAuraBlur)
                    .offset(y: OnboardingMetrics.hotkeyAuraOffsetY)
                Spacer()
            }
            .allowsHitTesting(false)
        case .permissions:
            Ellipse()
                .fill(
                    RadialGradient(
                        stops: FlashStyle.onboardingStep3Aura(dark: isDark),
                        center: .center,
                        startRadius: 0,
                        endRadius: OnboardingMetrics.permAuraWidth / 2)
                )
                .frame(width: OnboardingMetrics.permAuraWidth, height: OnboardingMetrics.permAuraHeight)
                .blur(radius: OnboardingMetrics.heroAuraBlur)
                .allowsHitTesting(false)
        case .ready:
            EmptyView()
        }
    }

    @ViewBuilder private var stepContent: some View {
        switch model.step {
        case .welcome:
            WelcomeHeroStep(isDark: isDark, reduceMotion: reduceMotion)
        case .hotkey:
            WelcomeHotkeyStep(model: model, isDark: isDark)
        case .permissions:
            WelcomePermissionsStep(model: model, isDark: isDark)
        case .ready:
            WelcomeReadyStep(model: model, isDark: isDark, reduceMotion: reduceMotion)
        }
    }
}

/// Step 1: Welcome: centered 104x104 breathing app icon, 28pt hero headline, and calm subtitle.
private struct WelcomeHeroStep: View {
    let isDark: Bool
    let reduceMotion: Bool
    @State private var expanded = false

    private var heroIcon: NSImage? {
        AppBrandIcon.image()
    }

    var body: some View {
        VStack(spacing: 0) {
            if let icon = heroIcon {
                Image(nsImage: icon)
                    .resizable()
                    .scaledToFit()
                    .frame(width: OnboardingMetrics.heroIconSize, height: OnboardingMetrics.heroIconSize)
                    .scaleEffect(expanded ? OnboardingMetrics.iconBreatheMax : OnboardingMetrics.scaleRest)
                    .shadow(
                        color: FlashStyle.onboardingHeroDropShadow(dark: isDark),
                        radius: OnboardingMetrics.heroIconShadowRadius,
                        y: OnboardingMetrics.heroIconShadowY
                    )
                    .padding(.bottom, OnboardingMetrics.heroIconBottom)
            }

            Text(WelcomeModel.title)
                .font(FlashTextStyle.onboardingHero)
                .tracking(OnboardingMetrics.heroTitleTracking)
                .foregroundStyle(FlashStyle.textPrimary)
                .accessibilityAddTraits(.isHeader)
                .padding(.bottom, OnboardingMetrics.heroTitleBottom)

            Text("Launch apps, search files, and act faster, without leaving your keyboard.")
                .font(FlashTextStyle.onboardingBody)
                .foregroundStyle(FlashStyle.textSecondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: OnboardingMetrics.heroSubtitleMaxWidth)
        }
        .onAppear {
            guard !reduceMotion else { return }
            withAnimation(.easeInOut(duration: OnboardingMetrics.breatheDuration / 2).repeatForever(autoreverses: true))
            {
                expanded = true
            }
        }
    }
}

/// Step 4: Press Your Hotkey: oversized beam-framed keycaps over breathing sapphire aura.
private struct WelcomeReadyStep: View {
    @Bindable var model: WelcomeModel
    let isDark: Bool
    let reduceMotion: Bool

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                OnboardingBreathingAura(
                    stops: FlashStyle.onboardingStep4Aura(dark: isDark),
                    width: OnboardingMetrics.readyAuraWidth,
                    height: OnboardingMetrics.readyAuraHeight,
                    blur: OnboardingMetrics.readyAuraBlur,
                    duration: OnboardingMetrics.readyAuraDuration,
                    reduceMotion: reduceMotion)

                HStack(spacing: OnboardingMetrics.readyKeyGap) {
                    OnboardingTactileKeycap(
                        label: model.hotkeyChoice.modifierGlyph,
                        isSymbol: true,
                        height: OnboardingMetrics.readyKeyHeight,
                        minWidth: OnboardingMetrics.readyModMinWidth,
                        padH: OnboardingMetrics.hotkeyKeyPadH,
                        isDark: isDark,
                        prominent: true,
                        withBeam: true)

                    OnboardingTactileKeycap(
                        label: model.hotkeyChoice.keyLabel,
                        isSymbol: false,
                        height: OnboardingMetrics.readyKeyHeight,
                        minWidth: OnboardingMetrics.readySpaceMinWidth,
                        padH: OnboardingMetrics.readySpacePadH,
                        isDark: isDark,
                        prominent: true,
                        withBeam: true)
                }
            }
            .padding(.bottom, OnboardingMetrics.readyKeyBottom)

            Text("Press \(model.hotkeyChoice.displayInline) to open Flash")
                .font(FlashTextStyle.onboardingTitle)
                .tracking(OnboardingMetrics.titleTracking)
                .foregroundStyle(FlashStyle.textPrimary)
                .accessibilityAddTraits(.isHeader)
                .padding(.bottom, OnboardingMetrics.readyTitleBottom)

            Text("Flash lives quietly in your menu bar whenever you need it.")
                .font(FlashTextStyle.onboardingBody)
                .foregroundStyle(FlashStyle.textSecondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: OnboardingMetrics.readySubtitleMaxWidth)
        }
    }
}

/// Consistent bottom chrome: 4 minimal monochrome step dots on the left, frosted CTA capsule on the right.
private struct OnboardingFooter: View {
    @Bindable var model: WelcomeModel
    let isDark: Bool

    private var primaryTitle: String {
        switch model.step {
        case .welcome: "Get Started"
        case .hotkey, .permissions: "Continue"
        case .ready: "Open Flash"
        }
    }

    var body: some View {
        HStack(alignment: .center) {
            HStack(spacing: OnboardingMetrics.dotGap) {
                ForEach(WelcomeModel.Step.allCases, id: \.rawValue) { item in
                    Circle()
                        .fill(
                            item == model.step
                                ? FlashStyle.textPrimary
                                : FlashStyle.onboardingInactiveDot(dark: isDark)
                        )
                        .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
                }
            }
            .padding(.leading, OnboardingMetrics.tinyGap)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Step \(model.step.rawValue + 1) of \(WelcomeModel.Step.allCases.count)")

            Spacer()

            HStack(spacing: OnboardingMetrics.tinyGap) {
                if model.step != .welcome {
                    Button {
                        model.goBack()
                    } label: {
                        HStack(spacing: OnboardingMetrics.capsuleSecondaryGap) {
                            Text("Back")
                                .font(FlashTextStyle.onboardingLabel)
                                .foregroundStyle(FlashStyle.textSecondary)
                            Text("Esc")
                                .font(FlashTextStyle.keycap)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .padding(.horizontal, OnboardingMetrics.capsuleKeycapPadH)
                                .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
                                .background(
                                    RoundedRectangle(cornerRadius: OnboardingMetrics.capsuleKeycapRadius)
                                        .fill(FlashStyle.onboardingSecondaryKeycapFill(dark: isDark))
                                )
                        }
                        .padding(.horizontal, OnboardingMetrics.capsuleSecondaryPadH)
                        .padding(.vertical, OnboardingMetrics.capsuleButtonPadV)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .keyboardShortcut(.cancelAction)
                    .accessibilityIdentifier("flash.welcome.back")

                    Rectangle()
                        .fill(FlashStyle.onboardingDivider(dark: isDark))
                        .frame(width: PageMetrics.dividerWidth, height: OnboardingMetrics.capsuleDividerHeight)
                }

                Button {
                    model.goNext()
                } label: {
                    HStack(spacing: OnboardingMetrics.capsuleButtonGap) {
                        Text(primaryTitle)
                            .font(FlashTextStyle.onboardingLabel)
                        Text("\u{21B5}")
                            .font(FlashTextStyle.keycap)
                            .padding(.horizontal, OnboardingMetrics.capsuleKeycapPadH)
                            .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
                            .background(
                                RoundedRectangle(cornerRadius: OnboardingMetrics.capsuleKeycapRadius)
                                    .fill(FlashStyle.invertedKeycapFill)
                            )
                    }
                    .foregroundStyle(FlashStyle.bgWindow)
                    .padding(.horizontal, OnboardingMetrics.capsulePrimaryPadH)
                    .padding(.vertical, OnboardingMetrics.capsuleButtonPadV)
                    .background(Capsule().fill(FlashStyle.textPrimary))
                }
                .buttonStyle(StitchPlainButtonStyle())
                .keyboardShortcut(.defaultAction)
                .accessibilityIdentifier(model.step == .ready ? "flash.welcome.done" : "flash.welcome.next")
            }
            .padding(OnboardingMetrics.capsulePad)
            .background(
                Capsule()
                    .fill(FlashStyle.onboardingCapsuleFill(dark: isDark))
                    .overlay(
                        Capsule().strokeBorder(
                            FlashStyle.onboardingCapsuleBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
                    .shadow(
                        color: FlashStyle.onboardingCardShadow(dark: isDark),
                        radius: OnboardingMetrics.capsuleShadowRadius,
                        y: OnboardingMetrics.capsuleShadowY)
            )
        }
        .frame(height: OnboardingMetrics.footerHeight)
    }
}
