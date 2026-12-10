import AppKit
import Carbon.HIToolbox
import SwiftUI

/// Animated conic sapphire-white border beam matching `.window-beam`, `.card-beam`, and `.keycap-beam`.
struct OnboardingBeamBorder: View {
    let cornerRadius: CGFloat
    let duration: Double
    let isDark: Bool
    let intense: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var angle: Double = 0

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        shape
            .strokeBorder(
                AngularGradient(
                    stops: FlashStyle.onboardingBeamStops(dark: isDark, intense: intense),
                    center: .center,
                    angle: .degrees(angle)),
                lineWidth: OnboardingMetrics.beamLineWidth
            )
            .onAppear {
                guard !reduceMotion else { return }
                angle = 0
                withAnimation(.linear(duration: duration).repeatForever(autoreverses: false)) {
                    angle = 360
                }
            }
    }
}

/// Breathing Midnight Sapphire atmospheric ellipse behind hero icon and Step 4 keycaps.
struct OnboardingBreathingAura: View {
    let stops: [Gradient.Stop]
    let width: CGFloat
    let height: CGFloat
    let blur: CGFloat
    let duration: Double
    let reduceMotion: Bool
    @State private var peak = false

    var body: some View {
        Ellipse()
            .fill(RadialGradient(stops: stops, center: .center, startRadius: 0, endRadius: width / 2))
            .frame(width: width, height: height)
            .blur(radius: blur)
            .scaleEffect(peak ? OnboardingMetrics.breatheScaleMax : OnboardingMetrics.breatheScaleMin)
            .opacity(peak ? OnboardingMetrics.breatheOpacityMax : OnboardingMetrics.breatheOpacityMin)
            .allowsHitTesting(false)
            .onAppear {
                guard !reduceMotion else {
                    peak = true
                    return
                }
                withAnimation(.easeInOut(duration: duration / 2).repeatForever(autoreverses: true)) {
                    peak = true
                }
            }
    }
}

/// Tactile 3D physical keycap (`⌥`, `⌘`, `Space`) with bottom bevel shadow and optional conic beam.
struct OnboardingTactileKeycap: View {
    let label: String
    let isSymbol: Bool
    let height: CGFloat
    let minWidth: CGFloat
    let padH: CGFloat
    let isDark: Bool
    let prominent: Bool
    let withBeam: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: OnboardingMetrics.hotkeyKeyRadius, style: .continuous)
        Text(label)
            .font(isSymbol ? FlashTextStyle.onboardingKeycapSymbol : FlashTextStyle.onboardingKeycapWord)
            .foregroundStyle(FlashStyle.textPrimary)
            .padding(.horizontal, padH)
            .frame(minWidth: minWidth, minHeight: height, maxHeight: height)
            .background(
                shape
                    .fill(FlashStyle.onboardingKeycapFill(dark: isDark, prominent: prominent))
                    .shadow(
                        color: FlashStyle.onboardingKeycapBevelShadow(dark: isDark),
                        radius: 0,
                        y: OnboardingMetrics.bevelOffsetY
                    )
                    .shadow(
                        color: FlashStyle.onboardingCardShadow(dark: isDark),
                        radius: withBeam ? OnboardingMetrics.readyKeyShadowRadius : 0,
                        y: withBeam ? OnboardingMetrics.readyKeyShadowY : 0)
            )
            .overlay(
                shape.strokeBorder(
                    FlashStyle.onboardingKeycapBorder(dark: isDark, prominent: prominent),
                    lineWidth: PageMetrics.dividerWidth)
            )
            .overlay {
                if withBeam {
                    OnboardingBeamBorder(
                        cornerRadius: OnboardingMetrics.hotkeyKeyRadius,
                        duration: OnboardingMetrics.keycapBeamDuration,
                        isDark: isDark,
                        intense: true)
                }
            }
    }
}

