import AppKit
import SwiftUI

/// Native macOS `.hudWindow` frosted glass backdrop for Settings and What's New shells.
struct SettingsGlassBackdrop: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.material = .hudWindow
        view.blendingMode = .behindWindow
        view.state = .active
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {
        nsView.material = .hudWindow
        nsView.blendingMode = .behindWindow
        nsView.state = .active
    }
}

/// Floating smoked-glass window shell with crisp 1 px glass rim.
struct StitchWindowShell<Content: View>: View {
    let width: CGFloat
    let height: CGFloat
    let showSheen: Bool
    @ViewBuilder let content: (Bool) -> Content

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    init(
        width: CGFloat = SettingsMetrics.width,
        height: CGFloat = SettingsMetrics.height,
        showSheen: Bool = true,
        @ViewBuilder content: @escaping (Bool) -> Content
    ) {
        self.width = width
        self.height = height
        self.showSheen = showSheen
        self.content = content
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: OnboardingMetrics.windowCornerRadius, style: .continuous)
        ZStack {
            SettingsGlassBackdrop()
                .allowsHitTesting(false)

            shape.fill(FlashStyle.onboardingWindowFill(dark: isDark))

            if showSheen {
                VStack {
                    Ellipse()
                        .fill(
                            RadialGradient(
                                stops: FlashStyle.settingsTopAura(dark: isDark),
                                center: .center,
                                startRadius: 0,
                                endRadius: SettingsMetrics.auraWidth / 2)
                        )
                        .frame(width: SettingsMetrics.auraWidth, height: SettingsMetrics.auraHeight)
                        .blur(radius: SettingsMetrics.auraBlur)
                        .offset(y: SettingsMetrics.auraOffsetY)
                    Spacer()
                }
                .allowsHitTesting(false)
            }

            content(isDark)
                .frame(width: width, height: height)

            shape
                .strokeBorder(FlashStyle.onboardingWindowBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                .allowsHitTesting(false)

            shape
                .inset(by: PageMetrics.dividerWidth)
                .strokeBorder(
                    FlashStyle.onboardingWindowInnerHighlight(dark: isDark), lineWidth: PageMetrics.dividerWidth
                )
                .allowsHitTesting(false)
        }
        .frame(width: width, height: height)
        .clipShape(shape)
        .foregroundStyle(FlashStyle.textPrimary)
        .flashThemed()
    }
}

/// A grouped settings card: a faint lift over the canvas with no outline, so the pane reads
/// calm; light themes get a breath of shadow instead.
struct StitchGlassCard<Content: View>: View {
    let isDark: Bool
    @ViewBuilder let content: Content

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.cardRadius, style: .continuous)
        VStack(alignment: .leading, spacing: 0) {
            content
        }
        .background(
            shape.fill(FlashStyle.settingsCardFill(dark: isDark))
                .shadow(
                    color: FlashStyle.settingsCardShadow(dark: isDark), radius: SettingsMetrics.cardShadowRadius,
                    y: SettingsMetrics.cardShadowY)
        )
        .clipShape(shape)
    }
}

/// Horizontal hairline divider inside a `StitchGlassCard`; onboarding keeps its firmer line.
struct StitchDivider: View {
    let isDark: Bool
    var onboarding = false

    var body: some View {
        Rectangle()
            .fill(
                onboarding ? FlashStyle.onboardingDivider(dark: isDark) : FlashStyle.settingsCardDivider(dark: isDark)
            )
            .frame(height: PageMetrics.dividerWidth)
    }
}

/// Environment flag set by `StitchSectionCard` so `StitchSettingRow` drops its own card inset
/// when nested inside a section card that already applies `SettingsMetrics.cardPadH/V`.
private struct InsideStitchSectionCardKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var insideStitchSectionCard: Bool {
        get { self[InsideStitchSectionCardKey.self] }
        set { self[InsideStitchSectionCardKey.self] = newValue }
    }
}

/// Standard Stitch settings row: title + muted subtitle on left, trailing control on right.
struct StitchSettingRow<Control: View>: View {
    let title: String
    let subtitle: String?
    let compact: Bool
    @ViewBuilder let control: Control
    @Environment(\.insideStitchSectionCard) private var insideSectionCard

    init(_ title: String, subtitle: String? = nil, compact: Bool = false, @ViewBuilder control: () -> Control) {
        self.title = title
        self.subtitle = subtitle
        self.compact = compact
        self.control = control()
    }

