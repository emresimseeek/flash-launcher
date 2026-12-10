import AppKit
import FlashCore
import SwiftUI

/// The Stitch 320 pt smoked-obsidian Menu Bar Extra popover.
public struct MenuContent: View {
    let model: AppModel
    let actions: MenuActions
    @Environment(\.dismiss) private var dismiss
    @State private var copiedClip = false
    @State private var hoveredRow: String?
    @State private var hoveredPause = false
    @State private var hoveredPrefs = false
    @State private var hoveredQuit = false

    public init(model: AppModel, actions: MenuActions) {
        self.model = model
        self.actions = actions
    }

    private var isDark: Bool { true }

    public var body: some View {
        let shape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cornerRadius, style: .continuous)
        ZStack {
            shape.fill(FlashStyle.onboardingWindowFill(dark: isDark))

            VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.sectionSpacing) {
                if model.releaseChannel.isNightly {
                    nightlyHeaderBanner
                }

                if let ready = model.updateState.readyUpdate {
                    updateReadyCard(ready)
                }

                if let timer = model.activeTimer {
                    activeTimerCard(timer)
                }

                quickCommandsSection

                if hasAlertsOrDeveloperSection {
                    alertsAndDeveloperSection
                }

                if let clip = model.latestClipboardText, !clip.isEmpty {
                    latestClipboardCard(clip)
                }

                footerBar
            }
            .padding(MenuBarPopoverMetrics.outerPadding)