/// Step 2: Set Your Hotkey: two selectable side-by-side glass cards (`⌥ Space` / `⌘ Space`) + custom recorder.
struct WelcomeHotkeyStep: View {
    @Bindable var model: WelcomeModel
    let isDark: Bool
    @State private var eventMonitor: Any?

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: OnboardingMetrics.titleSubGap) {
                Text("Choose your hotkey")
                    .font(FlashTextStyle.onboardingTitle)
                    .tracking(OnboardingMetrics.titleTracking)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .accessibilityAddTraits(.isHeader)

                Text("Open Flash from anywhere on your Mac.")
                    .font(FlashTextStyle.onboardingBody)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .padding(.bottom, OnboardingMetrics.hotkeyHeaderBottom)

            HStack(spacing: OnboardingMetrics.hotkeyCardGap) {
                HotkeyOptionCard(
                    modifierGlyph: "\u{2325}",
                    keyLabel: "Space",
                    title: "Option + Space",
                    badge: "Recommended",
                    caption: "Ready immediately, no conflict.",
                    selected: model.hotkeyChoice == .optionSpace,
                    isDark: isDark,
                    identifier: "flash.welcome.hotkey.option"
                ) {
                    model.selectHotkey(.optionSpace)
                }

                HotkeyOptionCard(
                    modifierGlyph: "\u{2318}",
                    keyLabel: "Space",
                    title: "Command + Space",
                    badge: nil,
                    caption: "Replaces macOS Spotlight.",
                    selected: model.hotkeyChoice == .commandSpace,
                    isDark: isDark,
                    identifier: "flash.welcome.hotkey.command"
                ) {
                    model.selectHotkey(.commandSpace)
                }
            }
            .padding(.bottom, OnboardingMetrics.hotkeyBelowCardsGap)

            Button {
                model.isRecordingHotkey.toggle()
            } label: {
                Text(customButtonTitle)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(model.isRecordingHotkey ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                    .padding(.horizontal, OnboardingMetrics.linkPadH)
                    .padding(.vertical, OnboardingMetrics.linkPadV)
                    .background(
                        Capsule()
                            .fill(
                                model.isRecordingHotkey
                                    ? FlashStyle.onboardingAllowPillFill(dark: isDark) : FlashStyle.clear)
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityIdentifier("flash.welcome.hotkey.custom")
        }
        .onChange(of: model.isRecordingHotkey) { _, recording in
            if recording {
                startMonitor()
            } else {
                stopMonitor()
            }
        }
        .onDisappear { stopMonitor() }
    }

    private var customButtonTitle: String {
        if model.isRecordingHotkey {
            return "Press your shortcut now (Esc to cancel)\u{2026}"
        }
        if case .custom(_, let mod, let key) = model.hotkeyChoice {
            return "Custom shortcut: \(mod) \(key)  \u{2022}  Change\u{2026}"
        }
        return "Record a custom shortcut\u{2026}"
    }

    private func startMonitor() {
        stopMonitor()
        eventMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [model] event in
            if event.keyCode == UInt16(kVK_Escape) {
                model.isRecordingHotkey = false
                return nil
            }
            let flags = event.modifierFlags.intersection([.command, .option, .control, .shift])
            guard !flags.isEmpty else { return event }
            guard let captured = Self.captureShortcut(event: event, flags: flags) else { return event }
            model.selectHotkey(captured)
            return nil
        }
    }

    private func stopMonitor() {
        if let monitor = eventMonitor {
            NSEvent.removeMonitor(monitor)
            eventMonitor = nil
        }
    }

    private static func captureShortcut(event: NSEvent, flags: NSEvent.ModifierFlags) -> WelcomeModel.HotkeyChoice? {
        var modParts: [String] = []
        var modGlyphs = ""
        if flags.contains(.control) {
            modParts.append("ctrl")
            modGlyphs += "\u{2303}"
        }
        if flags.contains(.option) {
            modParts.append("alt")
            modGlyphs += "\u{2325}"
        }
        if flags.contains(.shift) {
            modParts.append("shift")
            modGlyphs += "\u{21E7}"
        }
        if flags.contains(.command) {
            modParts.append("cmd")
            modGlyphs += "\u{2318}"
        }
        guard let code = KeyCodes.code(forKeyCode: UInt32(event.keyCode)) else { return nil }
        let comboText = (modParts + [code]).joined(separator: "+")
        guard let parsed = try? Combo(parsing: comboText), case .key = parsed.key else { return nil }
        let keyDisplay = parsed.display.split(separator: "+").last.map(String.init) ?? code
        return .custom(combo: parsed.text, modifierGlyph: modGlyphs, keyLabel: keyDisplay)
    }
}