    var body: some View {
        let row = HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                Text(title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(2)
                }
            }
            Spacer(minLength: SettingsMetrics.rowSpacing)
            control
        }
        if insideSectionCard {
            row
        } else {
            row
                .padding(.horizontal, SettingsMetrics.cardPadH)
                .padding(.vertical, compact ? SettingsMetrics.cardCompactPadV : SettingsMetrics.cardPadV)
        }
    }
}

/// Monochrome Stitch pill toggle switch (`40 x 24`) that replaces blue macOS Aqua toggles.
struct StitchToggle: View {
    @Binding var isOn: Bool
    let isDark: Bool
    var identifier: String? = nil

    var body: some View {
        Button {
            withAnimation(.easeOut(duration: 0.15)) {
                isOn.toggle()
            }
        } label: {
            HStack(spacing: 0) {
                if isOn { Spacer(minLength: 0) }
                Circle()
                    .fill(FlashStyle.settingsToggleKnob(on: isOn, dark: isDark))
                    .frame(width: SettingsMetrics.toggleKnob, height: SettingsMetrics.toggleKnob)
                if !isOn { Spacer(minLength: 0) }
            }
            .padding(SettingsMetrics.togglePad)
            .frame(width: SettingsMetrics.toggleWidth, height: SettingsMetrics.toggleHeight)
            .background(Capsule().fill(FlashStyle.settingsToggleTrack(on: isOn, dark: isDark)))
            .contentShape(Capsule())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityAddTraits(.isButton)
        .accessibilityValue(isOn ? "On" : "Off")
        .modifier(OptionalAXIdentifier(identifier: identifier))
    }
}

/// Monochrome segmented pill selector (`Default | Compact`, `All | Global | Aliases`, etc.).
struct StitchSegmentedControl<Value: Hashable>: View {
    let options: [(value: Value, title: String)]
    @Binding var selection: Value
    let isDark: Bool
    var identifier: String? = nil

    var body: some View {
        let outer = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        let inner = RoundedRectangle(cornerRadius: SettingsMetrics.segmentedItemRadius, style: .continuous)
        HStack(spacing: SettingsMetrics.segmentedPad) {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                let active = selection == option.value
                Button {
                    selection = option.value
                } label: {
                    Text(option.title)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .padding(.horizontal, SettingsMetrics.segmentedItemPadH)
                        .padding(.vertical, SettingsMetrics.segmentedItemPadV)
                        .background(
                            inner.fill(
                                active
                                    ? FlashStyle.onboardingKeycapFill(dark: isDark, prominent: true)
                                    : FlashStyle.clear)
                        )
                        .contentShape(inner)
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
        }
        .padding(SettingsMetrics.segmentedPad)
        .background(
            outer
                .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                .overlay(
                    outer.strokeBorder(
                        FlashStyle.onboardingCapsuleBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                )
        )
        .modifier(OptionalAXIdentifier(identifier: identifier))
    }
}

/// Secondary bordered pill button (`Import…`, `Export…`, `Reveal in Finder`, `Edit…`).
struct StitchPillButton: View {
    let title: String
    let isDark: Bool
    var isDisabled: Bool = false
    var identifier: String? = nil
    let action: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        Button(action: action) {
            Text(title)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(isDisabled ? FlashStyle.textTertiary : FlashStyle.textPrimary)
                .padding(.horizontal, SettingsMetrics.pillButtonPadH)
                .padding(.vertical, SettingsMetrics.pillButtonPadV)
                .background(
                    shape
                        .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                        .overlay(
                            shape.strokeBorder(
                                FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                                lineWidth: PageMetrics.dividerWidth)
                        )
                )
                .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(isDisabled)
        .modifier(OptionalAXIdentifier(identifier: identifier))
    }
}

/// Primary coral pill button (`Continue ↵`, `Sign In`, `Open System Settings`)
/// or sleek dark-glass secondary dismiss pill (`Done Esc` when `prominent == false`).
struct StitchInvertedButton: View {
    let title: String
    let keycap: String?
    var prominent: Bool = true
    var identifier: String? = nil
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: OnboardingMetrics.capsuleButtonGap) {
                Text(title)
                    .font(FlashTextStyle.onboardingCaptionMedium)
                if let keycap {
                    Text(keycap)
                        .font(FlashTextStyle.keycap)
                        .padding(.horizontal, SettingsMetrics.keycapPadH)
                        .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
                        .background(
                            RoundedRectangle(cornerRadius: OnboardingMetrics.capsuleKeycapRadius)
                                .fill(FlashStyle.invertedKeycapFill)
                        )
                }
            }
            .foregroundStyle(
                prominent ? FlashStyle.stitchPrimaryInk(dark: true) : FlashStyle.textPrimary
            )
            .padding(.horizontal, SettingsMetrics.capsuleButtonPadH)
            .padding(.vertical, SettingsMetrics.capsuleButtonPadV)
            .background(
                Capsule()
                    .fill(
                        prominent
                            ? FlashStyle.stitchPrimaryFill(dark: true)
                            : FlashStyle.onboardingCardFill(dark: true, selected: true)
                    )
                    .overlay(
                        Capsule().strokeBorder(
                            prominent ? FlashStyle.clear : FlashStyle.onboardingWindowBorder(dark: true),
                            lineWidth: PageMetrics.dividerWidth)
                    )
            )
            .contentShape(Capsule())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .modifier(OptionalAXIdentifier(identifier: identifier))
    }
}

/// Mono keycap badge (`⌘ ,`, `⌥`, `Space`, `cb`).
struct StitchKeycapBadge: View {
    let text: String
    let isDark: Bool
    var muted: Bool = false

