import AppKit
import SwiftUI

/// Borderless Stitch What's New window (`560 x 480`) matching `app-whats-new-dark.html`.
public struct WhatsNewView: View {
    let lines: [NotesLine]
    /// Where the version and the brand icon come from: the app's own bundle outside the tests.
    let bundle: Bundle
    var onContinue: (() -> Void)?

    public init(notes: String, bundle: Bundle = .main, onContinue: (() -> Void)? = nil) {
        lines = NotesLine.classify(notes)
        self.bundle = bundle
        self.onContinue = onContinue
    }

    private var appVersion: String {
        let short = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        return "v\(short ?? SettingsMetrics.fallbackVersion)"
    }

    private var headerIcon: NSImage? {
        AppBrandIcon.image(in: bundle)
    }

    public var body: some View {
        StitchWindowShell(width: SettingsMetrics.notesWidth, height: SettingsMetrics.notesHeight) { isDark in
            ZStack(alignment: .bottom) {
                FlashStyle.bgWindow
                    .allowsHitTesting(false)
                VStack(spacing: 0) {
                    // Header bar
                    HStack(spacing: SettingsMetrics.cardGap) {
                        ZStack {
                            let iconBox = RoundedRectangle(
                                cornerRadius: OnboardingMetrics.permIconRadius, style: .continuous)
                            iconBox
                                .fill(FlashStyle.onboardingIconBoxFill(dark: isDark))
                                .overlay(
                                    iconBox.strokeBorder(
                                        FlashStyle.onboardingIconBoxBorder(dark: isDark),
                                        lineWidth: PageMetrics.dividerWidth)
                                )
                            if let icon = headerIcon {
                                Image(nsImage: icon)
                                    .resizable()
                                    .scaledToFit()
                                    .frame(
                                        width: SettingsMetrics.headerBrandMark, height: SettingsMetrics.headerBrandMark)
                            }
                        }
                        .frame(width: SettingsMetrics.moduleIconBox, height: SettingsMetrics.moduleIconBox)

                        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                            Text("What\u{2019}s New in Flash")
                                .font(FlashTextStyle.onboardingTitle)
                                .tracking(OnboardingMetrics.titleTracking)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .accessibilityAddTraits(.isHeader)
                            Text("Release Notes")
                                .font(FlashTextStyle.onboardingCaption)
                                .foregroundStyle(FlashStyle.textSecondary)
                        }
                        Spacer(minLength: 0)

                        Text(appVersion)
                            .font(FlashTextStyle.keycap)
                            .foregroundStyle(FlashStyle.onboardingGrantedColor(dark: isDark))
                            .padding(.horizontal, OnboardingMetrics.badgePadH)
                            .padding(.vertical, OnboardingMetrics.tinyGap)
                            .background(Capsule().fill(FlashStyle.settingsGrantedPillFill(dark: isDark)))
                    }
                    .padding(.horizontal, SettingsMetrics.sheetPaddingCompact)
                    .padding(.vertical, SettingsMetrics.windowPadV)

                    StitchDivider(isDark: isDark)

                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
                            ForEach(Array(groupedSections.enumerated()), id: \.offset) { _, section in
                                NotesSectionView(section: section, isDark: isDark)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, SettingsMetrics.sheetPaddingCompact)
                        .padding(.top, SettingsMetrics.windowPadV)
                        .padding(.bottom, PanelChromeMetrics.bottomScrimHeight)
                        .textSelection(.enabled)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textPrimary)
                    }
                }

                // Bottom soft fade scrim
                LinearGradient(
                    colors: FlashStyle.settingsFadeScrim(dark: isDark),
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: PanelChromeMetrics.bottomScrimHeight)
                .allowsHitTesting(false)

                // Floating Star on GitHub and Continue pills
                HStack(spacing: SettingsMetrics.cardGap) {
                    Spacer(minLength: 0)
                    GitHubStarButton(isDark: isDark, identifier: "flash.whats-new.star")
                        .shadow(
                            color: FlashStyle.onboardingCardShadow(dark: isDark),
                            radius: SettingsMetrics.capsuleShadowRadius,
                            y: SettingsMetrics.capsuleShadowY)
                    StitchInvertedButton(title: "Continue", keycap: "\u{21B5}", identifier: "flash.whats-new.continue")
                    {
                        if let onContinue {
                            onContinue()
                        } else {
                            NSApp.keyWindow?.close()
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                    .shadow(
                        color: FlashStyle.onboardingCardShadow(dark: isDark),
                        radius: SettingsMetrics.capsuleShadowRadius,
                        y: SettingsMetrics.capsuleShadowY)
                }
                .padding(.horizontal, SettingsMetrics.sheetPaddingCompact)
                .padding(.bottom, SettingsMetrics.cardPadH)
            }
        }
    }
    private var groupedSections: [NotesSection] {
        var result: [NotesSection] = []
        var current = NotesSection(heading: nil, subheading: nil, items: [])
        for line in lines {
            switch line {
            case .heading(let text):
                if !current.isEmpty { result.append(current) }
                current = NotesSection(heading: text, subheading: nil, items: [])
            case .subheading(let text):
                if !current.isEmpty { result.append(current) }
                current = NotesSection(heading: nil, subheading: text, items: [])
            case .bullet(let text):
                current.items.append(.bullet(text))
            case .text(let text):
                current.items.append(.text(text))
            case .blank:
                break
            }
        }
        if !current.isEmpty { result.append(current) }
        return result
    }
}

private struct NotesSection {
    let heading: String?
    let subheading: String?
    var items: [NotesLine]

    var isEmpty: Bool {
        heading == nil && subheading == nil && items.isEmpty
    }

    var isHighlights: Bool {
        let label = (subheading ?? heading ?? "").lowercased()
        return label.contains("highlight") || label.contains("added") || label.contains("new")
    }
}

private struct NotesSectionView: View {
    let section: NotesSection
    let isDark: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            if let heading = section.heading {
                Text(NotesLine.inline(heading))
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            if let subheading = section.subheading {
                Text(subheading.uppercased())
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(
                        section.isHighlights
                            ? FlashStyle.onboardingGrantedColor(dark: isDark)
                            : FlashStyle.textSecondary)
            }
            if !section.items.isEmpty {
                if section.isHighlights {
                    StitchGlassCard(isDark: isDark) {
                        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                            ForEach(Array(section.items.enumerated()), id: \.offset) { _, item in
                                NotesLineView(line: item)
                            }
                        }
                        .padding(SettingsMetrics.cardPadV)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                } else {
                    VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
                        ForEach(Array(section.items.enumerated()), id: \.offset) { _, item in
                            NotesLineView(line: item)
                        }
                    }
                }
            }
        }
    }
}

private struct NotesLineView: View {
    let line: NotesLine

    var body: some View {
        switch line {
        case .heading(let text):
            Text(NotesLine.inline(text))
                .font(FlashTextStyle.onboardingCardTitle)
                .foregroundStyle(FlashStyle.textPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, OnboardingMetrics.tinyGap)
        case .subheading(let text):
            Text(text.uppercased())
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.top, SettingsMetrics.rowSpacing)
        case .bullet(let text):
            HStack(alignment: .firstTextBaseline, spacing: SettingsMetrics.rowSpacing) {
                Circle()
                    .fill(FlashStyle.textPrimary)
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
                Text(NotesLine.inline(text))
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        case .text(let text):
            Text(NotesLine.inline(text))
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
        case .blank:
            Spacer().frame(height: SettingsMetrics.notesBlank)
        }
    }
}