private struct HotkeyOptionCard: View {
    let modifierGlyph: String
    let keyLabel: String
    let title: String
    let badge: String?
    let caption: String
    let selected: Bool
    let isDark: Bool
    let identifier: String
    let action: () -> Void

    var body: some View {
        let cardShape = RoundedRectangle(cornerRadius: OnboardingMetrics.hotkeyCardRadius, style: .continuous)
        let stageShape = RoundedRectangle(cornerRadius: OnboardingMetrics.hotkeyStageRadius, style: .continuous)
        Button(action: action) {
            VStack(alignment: .leading, spacing: OnboardingMetrics.hotkeyCardInnerGap) {
                HStack(spacing: OnboardingMetrics.hotkeyKeyGap) {
                    OnboardingTactileKeycap(
                        label: modifierGlyph,
                        isSymbol: true,
                        height: OnboardingMetrics.hotkeyKeyHeight,
                        minWidth: OnboardingMetrics.hotkeyModMinWidth,
                        padH: OnboardingMetrics.hotkeyKeyPadH,
                        isDark: isDark,
                        prominent: selected,
                        withBeam: false)
                    OnboardingTactileKeycap(
                        label: keyLabel,
                        isSymbol: false,
                        height: OnboardingMetrics.hotkeyKeyHeight,
                        minWidth: OnboardingMetrics.hotkeySpaceMinWidth,
                        padH: OnboardingMetrics.hotkeySpacePadH,
                        isDark: isDark,
                        prominent: selected,
                        withBeam: false)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, OnboardingMetrics.hotkeyStagePadV)
                .background(
                    stageShape
                        .fill(FlashStyle.onboardingStageFill(dark: isDark, selected: selected))
                        .overlay(
                            stageShape.strokeBorder(
                                FlashStyle.onboardingStageBorder(dark: isDark, selected: selected),
                                lineWidth: PageMetrics.dividerWidth)
                        )
                )

                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    HStack(spacing: OnboardingMetrics.titleSubGap) {
                        Text(title)
                            .font(FlashTextStyle.onboardingCardTitleLarge)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Spacer(minLength: 0)
                        if let badge {
                            Text(badge)
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .padding(.horizontal, OnboardingMetrics.badgePadH)
                                .padding(.vertical, OnboardingMetrics.badgePadV)
                                .background(Capsule().fill(FlashStyle.onboardingBadgeFill(dark: isDark)))
                        }
                    }
                    Text(caption)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .padding(.horizontal, OnboardingMetrics.tinyGap)
            }
            .padding(OnboardingMetrics.hotkeyCardPadding)
            .frame(width: OnboardingMetrics.hotkeyCardWidth, alignment: .leading)
            .background(
                cardShape
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: selected))
                    .shadow(
                        color: selected ? FlashStyle.onboardingCardShadow(dark: isDark) : FlashStyle.clear,
                        radius: OnboardingMetrics.hotkeyCardShadowRadius,
                        y: OnboardingMetrics.hotkeyCardShadowY)
            )
            .overlay(
                cardShape.strokeBorder(
                    FlashStyle.onboardingCardBorder(dark: isDark, selected: selected),
                    lineWidth: PageMetrics.dividerWidth)
            )
            .overlay {
                if selected {
                    OnboardingBeamBorder(
                        cornerRadius: OnboardingMetrics.hotkeyCardRadius,
                        duration: OnboardingMetrics.cardBeamDuration,
                        isDark: isDark,
                        intense: true)
                }
            }
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier(identifier)
    }
}