    var body: some View {
        Text(text)
            .font(FlashTextStyle.keycap)
            .foregroundStyle(muted ? FlashStyle.textSecondary : FlashStyle.textPrimary)
            .padding(.horizontal, SettingsMetrics.keycapPadH)
            .padding(.vertical, SettingsMetrics.keycapPadV)
            .background(
                RoundedRectangle(cornerRadius: SettingsMetrics.keycapRadius, style: .continuous)
                    .fill(FlashStyle.onboardingSecondaryKeycapFill(dark: isDark))
                    .overlay(
                        RoundedRectangle(cornerRadius: SettingsMetrics.keycapRadius, style: .continuous)
                            .strokeBorder(
                                FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                                lineWidth: PageMetrics.dividerWidth)
                    )
            )
    }
}

/// Sleek inline search bar with magnifying glass icon used in Extensions & Shortcuts tabs.
struct StitchSearchField: View {
    let placeholder: String
    @Binding var text: String
    let isDark: Bool
    var identifier: String? = nil

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        HStack(spacing: SettingsMetrics.rowSpacing) {
            Image(systemName: "magnifyingglass")
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            TextField(placeholder, text: $text)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textPrimary)
                .modifier(OptionalAXIdentifier(identifier: identifier))
        }
        .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
        .padding(.vertical, SettingsMetrics.tabPadV)
        .background(
            shape
                .fill(FlashStyle.onboardingStageFill(dark: isDark, selected: true))
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.onboardingDivider(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                )
        )
    }
}

/// Stitch-styled hotkey recorder pill rendering split mono keycaps (`⌥` `Space`) or `"Press keys…"`.
/// When assigned to a `.hotkey(key)` target, displays an inline clear (`×`) button to remove the shortcut.
struct StitchRecorderPill: View {
    @Bindable var model: SettingsModel
    let control: SettingsControl
    let combo: String?
    let identifier: String
    let isDark: Bool

    private var isRecording: Bool { model.recordingTarget == control }

    private var clearableHotkeyKey: String? {
        Self.clearableHotkeyKey(control: control, combo: combo, isRecording: isRecording)
    }

