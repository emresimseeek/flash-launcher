import AppKit
import FlashCore
import SwiftUI

/// The five top-level Stitch Settings tabs (`General | Extensions | Shortcuts | Account | Advanced`).
private enum SettingsTab: String, CaseIterable, Identifiable {
    case general = "General"
    case extensions = "Extensions"
    case shortcuts = "Shortcuts"
    case account = "Account"
    case advanced = "Advanced"

    var id: String { rawValue }

    var primaryPage: SettingsPage {
        switch self {
        case .general: .general
        case .extensions: .clipboard
        case .shortcuts: .commands
        case .account: .account
        case .advanced: .advanced
        }
    }

    static func tab(for page: SettingsPage) -> SettingsTab {
        switch page {
        case .general:
            .general
        case .search, .clipboard, .snippets, .quicklinks, .files, .windowManagement, .timers,
            .calendar, .fallbacks, .integrations, .plugins, .appActions:
            .extensions
        case .commands:
            .shortcuts
        case .account:
            .account
        case .advanced, .importExport:
            .advanced
        }
    }
}

/// Borderless Stitch smoked-obsidian / warm-cream Settings window with centered 5-tab
/// navigation bar, tab-specific layouts (sidebar only inside Extensions), and floating Done capsule.
public struct SettingsView: View {
    @Bindable var model: SettingsModel
    var onClose: (@MainActor () -> Void)?

    public init(model: SettingsModel, onClose: (@MainActor () -> Void)? = nil) {
        self.model = model
        self.onClose = onClose
    }

    private func closeWindow() {
        if let onClose {
            onClose()
        } else {
            NSApp.keyWindow?.close()
        }
    }

    private var activeTab: SettingsTab {
        SettingsTab.tab(for: model.page)
    }

    private var appVersion: String {
        let short = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        return "Flash v\(short ?? SettingsMetrics.fallbackVersion)"
    }

    private var headerIcon: NSImage? {
        AppBrandIcon.image()
    }

    public var body: some View {
        StitchWindowShell(width: SettingsMetrics.width, height: SettingsMetrics.height) { isDark in
            VStack(spacing: 0) {
                headerBar(isDark: isDark)
                StitchDivider(isDark: isDark)

                tabBody(isDark: isDark)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)

                footerBar(isDark: isDark)
            }
            .padding(.horizontal, SettingsMetrics.windowPadH)
            .padding(.vertical, SettingsMetrics.windowPadV)
        }
        .onExitCommand {
            if model.recordingTarget == nil {
                closeWindow()
            } else {
                model.windowWillGoAway()
            }
        }
    }

    private func headerBar(isDark: Bool) -> some View {
        HStack(spacing: SettingsMetrics.sheetSpacing) {
            HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                if let icon = headerIcon {
                    Image(nsImage: icon)
                        .resizable()
                        .scaledToFit()
                        .frame(width: SettingsMetrics.headerBrandMark, height: SettingsMetrics.headerBrandMark)
                }
                Text("Settings")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
            }

            Spacer(minLength: 0)

            HStack(spacing: SettingsMetrics.sidebarRowGap) {
                ForEach(SettingsTab.allCases) { tab in
                    let isSelected = activeTab == tab
                    Button {
                        selectTab(tab)
                    } label: {
                        Text(tab.rawValue)
                            .font(
                                isSelected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption
                            )
                            .foregroundStyle(isSelected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                            .padding(.horizontal, SettingsMetrics.tabPadH)
                            .padding(.vertical, SettingsMetrics.tabPadV)
                            .background(
                                Capsule()
                                    .fill(
                                        isSelected
                                            ? FlashStyle.onboardingCardFill(dark: isDark, selected: true)
                                            : FlashStyle.clear
                                    )
                                    .overlay(
                                        Capsule().strokeBorder(
                                            isSelected
                                                ? FlashStyle.onboardingCapsuleBorder(dark: isDark) : FlashStyle.clear,
                                            lineWidth: PageMetrics.dividerWidth)
                                    )
                            )
                            .contentShape(Capsule())
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.settings.tab.\(tab.rawValue.lowercased())")
                }
            }
            .padding(SettingsMetrics.tabBarPadding)
            .background(
                Capsule()
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: false))
                    .overlay(
                        Capsule().strokeBorder(
                            FlashStyle.onboardingDivider(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
            )

            Spacer(minLength: 0)

            StitchKeycapBadge(text: "\u{2318} ,", isDark: isDark, muted: true)
        }
        .padding(.bottom, SettingsMetrics.cardPadH)
    }

    @ViewBuilder
    private func tabBody(isDark: Bool) -> some View {
        switch activeTab {
        case .general:
            StitchGeneralTab(model: model, isDark: isDark)
        case .extensions:
            StitchExtensionsTab(model: model, isDark: isDark)
        case .shortcuts:
            StitchShortcutsTab(model: model, isDark: isDark)
        case .account:
            StitchAccountTab(model: model.account, isDark: isDark)
        case .advanced:
            StitchAdvancedTab(model: model, isDark: isDark)
        }
    }

    private func footerBar(isDark: Bool) -> some View {
        HStack(alignment: .center) {
            Text(appVersion)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(.leading, OnboardingMetrics.tinyGap)

            Spacer(minLength: 0)

            HStack(spacing: OnboardingMetrics.tinyGap) {
                StitchInvertedButton(title: "Done", keycap: "Esc", identifier: "flash.settings.done") {
                    closeWindow()
                }
                .keyboardShortcut(.cancelAction)
            }
            .padding(SettingsMetrics.capsulePad)
            .background(
                Capsule()
                    .fill(FlashStyle.onboardingCapsuleFill(dark: isDark))
                    .overlay(
                        Capsule().strokeBorder(
                            FlashStyle.onboardingCapsuleBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
                    .shadow(
                        color: FlashStyle.onboardingCardShadow(dark: isDark),
                        radius: SettingsMetrics.capsuleShadowRadius,
                        y: SettingsMetrics.capsuleShadowY)
            )
        }
        .frame(height: SettingsMetrics.footerHeight)
    }

    private func selectTab(_ tab: SettingsTab) {
        if tab == .account || model.visiblePages.contains(tab.primaryPage) {
            model.page = tab.primaryPage
        } else if let first = model.visiblePages.first(where: { SettingsTab.tab(for: $0) == tab }) {
            model.page = first
        }
    }
}

/// Clean scrollable Obsidian Dark Stitch container used by sub-pages inside the Extensions right pane.
struct SettingsPageLayout<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    private var isDark: Bool { true }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: SettingsMetrics.cardGap) {
                content
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.bottom, SettingsMetrics.cardPadV)
        }
        .toggleStyle(StitchToggleStyle(isDark: isDark))
        .buttonStyle(StitchSecondaryButtonStyle(isDark: isDark))
        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
    }
}

/// A control's own error or warning line.
struct ControlNote: View {
    let error: String?
    let warning: String?

    var body: some View {
        if let error {
            Text(error).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
        } else if let warning {
            Text(warning).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
        }
    }
}

/// The button that shows a shortcut and records a new one when pressed.
struct RecorderButton: View {
    @Bindable var model: SettingsModel
    let control: SettingsControl
    let combo: String?
    let identifier: String

    var body: some View {
        StitchRecorderPill(model: model, control: control, combo: combo, identifier: identifier, isDark: true)
    }
}