/// Step 3: Optional Permissions: 3 equal-height luminous smoked-obsidian glass cards + inline guidance.
struct WelcomePermissionsStep: View {
    @Bindable var model: WelcomeModel
    let isDark: Bool

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: OnboardingMetrics.smallGap) {
                HStack(spacing: OnboardingMetrics.titleSubGap) {
                    Text("Optional permissions")
                        .font(FlashTextStyle.onboardingTitle)
                        .tracking(OnboardingMetrics.titleTracking)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityAddTraits(.isHeader)

                    grantedCountPill
                }

                Text("Choose what Flash can access. Everything stays private on your Mac.")
                    .font(FlashTextStyle.onboardingBody)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .padding(.bottom, OnboardingMetrics.permHeaderBottom)

            HStack(alignment: .top, spacing: OnboardingMetrics.permCardGap) {
                PermissionGlassCard(
                    symbol: "figure.stand",
                    title: "Accessibility",
                    description: "Auto-paste clipboard items and expand snippets anywhere.",
                    metaLabel: "Recommended",
                    status: typingCardStatus,
                    isDark: isDark,
                    cardIdentifier: "flash.welcome.typing",
                    allowIdentifier: "flash.welcome.typing.allow"
                ) {
                    if model.isTypingWaiting {
                        model.openAccessibilityPane()
                    } else {
                        _ = model.allowTyping()
                    }
                }

                PermissionGlassCard(
                    symbol: "doc.on.clipboard",
                    title: "Clipboard",
                    description: "Keep a private history of copied text, links, and images.",
                    metaLabel: "Recommended",
                    status: clipboardCardStatus,
                    isDark: isDark,
                    cardIdentifier: "flash.welcome.clipboard",
                    allowIdentifier: "flash.welcome.clipboard.allow"
                ) {
                    if model.clipboardRow == .fallback {
                        model.openClipboardPane()
                    } else {
                        model.allowClipboard()
                    }
                }

                PermissionGlassCard(
                    symbol: "folder",
                    title: "Full Disk",
                    description: "Search Desktop, Documents, and Downloads instantly.",
                    metaLabel: "Optional",
                    status: filesCardStatus,
                    isDark: isDark,
                    cardIdentifier: "flash.welcome.files",
                    allowIdentifier: "flash.welcome.files.allow"
                ) {
                    model.allowFiles()
                }
            }
            .frame(maxWidth: OnboardingMetrics.permGridMaxWidth)
            .padding(.bottom, OnboardingMetrics.permBelowCardsGap)

            Group {
                if let guidance = model.activeGuidance {
                    PermissionGuidanceBar(
                        guidance: guidance,
                        isDark: isDark,
                        onPrimary: { model.triggerGuidancePrimary() },
                        onSecondary: { model.triggerGuidanceSecondary() })
                } else {
                    Button {
                        model.skipPermissions()
                    } label: {
                        Text("Skip for now")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .padding(.horizontal, OnboardingMetrics.linkPadH)
                            .padding(.vertical, OnboardingMetrics.linkPadV)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.welcome.skipall")
                }
            }
            .frame(maxWidth: OnboardingMetrics.permGridMaxWidth, minHeight: OnboardingMetrics.permGuidanceMinHeight)
        }
    }

    private var grantedCountPill: some View {
        let count = model.grantedPermissionCount
        let allGranted = count == 3
        return HStack(spacing: OnboardingMetrics.tinyGap) {
            Circle()
                .fill(allGranted ? FlashStyle.onboardingGrantedColor(dark: isDark) : FlashStyle.textTertiary)
                .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
            Text("\(count) of 3 enabled")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(
                    allGranted ? FlashStyle.onboardingGrantedColor(dark: isDark) : FlashStyle.textSecondary)
        }
        .padding(.horizontal, OnboardingMetrics.permCountPillPadH)
        .padding(.vertical, OnboardingMetrics.permCountPillPadV)
        .background(
            Capsule().fill(
                allGranted
                    ? FlashStyle.onboardingGrantedIconFill(dark: isDark)
                    : FlashStyle.onboardingBadgeFill(dark: isDark))
        )
        .accessibilityIdentifier("flash.welcome.permissions.count")
    }

    private var typingCardStatus: PermissionGlassCard.Status {
        if model.isTypingAllowed { return .allowed }
        if model.isTypingWaiting { return .waiting("Open Settings") }
        if model.isTypingSkipped { return .skipped }
        return .allow
    }

    private var clipboardCardStatus: PermissionGlassCard.Status {
        switch model.clipboardRow {
        case .allowed, .noAlert: .allowed
        case .skipped: .skipped
        case .copyFirst: .waiting("Try Again")
        case .fallback: .waiting("Open Settings")
        case .ask: .allow
        }
    }

    private var filesCardStatus: PermissionGlassCard.Status {
        switch model.filesRow {
        case .allowed: .allowed
        case .waiting: .waiting("Waiting\u{2026}")
        case .skipped: .skipped
        case .ask: .allow
        }
    }
}

