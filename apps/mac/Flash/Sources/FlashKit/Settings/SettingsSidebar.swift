import AppKit
import FlashCore
import SwiftUI

/// The single Settings sidebar: a floating glass pane holding the traffic lights, the account
/// row, the core pages in quiet neutral tiles, then every built-in extension and plugin in colour.
///
/// The core rows keep the `flash.settings.tab.*` identifiers the old top tab bar had, and the
/// extension rows keep `flash.settings.sidebar.*`, so drivers that press them still work.
struct SettingsSidebar: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    /// Core pages under the account row, with the identifier suffix of the old top tab.
    static let corePages: [(page: SettingsPage, tab: String, title: String)] = [
        (.general, "general", "General"),
        (.commands, "shortcuts", "Shortcuts"),
        (.advanced, "advanced", "Advanced"),
        (.importExport, "import-export", "Import & Export"),
    ]

    static let extensionPages: [SettingsPage] = [
        .search, .clipboard, .snippets, .quicklinks, .files, .windowManagement,
        .timers, .calendar, .widgets, .dictation, .ai, .mcpHub, .browserExtension, .themeStudio, .fallbacks,
        .integrations, .appActions, .plugins,
    ]

    private var visibleExtensions: [SettingsPage] {
        Self.extensionPages.filter { model.visiblePages.contains($0) }
    }

    private var selectedPage: SettingsPage { model.page }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.radius, style: .continuous)
        VStack(alignment: .leading, spacing: 0) {
            FlashStyle.clear.frame(height: SettingsSidebarMetrics.trafficLightClearance)
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: SettingsSidebarMetrics.rowGap) {
                    accountRow
                        .padding(.bottom, SettingsSidebarMetrics.accountBottomGap)
                    ForEach(Self.corePages, id: \.tab) { entry in
                        SettingsSidebarRow(
                            title: entry.title,
                            symbol: entry.page.symbol,
                            tone: nil,
                            icon: nil,
                            selected: selectedPage == entry.page,
                            isDark: isDark,
                            identifier: "flash.settings.tab.\(entry.tab)"
                        ) {
                            model.page = entry.page
                        }
                    }
                    FlashStyle.clear.frame(height: SettingsSidebarMetrics.groupGap - SettingsSidebarMetrics.rowGap)
                        .accessibilityHidden(true)
                    ForEach(visibleExtensions) { page in
                        SettingsSidebarRow(
                            title: page.rawValue,
                            symbol: page.symbol,
                            tone: .forSettingsPage(page),
                            icon: .forSettingsPage(page),
                            selected: selectedPage == page,
                            isDark: isDark,
                            identifier: "flash.settings.sidebar.\(page.axName)"
                        ) {
                            model.page = page
                        }
                    }
                }
                .padding(.horizontal, SettingsSidebarMetrics.padH)
                .padding(.bottom, SettingsSidebarMetrics.bottomPad)
            }
        }
        .frame(width: SettingsSidebarMetrics.width)
        .frame(maxHeight: .infinity, alignment: .top)
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.settingsSidebarRim(dark: isDark), lineWidth: PageMetrics.dividerWidth))
        .background(SettingsSidebarGlass(isDark: isDark))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.settings.sidebar")
    }

    private var accountRow: some View {
        let selected = selectedPage == .account
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.rowRadius, style: .continuous)
        return Button {
            model.page = .account
        } label: {
            HStack(spacing: SettingsSidebarMetrics.iconLabelGap) {
                SettingsAvatarOrb()
                VStack(alignment: .leading, spacing: SettingsSidebarMetrics.accountNameGap) {
                    Text("Flash Account")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text("Account")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SettingsSidebarMetrics.rowPadH)
            .frame(height: SettingsSidebarMetrics.accountHeight)
            .background(shape.fill(selected ? FlashStyle.settingsSidebarSelection(dark: isDark) : FlashStyle.clear))
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.settings.tab.account")
    }
}

/// The sidebar's real Liquid Glass: the same `NSGlassEffectView` the launcher stands on, concentric
/// with the window's corner, with a dark fill inside so it lands on the calibrated grey.
private struct SettingsSidebarGlass: NSViewRepresentable {
    /// Passed so a theme switch calls `updateNSView` and the fill is resolved again.
    let isDark: Bool

    func makeNSView(context: Context) -> GlassBackdropView {
        GlassBackdropView(
            cornerRadius: SettingsSidebarMetrics.radius, fill: { FlashStyle.settingsSidebarGlassFill(for: $0) })
    }

    func updateNSView(_ view: GlassBackdropView, context: Context) {
        view.applyColors()
    }
}

/// One sidebar row: a 20 pt squircle icon (neutral for core pages, coloured for extensions) and
/// a Regular 13 pt label.
private struct SettingsSidebarRow: View {
    let title: String
    let symbol: String
    let tone: FlashIconTone?
    /// The extension's layered icon, shared with the launcher; nil keeps the symbol tile.
    let icon: FlashCommandIcon?
    let selected: Bool
    let isDark: Bool
    let identifier: String
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.rowRadius, style: .continuous)
        Button(action: action) {
            HStack(spacing: SettingsSidebarMetrics.iconLabelGap) {
                if let icon {
                    FlashCommandIconView(icon: icon, size: SettingsSidebarMetrics.iconSize)
                } else if let tone {
                    FlashSquircleIcon(
                        systemName: symbol, tone: tone, size: SettingsSidebarMetrics.iconSize,
                        cornerRadius: SettingsSidebarMetrics.iconRadius)
                } else {
                    SettingsMonoIcon(systemName: symbol, isDark: isDark)
                }
                Text(title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, SettingsSidebarMetrics.rowPadH)
            .frame(height: SettingsSidebarMetrics.rowHeight)
            .background(
                shape.fill(
                    selected
                        ? FlashStyle.settingsSidebarSelection(dark: isDark)
                        : (hovered ? FlashStyle.settingsSidebarHover(dark: isDark) : FlashStyle.clear))
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { hovered = $0 }
        .accessibilityIdentifier(identifier)
    }
}

/// The detail pane's back / forward capsule, level with the traffic lights.
struct SettingsNavCapsule: View {
    let canGoBack: Bool
    let canGoForward: Bool
    let isDark: Bool
    let onBack: () -> Void
    let onForward: () -> Void

    var body: some View {
        let shape = Capsule(style: .continuous)
        HStack(spacing: 0) {
            navButton("chevron.left", enabled: canGoBack, label: "Back", action: onBack)
            Rectangle()
                .fill(FlashStyle.settingsSidebarBorder(dark: isDark))
                .frame(width: PageMetrics.dividerWidth, height: SettingsSidebarMetrics.navDividerHeight)
            navButton("chevron.right", enabled: canGoForward, label: "Forward", action: onForward)
        }
        .frame(height: SettingsSidebarMetrics.navCapsuleHeight)
        .background(shape.fill(FlashStyle.settingsNavCapsuleFill(dark: isDark)))
        .overlay(
            shape.strokeBorder(FlashStyle.settingsSidebarBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth))
    }

    private func navButton(_ symbol: String, enabled: Bool, label: String, action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.settingsNavGlyph)
                .foregroundStyle(enabled ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                .frame(width: SettingsSidebarMetrics.navButtonWidth, height: SettingsSidebarMetrics.navCapsuleHeight)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(!enabled)
        .accessibilityLabel(label)
    }
}