            shape
                .strokeBorder(FlashStyle.onboardingWindowBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                .allowsHitTesting(false)

            OnboardingBeamBorder(
                cornerRadius: MenuBarPopoverMetrics.cornerRadius,
                duration: OnboardingMetrics.windowBeamDuration,
                isDark: isDark,
                intense: false
            )
            .allowsHitTesting(false)
        }
        .frame(width: MenuBarPopoverMetrics.width)
        .clipShape(shape)
        .foregroundStyle(FlashStyle.textPrimary)
        .preferredColorScheme(.dark)
        .onAppear {
            actions.refreshMicMute()
        }
    }

    // MARK: Nightly Banner & Update Ready Card

    private var nightlyHeaderBanner: some View {
        let pillShape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.rowRadius, style: .continuous)
        return HStack(spacing: MenuBarPopoverMetrics.dotGap) {
            Circle()
                .fill(FlashStyle.onboardingWaitingColor(dark: isDark))
                .frame(width: MenuBarPopoverMetrics.dotSize, height: MenuBarPopoverMetrics.dotSize)
            Text("Flash Nightly")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.onboardingWaitingColor(dark: isDark))
            if let commit = model.buildCommit {
                Text(commit)
                    .font(FlashTextStyle.onboardingBadgeMono)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)
            Text("Pre-release")
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textTertiary)
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardPadX)
        .padding(.vertical, MenuBarPopoverMetrics.pillPadY)
        .background(pillShape.fill(FlashStyle.onboardingWaitingFill(dark: isDark)))
        .overlay(
            pillShape.strokeBorder(
                FlashStyle.onboardingWaitingBorder(dark: isDark),
                lineWidth: PageMetrics.dividerWidth)
        )
    }

    private func updateReadyCard(_ update: ReadyUpdate) -> some View {
        let cardShape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cardRadius, style: .continuous)
        let pillShape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.rowRadius, style: .continuous)
        return HStack(spacing: MenuBarPopoverMetrics.sectionSpacing) {
            HStack(spacing: MenuBarPopoverMetrics.dotGap) {
                Circle()
                    .fill(FlashStyle.onboardingGrantedColor(dark: isDark))
                    .frame(width: MenuBarPopoverMetrics.dotSize, height: MenuBarPopoverMetrics.dotSize)
                VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.textStackGap) {
                    Text("Update ready")
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(update.shortLabel)
                        .font(FlashTextStyle.onboardingBadgeMono)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)
            if !update.releaseNotes.isEmpty {
                Button {
                    dismiss()
                    actions.openUpdateNotes()
                } label: {
                    Text("Notes")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
            Button {
                dismiss()
                actions.installUpdate()
            } label: {
                Text("Install & Restart")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.onboardingGrantedColor(dark: isDark))
                    .padding(.horizontal, MenuBarPopoverMetrics.pillPadX)
                    .padding(.vertical, MenuBarPopoverMetrics.pillPadY)
                    .background(pillShape.fill(FlashStyle.onboardingGrantedIconFill(dark: isDark)))
                    .overlay(
                        pillShape.strokeBorder(
                            FlashStyle.onboardingGrantedBorder(dark: isDark),
                            lineWidth: PageMetrics.dividerWidth)
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardPadX)
        .padding(.vertical, MenuBarPopoverMetrics.cardPadY)
        .background(cardShape.fill(FlashStyle.menuBarCardFill(dark: isDark)))
        .overlay(
            cardShape.strokeBorder(
                FlashStyle.onboardingGrantedBorder(dark: isDark),
                lineWidth: PageMetrics.dividerWidth)
        )
    }

    // MARK: Active Timer Mini-Card

    private func activeTimerCard(_ timer: MenuTimerSnapshot) -> some View {
        let cardShape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cardRadius, style: .continuous)
        let pillShape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.rowRadius, style: .continuous)
        return HStack(spacing: MenuBarPopoverMetrics.sectionSpacing) {
            HStack(spacing: MenuBarPopoverMetrics.dotGap) {
                Circle()
                    .fill(timer.isRunning ? FlashStyle.stitchGrantedInk(dark: isDark) : FlashStyle.textTertiary)
                    .frame(width: MenuBarPopoverMetrics.dotSize, height: MenuBarPopoverMetrics.dotSize)
                VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.textStackGap) {
                    Text(timer.title)
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(timer.remainingText)
                        .font(FlashTextStyle.onboardingBadgeMono)
                        .monospacedDigit()
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)
            Button {
                actions.toggleActiveTimer(timer.id)
            } label: {
                Text(timer.primaryVerb)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .padding(.horizontal, MenuBarPopoverMetrics.pillPadX)
                    .padding(.vertical, MenuBarPopoverMetrics.pillPadY)
                    .background(
                        pillShape.fill(FlashStyle.menuBarActionPillFill(dark: isDark, hovered: hoveredPause))
                    )
                    .overlay(
                        pillShape.strokeBorder(
                            FlashStyle.onboardingCardBorder(dark: isDark, selected: true),
                            lineWidth: PageMetrics.dividerWidth
                        )
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .onHover { hoveredPause = $0 }
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardPadX)
        .padding(.vertical, MenuBarPopoverMetrics.cardPadY)
        .background(cardShape.fill(FlashStyle.menuBarCardFill(dark: isDark)))
        .overlay(
            cardShape.strokeBorder(
                FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                lineWidth: PageMetrics.dividerWidth
            )
        )
    }

    // MARK: Quick Commands

    private var quickCommandsSection: some View {
        VStack(spacing: MenuBarPopoverMetrics.rowSpacing) {
            quickCommandRow(
                id: "open",
                title: "Open Flash",
                shortcut: model.hotkeyDisplay ?? "⌥ Space",
                isPrimary: true
            ) {
                dismiss()
                actions.open()
            }
            quickCommandRow(
                id: "clipboard",
                title: "Clipboard History",
                shortcut: model.menuShortcuts.clipboard,
                isPrimary: false
            ) {
                dismiss()
                actions.openScope("clipboard")
            }
            quickCommandRow(
                id: "files",
                title: "Search Files",
                shortcut: model.menuShortcuts.files,
                isPrimary: false
            ) {
                dismiss()
                actions.openScope("files")
            }
            quickCommandRow(
                id: "quicklinks",
                title: "Quicklinks",
                shortcut: model.menuShortcuts.quicklinks,
                isPrimary: false
            ) {
                dismiss()
                actions.openScope("quicklinks")
            }
        }
    }

    private func quickCommandRow(
        id: String,
        title: String,
        shortcut: String?,
        isPrimary: Bool,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.rowRadius, style: .continuous)
        let isHovered = hoveredRow == id
        let fill: Color =
            if isPrimary {
                FlashStyle.menuBarPrimaryRowFill(dark: isDark)
            } else if isHovered {
                FlashStyle.menuBarHoverFill(dark: isDark)
            } else {
                .clear
            }
        return Button(action: action) {
            HStack {
                Text(title)
                    .font(isPrimary ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)
                if let shortcut, !shortcut.isEmpty {
                    Text(shortcut)
                        .font(FlashTextStyle.onboardingBadgeMono)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
            }
            .padding(.horizontal, MenuBarPopoverMetrics.rowPadX)
            .padding(.vertical, MenuBarPopoverMetrics.rowPadY)
            .contentShape(shape)
            .background(shape.fill(fill))
            .overlay(
                shape.strokeBorder(
                    isPrimary ? FlashStyle.onboardingCardBorder(dark: isDark, selected: false) : .clear,
                    lineWidth: PageMetrics.dividerWidth
                )
            )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { hovering in
            hoveredRow = hovering ? id : (hoveredRow == id ? nil : hoveredRow)
        }
    }

    // MARK: Alerts & Developer Items (shown only when present)

    private var secondaryMenuItems: [MenuItem] {
        model.menuItems.filter { item in
            switch item {
            case .open, .expandSnippets, .welcome, .settings, .openLogFolder, .quit:
                return false
            case .permission, .filesAccess, .automation, .accountAttention, .localPlugins, .status, .note:
                return true
            }
        }
    }

    private var hasAlertsOrDeveloperSection: Bool {
        !secondaryMenuItems.isEmpty
    }

    private var alertsAndDeveloperSection: some View {
        let shape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cardRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.rowSpacing) {
            ForEach(Array(secondaryMenuItems.enumerated()), id: \.offset) { _, item in
                secondaryRow(item)
            }
        }
        .padding(.horizontal, MenuBarPopoverMetrics.rowPadX)
        .padding(.vertical, MenuBarPopoverMetrics.rowPadY)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(shape.fill(FlashStyle.menuBarCardFill(dark: isDark)))
        .overlay(
            shape.strokeBorder(
                FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                lineWidth: PageMetrics.dividerWidth
            )
        )
    }

    @ViewBuilder
    private func secondaryRow(_ item: MenuItem) -> some View {
        switch item {
        case .permission(let text):
            alertButton(text) {
                dismiss()
                actions.permission()
            }
        case .filesAccess(let text):
            alertButton(text) {
                dismiss()
                actions.filesSettings()
            }
        case .automation(let text):
            alertButton(text) {
                dismiss()
                actions.appActionsSettings()
            }
        case .accountAttention:
            alertButton(item.title) {
                dismiss()
                actions.accountSettings()
            }
        case .localPlugins(let plugins):
            Menu(item.title) {
                Button("Install Folder…") {
                    dismiss()
                    actions.installPlugin()
                }
                Button("Install from Git…") {
                    dismiss()
                    actions.installGitPlugin()
                }
                Button("Install flash CLI…") {
                    dismiss()
                    actions.installCli()
                }
                if !plugins.isEmpty {
                    Divider()
                    ForEach(Array(plugins.enumerated()), id: \.offset) { _, plugin in
                        let label =
                            plugin.name.isEmpty ? (plugin.id.isEmpty ? plugin.folder : plugin.id) : plugin.name
                        if !plugin.id.isEmpty {
                            Toggle(
                                label,
                                isOn: Binding(
                                    get: { plugin.state != .off && plugin.state != .crashed },
                                    set: { actions.setPluginEnabled(plugin.id, $0) }))
                        } else {
                            Text(label)
                        }
                    }
                    let removable = Self.removablePlugins(plugins)
                    if !removable.isEmpty {
                        Divider()
                        ForEach(removable, id: \.id) { plugin in
                            let label = plugin.name.isEmpty ? plugin.id : plugin.name
                            Button("Remove \(label)…") {
                                dismiss()
                                actions.removePlugin(plugin.id)
                            }
                        }
                    }
                }
            }
            .menuStyle(.borderlessButton)
            .font(FlashTextStyle.onboardingBadge)
            .foregroundStyle(FlashStyle.textPrimary)
        case .status(let text), .note(let text):
            Text(text)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(FlashStyle.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        default:
            EmptyView()
        }
    }

    private func alertButton(_ text: String, action: @escaping @MainActor () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: MenuBarPopoverMetrics.shortcutGap) {
                Text(text)
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .multilineTextAlignment(.leading)
                Spacer(minLength: MenuBarPopoverMetrics.shortcutGap)
                Image(systemName: "chevron.right")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(StitchPlainButtonStyle())
    }

    // MARK: Latest Clipboard Preview

    private func latestClipboardCard(_ clip: String) -> some View {
        let shape = RoundedRectangle(cornerRadius: MenuBarPopoverMetrics.cardRadius, style: .continuous)
        let preview = Self.singleLinePreview(clip)
        return HStack(spacing: MenuBarPopoverMetrics.sectionSpacing) {
            VStack(alignment: .leading, spacing: MenuBarPopoverMetrics.textStackGap) {
                Text("Latest Clipboard")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(FlashStyle.textSecondary)
                Text(preview)
                    .font(FlashTextStyle.onboardingCaptionMono)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)
            Button {
                actions.copyLatestClipboard(clip)
                copiedClip = true
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(MenuBarPopoverMetrics.copiedResetMs))
                    copiedClip = false
                }
            } label: {
                Text(copiedClip ? "Copied" : "Copy")
                    .font(FlashTextStyle.onboardingBadge)
                    .foregroundStyle(
                        copiedClip
                            ? FlashStyle.stitchGrantedInk(dark: isDark)
                            : FlashStyle.textSecondary
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
        }
        .padding(.horizontal, MenuBarPopoverMetrics.cardPadX)
        .padding(.vertical, MenuBarPopoverMetrics.clipPadY)
        .background(shape.fill(FlashStyle.menuBarClipFill(dark: isDark)))
        .overlay(
            shape.strokeBorder(
                FlashStyle.onboardingCardBorder(dark: isDark, selected: false),
                lineWidth: PageMetrics.dividerWidth
            )
        )
    }

    // MARK: Footer Controls

    private var footerBar: some View {
        VStack(spacing: MenuBarPopoverMetrics.footerPadTop) {
            Rectangle()
                .fill(FlashStyle.onboardingCardBorder(dark: isDark, selected: false))
                .frame(height: PageMetrics.dividerWidth)

            HStack(spacing: MenuBarPopoverMetrics.sectionSpacing) {
                Button {
                    dismiss()
                    actions.settings()
                } label: {
                    HStack(spacing: MenuBarPopoverMetrics.shortcutGap) {
                        Text("Preferences…")
                            .font(FlashTextStyle.onboardingCaption)
                        Text("⌘ ,")
                            .font(FlashTextStyle.onboardingBadgeMono)
                    }
                    .foregroundStyle(hoveredPrefs ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .onHover { hoveredPrefs = $0 }

                Menu {
                    moreOptionsMenuItems(dismiss: dismiss)
                } label: {
                    Image(systemName: "ellipsis")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .accessibilityLabel("More Options")

                Spacer(minLength: MenuBarPopoverMetrics.sectionSpacing)

                Button {
                    dismiss()
                    actions.quit()
                } label: {
                    HStack(spacing: MenuBarPopoverMetrics.shortcutGap) {
                        Text("Quit")
                            .font(FlashTextStyle.onboardingCaption)
                        Text("⌘ Q")
                            .font(FlashTextStyle.onboardingBadgeMono)
                    }
                    .foregroundStyle(
                        hoveredQuit ? FlashStyle.stitchDangerHover(dark: isDark) : FlashStyle.textSecondary
                    )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .onHover { hoveredQuit = $0 }
            }
            .padding(.horizontal, MenuBarPopoverMetrics.footerPadX)
        }
    }

    static func singleLinePreview(_ text: String) -> String {
        let compact = text.split(whereSeparator: \.isNewline).joined(separator: " ")
        if compact.count <= MenuBarPopoverMetrics.previewMaxChars {
            return compact
        }
        return String(compact.prefix(MenuBarPopoverMetrics.previewMaxChars))
    }

    /// Plugins that can be removed from the menu: excludes loading entries (empty id) and
    /// duplicates, so `ForEach` never sees duplicate ids.
    static func removablePlugins(_ plugins: [InstalledPlugin]) -> [InstalledPlugin] {
        plugins.filter { !$0.id.isEmpty && $0.state != .duplicate }
    }
}