private struct PermissionGuidanceBar: View {
    let guidance: WelcomeModel.PermissionGuidance
    let isDark: Bool
    let onPrimary: () -> Void
    let onSecondary: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: OnboardingMetrics.permGuidanceRadius, style: .continuous)
        HStack(spacing: OnboardingMetrics.permGuidanceGap) {
            Image(systemName: "info.circle.fill")
                .font(FlashTextStyle.onboardingCaptionMedium)
                .foregroundStyle(FlashStyle.onboardingWaitingColor(dark: isDark))

            Text(guidance.message)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: OnboardingMetrics.smallGap)

            if let secondary = guidance.secondaryLabel {
                Button(action: onSecondary) {
                    Text(secondary)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .padding(.horizontal, OnboardingMetrics.badgePadH)
                        .frame(height: OnboardingMetrics.permAllowHeight)
                        .background(Capsule().fill(FlashStyle.onboardingBadgeFill(dark: isDark)))
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.welcome.guidance.secondary")
            }

            if let primary = guidance.primaryLabel {
                Button(action: onPrimary) {
                    Text(primary)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.onboardingWaitingColor(dark: isDark))
                        .padding(.horizontal, OnboardingMetrics.permAllowPadH)
                        .frame(height: OnboardingMetrics.permAllowHeight)
                        .background(
                            Capsule()
                                .fill(FlashStyle.onboardingWaitingFill(dark: isDark))
                                .overlay(
                                    Capsule().strokeBorder(
                                        FlashStyle.onboardingWaitingBorder(dark: isDark),
                                        lineWidth: PageMetrics.dividerWidth)
                                )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.welcome.guidance.primary")
            }
        }
        .padding(.horizontal, OnboardingMetrics.permGuidancePadH)
        .padding(.vertical, OnboardingMetrics.permGuidancePadV)
        .background(
            shape
                .fill(FlashStyle.onboardingGuidanceFill(dark: isDark))
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.onboardingWaitingBorder(dark: isDark),
                        lineWidth: PageMetrics.dividerWidth)
                )
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.welcome.guidance")
    }
}

private struct PermissionGlassCard: View {
    enum Status: Equatable {
        case allow
        case waiting(String)
        case allowed
        case skipped
    }

    let symbol: String
    let title: String
    let description: String
    let metaLabel: String
    let status: Status
    let isDark: Bool
    let cardIdentifier: String
    let allowIdentifier: String
    let onAllow: () -> Void

    private var isAllowed: Bool { status == .allowed }
    private var isWaiting: Bool {
        if case .waiting = status { return true }
        return false
    }

    private var cardBorderColor: Color {
        if isAllowed { return FlashStyle.onboardingGrantedBorder(dark: isDark) }
        if isWaiting { return FlashStyle.onboardingWaitingBorder(dark: isDark) }
        return FlashStyle.onboardingCardBorder(dark: isDark, selected: false)
    }

    private var iconBoxFill: Color {
        if isAllowed { return FlashStyle.onboardingGrantedIconFill(dark: isDark) }
        if isWaiting { return FlashStyle.onboardingWaitingFill(dark: isDark) }
        return FlashStyle.onboardingIconBoxFill(dark: isDark)
    }