    static func clearableHotkeyKey(control: SettingsControl, combo: String?, isRecording: Bool) -> String? {
        guard case .hotkey(let key) = control, !isRecording, let combo, !combo.isEmpty else {
            return nil
        }
        return key
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        HStack(spacing: OnboardingMetrics.tinyGap) {
            Button {
                if isRecording {
                    model.cancelRecording()
                } else {
                    model.startRecording(control)
                }
            } label: {
                HStack(spacing: OnboardingMetrics.tinyGap) {
                    if isRecording {
                        Text("Press keys\u{2026}")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .padding(.horizontal, OnboardingMetrics.smallGap)
                    } else if let tokens = keycapTokens {
                        ForEach(Array(tokens.enumerated()), id: \.offset) { _, token in
                            Text(token)
                                .font(FlashTextStyle.keycap)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .padding(.horizontal, SettingsMetrics.keycapPadH)
                                .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
                                .background(
                                    RoundedRectangle(cornerRadius: OnboardingMetrics.capsuleKeycapRadius)
                                        .fill(FlashStyle.onboardingSecondaryKeycapFill(dark: isDark))
                                )
                        }
                    } else {
                        Text("Record")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .padding(.horizontal, OnboardingMetrics.smallGap)
                    }
                }
                .padding(.leading, OnboardingMetrics.smallGap)
                .padding(.trailing, clearableHotkeyKey == nil ? OnboardingMetrics.smallGap : OnboardingMetrics.tinyGap)
                .padding(.vertical, OnboardingMetrics.tinyGap)
                .contentShape(shape)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help(isRecording ? "Press keys to assign, Backspace to clear, Esc to cancel" : "Record shortcut")
            .accessibilityIdentifier(identifier)

            if let key = clearableHotkeyKey {
                Button {
                    model.clearHotkey(for: key)
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .padding(.trailing, OnboardingMetrics.smallGap)
                        .padding(.vertical, OnboardingMetrics.tinyGap)
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Clear shortcut")
                .accessibilityLabel("Clear shortcut")
                .accessibilityIdentifier("\(identifier).clear")
            }
        }
        .background(
            shape
                .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                .overlay(
                    shape.strokeBorder(
                        isRecording
                            ? FlashStyle.accentFill
                            : FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                        lineWidth: PageMetrics.dividerWidth)
                )
        )
    }

    private var keycapTokens: [String]? {
        guard let combo, !combo.isEmpty else { return nil }
        if let parsed = try? Combo(parsing: combo),
            let hyper = HyperKeyDisplay.keycapTokens(for: parsed, hyperMask: model.ergonomics.hyperCarbonMask)
        {
            return hyper
        }
        let display = (try? Combo(parsing: combo))?.display ?? combo
        let parts = display.split(separator: "+").map { part -> String in
            switch part {
            case "Control": "\u{2303}"
            case "Option": "\u{2325}"
            case "Shift": "\u{21E7}"
            case "Command": "\u{2318}"
            default: String(part)
            }
        }
        return parts.isEmpty ? nil : parts
    }
}

private struct OptionalAXIdentifier: ViewModifier {
    let identifier: String?

    func body(content: Content) -> some View {
        if let identifier {
            content.accessibilityIdentifier(identifier)
        } else {
            content
        }
    }
}

/// Stitch-styled grouped card section used inside Extensions sub-pages.
/// Replaces macOS `Form(.grouped)` `Section` boxes with Obsidian Dark glass cards.
struct StitchSectionCard<Content: View>: View {
    let title: String?
    let footer: String?
    @ViewBuilder let content: Content

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    init(_ title: String? = nil, footer: String? = nil, @ViewBuilder content: () -> Content) {
        self.title = title
        self.footer = footer
        self.content = content()
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            if let title, !title.isEmpty {
                Text(title)
                    .font(FlashTextStyle.settingsSection)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .padding(.horizontal, SettingsMetrics.cardPadH)
            }
            StitchGlassCard(isDark: isDark) {
                VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
                    content
                }
                .environment(\.insideStitchSectionCard, true)
                .padding(.horizontal, SettingsMetrics.cardPadH)
                .padding(.vertical, SettingsMetrics.cardPadV)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            if let footer, !footer.isEmpty {
                Text(footer)
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(.horizontal, SettingsMetrics.cardPadH)
            }
        }
    }
}

/// Monochrome Stitch pill `ToggleStyle` (`40 x 24`) applied across Extensions sub-pages so
/// every standard SwiftUI `Toggle` matches Stitch without blue macOS Aqua switches.
struct StitchToggleStyle: ToggleStyle {
    let isDark: Bool

    func makeBody(configuration: Configuration) -> some View {
        StitchToggleBody(configuration: configuration, isDark: isDark)
    }
}

private struct StitchToggleBody: View {
    let configuration: ToggleStyleConfiguration
    let isDark: Bool
    @Environment(\.labelsVisibility) private var labelsVisibility

    var body: some View {
        if labelsVisibility == .hidden {
            switchButton
        } else {
            HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
                configuration.label
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: SettingsMetrics.rowSpacing)
                switchButton
            }
        }
    }

    private var switchButton: some View {
        Button {
            withAnimation(.easeOut) {
                configuration.isOn.toggle()
            }
        } label: {
            HStack(spacing: 0) {
                if configuration.isOn { Spacer(minLength: 0) }
                Circle()
                    .fill(FlashStyle.settingsToggleKnob(on: configuration.isOn, dark: isDark))
                    .frame(width: SettingsMetrics.toggleKnob, height: SettingsMetrics.toggleKnob)
                if !configuration.isOn { Spacer(minLength: 0) }
            }
            .padding(SettingsMetrics.togglePad)
            .frame(width: SettingsMetrics.toggleWidth, height: SettingsMetrics.toggleHeight)
            .background(Capsule().fill(FlashStyle.settingsToggleTrack(on: configuration.isOn, dark: isDark)))
            .contentShape(Capsule())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityAddTraits(.isButton)
        .accessibilityValue(configuration.isOn ? "On" : "Off")
    }
}

