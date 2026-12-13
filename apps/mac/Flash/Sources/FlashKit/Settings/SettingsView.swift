import AppKit
import FlashCore
import SwiftUI

/// Settings: one floating glass sidebar (traffic lights, account, core pages, every extension)
/// beside a detail pane with back / forward buttons, over the window's flat canvas.
public struct SettingsView: View {
    @Bindable var model: SettingsModel
    var onClose: (@MainActor () -> Void)?
    @State private var backStack: [SettingsPage] = []
    @State private var forwardStack: [SettingsPage] = []
    @State private var navigatingHistory = false

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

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

    public var body: some View {
        ZStack {
            // Opaque: the window itself is clear so its content can carry the rounder corner.
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)

            FlashStyle.settingsWindowFill(dark: isDark)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            HStack(spacing: 0) {
                SettingsSidebar(model: model, isDark: isDark)
                    .padding([.top, .leading, .bottom], SettingsSidebarMetrics.inset)

                VStack(spacing: 0) {
                    HStack {
                        SettingsNavCapsule(
                            canGoBack: !backStack.isEmpty, canGoForward: !forwardStack.isEmpty, isDark: isDark,
                            onBack: goBack, onForward: goForward)
                        Spacer(minLength: 0)
                    }
                    .padding(.leading, SettingsSidebarMetrics.navCapsuleLeading)
                    .padding(.trailing, SettingsSidebarMetrics.detailPadH)
                    .frame(height: SettingsSidebarMetrics.detailHeaderHeight)

                    pageBody
                        .padding(.horizontal, SettingsSidebarMetrics.detailPadH)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        // With the unified toolbar a scroll view reaches up under it; clipping keeps
                        // scrolled rows below the back / forward capsule.
                        .clipped()
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .ignoresSafeArea()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        // The empty unified toolbar only places the traffic lights; its glass band must not fade
        // in over the sidebar card when a page scrolls.
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .onChange(of: model.page) { previous, _ in
            if navigatingHistory {
                navigatingHistory = false
            } else {
                backStack.append(previous)
                forwardStack.removeAll()
            }
        }
        .flashThemed()
        .onExitCommand {
            if model.recordingTarget == nil {
                closeWindow()
            } else {
                model.windowWillGoAway()
            }
        }
    }

    @ViewBuilder
    private var pageBody: some View {
        switch model.page {
        case .general:
            StitchGeneralTab(model: model, isDark: isDark)
        case .commands:
            StitchShortcutsTab(model: model, isDark: isDark)
        case .account:
            StitchAccountTab(model: model.account, backupSync: model.backupSync, isDark: isDark)
        case .advanced:
            StitchAdvancedTab(model: model, isDark: isDark)
        case .importExport:
            StitchImportExportTab(
                model: model.importExport, migrator: model.migrator, backupSync: model.backupSync, isDark: isDark)
        case .search, .clipboard, .snippets, .quicklinks, .files, .windowManagement, .timers, .calendar,
            .widgets, .dictation, .ai, .mcpHub, .browserExtension, .themeStudio, .fallbacks, .integrations, .plugins,
            .appActions:
            StitchExtensionsTab(model: model, isDark: isDark)
        }
    }

    private func goBack() {
        guard let target = backStack.popLast() else { return }
        forwardStack.append(model.page)
        navigatingHistory = target != model.page
        model.page = target
    }

    private func goForward() {
        guard let target = forwardStack.popLast() else { return }
        backStack.append(model.page)
        navigatingHistory = target != model.page
        model.page = target
    }
}

/// Clean scrollable Obsidian Dark Stitch container used by sub-pages inside the Extensions right pane.
struct SettingsPageLayout<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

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
        StitchRecorderPill(
            model: model, control: control, combo: combo, identifier: identifier,
            isDark: FlashThemeStore.shared.isDarkTheme)
    }
}