    private var iconGlyphColor: Color {
        if isAllowed { return FlashStyle.onboardingGrantedColor(dark: isDark) }
        if isWaiting { return FlashStyle.onboardingWaitingColor(dark: isDark) }
        return FlashStyle.textPrimary
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: OnboardingMetrics.permCardRadius, style: .continuous)
        let iconShape = RoundedRectangle(cornerRadius: OnboardingMetrics.permIconRadius, style: .continuous)
        ZStack(alignment: .topLeading) {
            Circle()
                .fill(FlashStyle.onboardingPermCornerGlow(dark: isDark))
                .frame(width: OnboardingMetrics.permCornerGlowSize, height: OnboardingMetrics.permCornerGlowSize)
                .blur(radius: OnboardingMetrics.permCornerGlowBlur)
                .offset(x: OnboardingMetrics.permCornerGlowOffset, y: OnboardingMetrics.permCornerGlowOffset)
                .allowsHitTesting(false)

            VStack(alignment: .leading, spacing: 0) {
                VStack(alignment: .leading, spacing: OnboardingMetrics.permCardContentGap) {
                    ZStack {
                        iconShape
                            .fill(iconBoxFill)
                            .overlay(
                                iconShape.strokeBorder(
                                    isAllowed
                                        ? FlashStyle.onboardingGrantedBorder(dark: isDark)
                                        : FlashStyle.onboardingIconBoxBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth)
                            )
                        Image(systemName: symbol)
                            .font(FlashTextStyle.onboardingPermGlyph)
                            .foregroundStyle(iconGlyphColor)
                    }
                    .frame(width: OnboardingMetrics.permIconSize, height: OnboardingMetrics.permIconSize)

                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        Text(title)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                        Text(description)
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }

                Spacer(minLength: OnboardingMetrics.permCardContentGap)

                VStack(spacing: 0) {
                    Rectangle()
                        .fill(FlashStyle.onboardingDivider(dark: isDark))
                        .frame(height: PageMetrics.dividerWidth)
                        .padding(.bottom, OnboardingMetrics.permFooterTopPad)

                    HStack(alignment: .center) {
                        Text(metaLabel)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                        Spacer(minLength: OnboardingMetrics.tinyGap)
                        trailingControl
                    }
                    .frame(height: OnboardingMetrics.permAllowHeight)
                }
            }
            .padding(OnboardingMetrics.permCardPadding)
        }
        .frame(maxWidth: .infinity, minHeight: OnboardingMetrics.permCardMinHeight, alignment: .topLeading)
        .background(
            shape
                .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: false))
                .shadow(
                    color: FlashStyle.onboardingCardShadow(dark: isDark),
                    radius: OnboardingMetrics.hotkeyCardShadowRadius,
                    y: OnboardingMetrics.hotkeyCardShadowY)
        )
        .overlay(
            shape.strokeBorder(cardBorderColor, lineWidth: PageMetrics.dividerWidth)
        )
        .clipShape(shape)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(cardIdentifier)
    }

    @ViewBuilder private var trailingControl: some View {
        switch status {
        case .allowed:
            HStack(spacing: OnboardingMetrics.tinyGap) {
                Image(systemName: "checkmark.circle.fill")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.onboardingGrantedColor(dark: isDark))
                Text("Allowed")
                    .font(FlashTextStyle.onboardingCaptionMedium)
                    .foregroundStyle(FlashStyle.onboardingGrantedColor(dark: isDark))
            }
            .frame(height: OnboardingMetrics.permAllowHeight)
        case .waiting(let label):
            Button(action: onAllow) {
                HStack(spacing: OnboardingMetrics.tinyGap) {
                    Circle()
                        .fill(FlashStyle.onboardingWaitingColor(dark: isDark))
                        .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
                    Text(label)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.onboardingWaitingColor(dark: isDark))
                }
                .padding(.horizontal, OnboardingMetrics.badgePadH)
                .frame(height: OnboardingMetrics.permAllowHeight)
                .background(
                    Capsule()
                        .fill(FlashStyle.onboardingWaitingFill(dark: isDark))
                        .overlay(
                            Capsule().strokeBorder(
                                FlashStyle.onboardingWaitingBorder(dark: isDark),
                                lineWidth: PageMetrics.dividerWidth)
                        )
                )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityIdentifier(allowIdentifier)
        case .skipped:
            Text("Skipped")
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(height: OnboardingMetrics.permAllowHeight)
        case .allow:
            Button(action: onAllow) {
                Text("Allow")
                    .font(FlashTextStyle.onboardingCaptionMedium)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .padding(.horizontal, OnboardingMetrics.permAllowPadH)
                    .frame(height: OnboardingMetrics.permAllowHeight)
                    .background(
                        Capsule()
                            .fill(FlashStyle.onboardingAllowPillFill(dark: isDark))
                            .overlay(
                                Capsule().strokeBorder(
                                    FlashStyle.onboardingAllowPillBorder(dark: isDark),
                                    lineWidth: PageMetrics.dividerWidth)
                            )
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityIdentifier(allowIdentifier)
        }
    }
}