/// Full-bounds hit-target replacement for `.buttonStyle(.plain)` so clicking padding, clear fills,
/// or spacers inside custom buttons always triggers the action instead of only opaque text glyphs.
struct StitchPlainButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
    }
}

/// Stitch inverted monochrome primary pill `ButtonStyle` (`#F4F4F6`/`#0A0A0C` dark, `#1C1917`/`#FAF7F0` light).
struct StitchPrimaryButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        StitchPrimaryButtonBody(configuration: configuration)
    }
}

private struct StitchPrimaryButtonBody: View {
    @Environment(\.isEnabled) private var isEnabled
    let configuration: ButtonStyle.Configuration

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        configuration.label
            .font(FlashTextStyle.onboardingCaptionMedium)
            .foregroundStyle(FlashStyle.stitchPrimaryInk(dark: isDark))
            .padding(.horizontal, SettingsMetrics.pillButtonPadH)
            .padding(.vertical, SettingsMetrics.pillButtonPadV)
            .background(
                shape.fill(
                    FlashStyle.stitchPrimaryFill(dark: isDark)
                        .opacity(
                            configuration.isPressed
                                ? StitchLookupCalcMetrics.dimAlpha : StitchLookupCalcMetrics.fullAlpha)
                )
            )
            .opacity(isEnabled ? StudioMetrics.fullOpacity : StudioMetrics.mutedPreviewOpacity)
            .contentShape(shape)
    }
}

/// Stitch secondary pill `ButtonStyle` applied across Extensions sub-pages so standard SwiftUI
/// `Button`s render as Obsidian/Cream glass pills instead of default macOS Aqua push buttons.
struct StitchSecondaryButtonStyle: ButtonStyle {
    let isDark: Bool

    func makeBody(configuration: Configuration) -> some View {
        StitchSecondaryButtonBody(isDark: isDark, configuration: configuration)
    }
}

private struct StitchSecondaryButtonBody: View {
    @Environment(\.isEnabled) private var isEnabled
    let isDark: Bool
    let configuration: ButtonStyle.Configuration

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        let isDestructive = configuration.role == .destructive
        configuration.label
            .font(FlashTextStyle.onboardingCaption)
            .foregroundStyle(
                !isEnabled
                    ? FlashStyle.textTertiary : (isDestructive ? FlashStyle.statusDanger : FlashStyle.textPrimary)
            )
            .padding(.horizontal, SettingsMetrics.pillButtonPadH)
            .padding(.vertical, SettingsMetrics.pillButtonPadV)
            .background(
                shape
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: !configuration.isPressed))
                    .overlay(
                        shape.strokeBorder(
                            FlashStyle.onboardingCardBorder(dark: isDark, selected: configuration.isPressed),
                            lineWidth: PageMetrics.dividerWidth)
                    )
            )
            .opacity(isEnabled ? StudioMetrics.fullOpacity : StudioMetrics.mutedPreviewOpacity)
            .contentShape(shape)
    }
}

/// Stitch dark/cream hairline `TextFieldStyle` applied across Extensions sub-pages.
struct StitchInputFieldStyle: TextFieldStyle {
    let textColor: Color
    let fillColor: Color
    let borderColor: Color

    @MainActor
    init(isDark: Bool) {
        self.textColor = FlashStyle.textPrimary
        self.fillColor = FlashStyle.onboardingStageFill(dark: isDark, selected: true)
        self.borderColor = FlashStyle.onboardingDivider(dark: isDark)
    }

    // swiftlint:disable:next identifier_name
    func _body(configuration: TextField<Self._Label>) -> some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        configuration
            .textFieldStyle(.plain)
            .font(FlashTextStyle.onboardingCaption)
            .foregroundStyle(textColor)
            .padding(.horizontal, SettingsMetrics.sidebarRowPadH)
            .padding(.vertical, SettingsMetrics.tabPadV)
            .background(
                shape
                    .fill(fillColor)
                    .overlay(shape.strokeBorder(borderColor, lineWidth: PageMetrics.dividerWidth))
            )
    }
}

