import FlashCore
import SwiftUI

/// Stitch Plugin Security Review sheet (`500 x 420`). Intentionally has no `.defaultAction` on the
/// confirm button so pressing Return cannot approve a plugin by accident.
struct PluginReviewSheet: View {
    let presentation: PluginReviewPresentation
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        StitchWindowShell(
            width: SettingsMetrics.reviewWidth, height: SettingsMetrics.reviewHeight, showSheen: false
        ) { isDark in
            VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
                HStack(alignment: .top, spacing: SettingsMetrics.cardPadV) {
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
                        Image(systemName: "checkmark.shield")
                            .font(FlashTextStyle.onboardingPermGlyph)
                            .foregroundStyle(FlashStyle.textPrimary)
                    }
                    .frame(width: SettingsMetrics.moduleIconBox, height: SettingsMetrics.moduleIconBox)

                    VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                        Text(presentation.title)
                            .font(FlashTextStyle.onboardingCardTitle)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .accessibilityIdentifier("flash.plugins.review.title")
                        Text("Review requested capabilities before installing.")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                }

                StitchGlassCard(isDark: isDark) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text("Requested Capabilities")
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .padding(.horizontal, SettingsMetrics.cardPadH)
                            .padding(.top, SettingsMetrics.cardPadV)
                            .padding(.bottom, SettingsMetrics.rowSpacing)

                        ScrollView(.vertical, showsIndicators: false) {
                            VStack(alignment: .leading, spacing: 0) {
                                ForEach(Array(visibleItems.enumerated()), id: \.offset) { idx, item in
                                    ReviewItemRow(item: item)
                                        .padding(.horizontal, SettingsMetrics.cardPadH)
                                        .padding(.vertical, SettingsMetrics.rowSpacing)
                                    if idx + 1 < visibleItems.count {
                                        StitchDivider(isDark: isDark)
                                            .padding(.horizontal, SettingsMetrics.cardPadH)
                                    }
                                }
                            }
                        }
                    }
                }
                .frame(maxHeight: .infinity)

                if let error = presentation.error {
                    Text(error)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusDanger)
                        .accessibilityIdentifier("flash.plugins.review.error")
                }

                Text(
                    "Community plugins execute locally with your user privileges. Only install plugins from sources you trust."
                )
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textSecondary)

                HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                    Spacer(minLength: 0)
                    StitchInvertedButton(
                        title: "Cancel", keycap: nil, identifier: "flash.plugins.review.cancel", action: onCancel
                    )
                    .keyboardShortcut(.cancelAction)

                    StitchPillButton(
                        title: presentation.confirmLabel,
                        isDark: isDark,
                        isDisabled: presentation.isApproving || presentation.hash.isEmpty,
                        identifier: "flash.plugins.review.confirm",
                        action: onConfirm
                    )
                }
            }
            .padding(SettingsMetrics.sheetPaddingCompact)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.plugins.review")
    }

    private var visibleItems: [PluginReviewItem] {
        presentation.items.filter { $0.part != .title && $0.part != .hash && $0.part != .confirm }
    }
}

private struct ReviewItemRow: View {
    let item: PluginReviewItem

    var body: some View {
        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                if !item.label.isEmpty {
                    Text(item.label)
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                }
                Spacer(minLength: 0)
                if let badge = diffBadge {
                    Text(badge)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(
                            item.isWarning || item.isAdded ? FlashStyle.statusDanger : FlashStyle.textSecondary)
                }
            }
            Text(item.text)
                .font(item.part == .runsAs ? FlashTextStyle.onboardingCaption : FlashTextStyle.keycap)
                .foregroundStyle(item.isWarning ? FlashStyle.statusDanger : FlashStyle.textSecondary)
                .textSelection(.enabled)
        }
    }

    private var diffBadge: String? {
        if item.isAdded { return "Added" }
        if item.isRemoved { return "Removed" }
        if item.isChanged { return "Changed" }
        return nil
    }
}
