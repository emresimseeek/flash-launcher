import SwiftUI

/// Hyper Key card on the Shortcuts tab: the switch, the tap action, the modifier set and live
/// diagnostics with a Restart button.
struct HyperKeySettingsSection: View {
    @Bindable var ergonomics: ErgonomicsSettingsModel
    let isDark: Bool
    @State private var showsDiagnostics = false

    var body: some View {
        StitchGlassCard(isDark: isDark) {
            StitchSettingRow(
                "Hyper Key", subtitle: "Hold Caps Lock to press \u{2303}\u{2325}\u{21E7}\u{2318} (shown as \u{2726})"
            ) {
                StitchToggle(
                    isOn: Binding(get: { ergonomics.hyperEnabled }, set: { ergonomics.setHyperEnabled($0) }),
                    isDark: isDark, identifier: "flash.settings.hyperkey.enabled")
            }
            if ergonomics.hyperEnabled {
                StitchDivider(isDark: isDark)
                StitchMenuPicker(
                    "Quick Press", subtitle: "What Caps Lock does when tapped alone",
                    options: [
                        (value: HyperTapAction.escape, label: "Escape"),
                        (value: HyperTapAction.capsLock, label: "Caps Lock"),
                        (value: HyperTapAction.none, label: "Nothing"),
                    ],
                    selection: Binding(get: { ergonomics.hyperTapAction }, set: { ergonomics.setHyperTapAction($0) }),
                    identifier: "flash.settings.hyperkey.tapAction"
                )
                .stitchRowInset()
                StitchDivider(isDark: isDark)
                StitchSettingRow("Include Shift", subtitle: "Off sends \u{2303}\u{2325}\u{2318} only", compact: true) {
                    StitchToggle(
                        isOn: Binding(
                            get: { ergonomics.hyperIncludeShift }, set: { ergonomics.setHyperIncludeShift($0) }),
                        isDark: isDark, identifier: "flash.settings.hyperkey.includeShift")
                }
                StitchDivider(isDark: isDark)
                diagnosticsRows
            }
            StitchSettingsNote(error: ergonomics.errorText, warning: nil)
        }
    }

    @ViewBuilder
    private var diagnosticsRows: some View {
        let diagnostics = ergonomics.hyperDiagnostics
        StitchSettingRow("Diagnostics", subtitle: diagnostics.problem ?? "Hyper Key is working", compact: true) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                StitchPillButton(
                    title: showsDiagnostics ? "Hide" : "Details", isDark: isDark,
                    identifier: "flash.settings.hyperkey.details"
                ) {
                    showsDiagnostics.toggle()
                }
                StitchPillButton(title: "Restart", isDark: isDark, identifier: "flash.settings.hyperkey.restart") {
                    ergonomics.restartHyperKey()
                }
            }
        }
        if showsDiagnostics {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                HyperStatusPill(title: "Accessibility", isGood: diagnostics.isAccessibilityGranted)
                HyperStatusPill(title: "Key Listener", isGood: diagnostics.isEventTapActive)
                HyperStatusPill(title: "Secure Input", isGood: !diagnostics.isSecureInputActive)
                HyperStatusPill(title: "No Other Remapper", isGood: !diagnostics.karabinerDetected)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SettingsMetrics.cardPadH)
            .padding(.bottom, SettingsMetrics.cardCompactPadV)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("flash.settings.hyperkey.diagnostics")
        }
    }
}

/// One green or red status capsule.
private struct HyperStatusPill: View {
    let title: String
    let isGood: Bool

    var body: some View {
        HStack(spacing: OnboardingMetrics.tinyGap) {
            Image(systemName: isGood ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                .foregroundStyle(isGood ? FlashStyle.statusSuccess : FlashStyle.statusWarning)
            Text(title)
                .foregroundStyle(FlashStyle.textSecondary)
        }
        .font(FlashTextStyle.settingsCaption)
        .padding(.horizontal, SettingsMetrics.segmentedItemPadH)
        .padding(.vertical, SettingsMetrics.segmentedItemPadV)
        .background(Capsule().fill(FlashStyle.fillControl))
        .accessibilityElement(children: .combine)
        .accessibilityValue(isGood ? "OK" : "Needs attention")
    }
}