/// Shared dropdown label (`30 Days ⌄`, `Mouse Screen ⌄`): the value in body text. A borderless
/// `Menu` keeps only its label's text and draws its own chevron, so this adds no box or glyph.
struct StitchMenuPillLabel: View {
    let title: String
    let isDark: Bool

    var body: some View {
        Text(title)
            .font(FlashTextStyle.settingsRow)
            .foregroundStyle(FlashStyle.textPrimary)
            .lineLimit(1)
    }
}

/// Stitch-styled row with a left label and a right pill `Menu` selector replacing macOS Aqua `Picker`.
struct StitchMenuPicker<Value: Hashable>: View {
    let title: String
    let subtitle: String?
    let options: [(value: Value, label: String)]
    @Binding var selection: Value
    var identifier: String? = nil

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var currentLabel: String {
        options.first(where: { $0.value == selection })?.label ?? ""
    }

    init(
        _ title: String,
        subtitle: String? = nil,
        options: [(value: Value, label: String)],
        selection: Binding<Value>,
        identifier: String? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.options = options
        self._selection = selection
        self.identifier = identifier
    }

    var body: some View {
        HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                Text(title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer(minLength: SettingsMetrics.rowSpacing)
            Menu {
                ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                    Button(option.label) { selection = option.value }
                }
            } label: {
                StitchMenuPillLabel(title: currentLabel, isDark: isDark)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .modifier(OptionalAXIdentifier(identifier: identifier))
        }
    }
}

/// Stitch-styled toggle row for use inside `StitchSectionCard` (which already applies card inset),
/// matching `StitchMenuPicker` and `StitchStepperRow` alignment without double horizontal padding.
struct StitchToggleRow: View {
    let title: String
    let subtitle: String?
    @Binding var isOn: Bool
    var identifier: String? = nil

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    init(_ title: String, subtitle: String? = nil, isOn: Binding<Bool>, identifier: String? = nil) {
        self.title = title
        self.subtitle = subtitle
        self._isOn = isOn
        self.identifier = identifier
    }

    var body: some View {
        HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                Text(title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer(minLength: SettingsMetrics.rowSpacing)
            StitchToggle(isOn: $isOn, isDark: isDark, identifier: identifier)
        }
    }
}

/// Stitch-styled monochrome numeric stepper (`−` value `+`) replacing macOS Aqua `Stepper`.
struct StitchStepperRow: View {
    let title: String
    let subtitle: String?
    let valueLabel: String
    @Binding var value: Int
    let range: ClosedRange<Int>
    var identifier: String? = nil

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    init(
        _ title: String,
        subtitle: String? = nil,
        valueLabel: String,
        value: Binding<Int>,
        in range: ClosedRange<Int>,
        identifier: String? = nil
    ) {
        self.title = title
        self.subtitle = subtitle
        self.valueLabel = valueLabel
        self._value = value
        self.range = range
        self.identifier = identifier
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        HStack(alignment: .center, spacing: SettingsMetrics.sheetSpacing) {
            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                Text(title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            Spacer(minLength: SettingsMetrics.rowSpacing)
            HStack(spacing: OnboardingMetrics.smallGap) {
                Button {
                    if value > range.lowerBound { value -= 1 }
                } label: {
                    Text("\u{2212}")
                        .font(FlashTextStyle.keycap)
                        .foregroundStyle(value > range.lowerBound ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                        .frame(width: SettingsMetrics.rowIconBox, height: SettingsMetrics.rowIconBox)
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .disabled(value <= range.lowerBound)

                Text(valueLabel)
                    .font(FlashTextStyle.keycap)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .monospacedDigit()
                    .frame(minWidth: SettingsMetrics.moduleIconBox)

                Button {
                    if value < range.upperBound { value += 1 }
                } label: {
                    Text("+")
                        .font(FlashTextStyle.keycap)
                        .foregroundStyle(value < range.upperBound ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                        .frame(width: SettingsMetrics.rowIconBox, height: SettingsMetrics.rowIconBox)
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .disabled(value >= range.upperBound)
            }
            .padding(.horizontal, OnboardingMetrics.tinyGap)
            .padding(.vertical, OnboardingMetrics.capsuleKeycapPadV)
            .background(
                shape
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                    .overlay(
                        shape.strokeBorder(
                            FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                            lineWidth: PageMetrics.dividerWidth)
                    )
            )
            .modifier(OptionalAXIdentifier(identifier: identifier))
        }
    }
}
