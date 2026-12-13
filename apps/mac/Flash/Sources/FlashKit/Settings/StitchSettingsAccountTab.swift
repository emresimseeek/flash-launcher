import AppKit
import FlashCore
import SwiftUI

/// Account: the profile card, then Cloud Sync (its switch, a switch per synced category, status,
/// usage and actions) beside This Mac. The sync sheets live here, since the switch only asks for them.
struct StitchAccountTab: View {
    @Bindable var model: AccountModel
    @Bindable var backupSync: BackupSyncSettingsModel
    let isDark: Bool

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(spacing: SettingsMetrics.cardGap) {
                StitchGlassCard(isDark: isDark) {
                    accountHeaderCard
                }

                if model.record.state == .signedIn, hasBanner {
                    StitchGlassCard(isDark: isDark) {
                        accountBanners
                    }
                }

                HStack(alignment: .top, spacing: SettingsMetrics.sheetSpacing) {
                    StitchGlassCard(isDark: isDark) {
                        cloudSyncCard
                    }
                    .frame(maxWidth: .infinity)

                    StitchGlassCard(isDark: isDark) {
                        devicesCard
                    }
                    .frame(maxWidth: .infinity)
                }

                StitchGlassCard(isDark: isDark) {
                    CloudSyncE2eeCard(model: backupSync, isDark: isDark)
                }
            }
            .frame(maxWidth: SettingsMetrics.accountMaxWidth)
            .frame(maxWidth: .infinity)
            .padding(.vertical, SettingsMetrics.cardPadV)
        }
        .onAppear { model.onAppear() }
        .accessibilityIdentifier("flash.settings.page.account")
        .sheet(isPresented: $model.showingEnableSyncSheet) {
            EnableSyncSheet(
                isE2eeEnabled: model.isE2eeEnabled || backupSync.cloudE2ee?.enabled == true,
                onTurnOn: { model.confirmEnableSync() },
                onCancel: { model.showingEnableSyncSheet = false }
            )
        }
        .sheet(isPresented: $model.showingConflictsSheet) {
            SyncConflictsSheet(model: model)
        }
        .sheet(isPresented: $model.showingEraseSyncSheet) {
            EraseSyncSheet(
                onErase: { model.confirmEraseSync() },
                onCancel: { model.showingEraseSyncSheet = false }
            )
        }
    }

    private var hasBanner: Bool {
        model.recoveryBannerText != nil || model.deletionBannerText != nil || model.emailChangeBannerText != nil
    }

    /// Account notices the server sends: a recovery or deletion in progress, or a changed email.
    private var accountBanners: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            if let banner = model.recoveryBannerText {
                HStack(alignment: .firstTextBaseline, spacing: SettingsMetrics.rowSpacing) {
                    Text(banner)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusDanger)
                    Spacer(minLength: 0)
                    StitchPillButton(title: "Not You?", isDark: isDark, identifier: "flash.account.notYou") {
                        model.openManageAccount()
                    }
                }
            }
            if let banner = model.deletionBannerText {
                Text(banner)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.statusDanger)
            }
            if let banner = model.emailChangeBannerText {
                Text(banner)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(SettingsMetrics.cardPadH)
    }

    @ViewBuilder private var accountHeaderCard: some View {
        HStack(spacing: SettingsMetrics.cardPadV) {
            ZStack {
                Circle()
                    .fill(FlashStyle.onboardingIconBoxFill(dark: isDark))
                    .overlay(
                        Circle().strokeBorder(
                            FlashStyle.onboardingIconBoxBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
                Image(systemName: "person.fill")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
            .frame(width: SettingsMetrics.avatarSize, height: SettingsMetrics.avatarSize)

            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                switch model.record.state {
                case .signedIn:
                    Text(model.record.email.isEmpty ? "Flash Account" : model.record.email)
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityIdentifier("flash.account.email")
                    Text(model.twoFactorText)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                case .awaitingApproval:
                    Text("Approve in browser: \(model.record.userCode)")
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .accessibilityIdentifier("flash.account.userCode")
                    Text(
                        [
                            "Check \(model.displayVerificationHost) and confirm this code.", model.codeExpiresText,
                        ].compactMap { $0 }.joined(separator: " ")
                    )
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                case .starting:
                    Text("Getting sign-in code\u{2026}")
                        .font(FlashTextStyle.onboardingCardTitle)
                case .signingOut:
                    Text("Signing out\u{2026}")
                        .font(FlashTextStyle.onboardingCardTitle)
                case .signedOut:
                    Text("Flash Account")
                        .font(FlashTextStyle.onboardingCardTitle)
                        .foregroundStyle(FlashStyle.textPrimary)
                    if model.isServerConfigured {
                        Text("Sign in to sync settings, snippets, and quicklinks. Flash works without one.")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                        if model.record.flags.contains(.developmentServer), !model.record.serverOrigin.isEmpty {
                            Text("Development server: \(model.record.serverOrigin)")
                                .font(FlashTextStyle.onboardingBadge)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .accessibilityIdentifier("flash.account.devServer")
                        }
                    } else {
                        Text("Everything stays on this Mac. Sign in only if you want to sync across devices.")
                            .font(FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    if let message = model.actionError ?? model.reasonText, !message.isEmpty {
                        Text(message)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.statusDanger)
                            .accessibilityIdentifier("flash.account.reason")
                    }
                }
            }

            Spacer(minLength: SettingsMetrics.rowSpacing)

            switch model.record.state {
            case .signedOut:
                if model.isServerConfigured {
                    StitchInvertedButton(title: "Sign In", keycap: nil, identifier: "flash.account.signIn") {
                        model.signIn()
                    }
                } else {
                    StitchKeycapBadge(text: "Local Only", isDark: isDark, muted: true)
                }
            case .signedIn:
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(title: "Manage\u{2026}", isDark: isDark, identifier: "flash.account.manage") {
                        model.openManageAccount()
                    }
                    StitchPillButton(title: "Sign Out", isDark: isDark, identifier: "flash.account.signOut") {
                        model.signOut()
                    }
                }
            case .awaitingApproval:
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "Open Browser", isDark: isDark, identifier: "flash.account.openBrowser"
                    ) {
                        model.openBrowserAgain()
                    }
                    StitchPillButton(title: "Copy Code", isDark: isDark, identifier: "flash.account.copyCode") {
                        model.copyCode()
                    }
                    StitchPillButton(title: "Cancel", isDark: isDark, identifier: "flash.account.cancel") {
                        model.signOut()
                    }
                }
            case .starting, .signingOut:
                StitchPillButton(title: "Cancel", isDark: isDark, identifier: "flash.account.cancel") {
                    model.signOut()
                }
            }
        }
        .padding(SettingsMetrics.cardPadH)
    }

    private var isSignedIn: Bool { model.record.state == .signedIn }

    private var cloudSyncCard: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
            HStack {
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text("Cloud Sync")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text(isSignedIn ? "Settings, snippets and quicklinks across your Macs" : "Sign in to sync")
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                // Sync needs an account, as the old Sync section showed it only when signed in.
                StitchToggle(
                    isOn: Binding(get: { model.isSyncEnabled }, set: { model.requestToggleSync($0) }),
                    isDark: isDark, identifier: "flash.account.syncToggle"
                )
                .disabled(!isSignedIn && !model.isSyncEnabled)
            }

            if model.isSyncEnabled {
                StitchDivider(isDark: isDark)
                VStack(spacing: SettingsMetrics.rowSpacing) {
                    syncCategoryRow(
                        "Settings & Shortcuts", key: "sync.settings", isOn: model.isSyncSettingsEnabled,
                        identifier: "flash.account.syncSettings")
                    syncCategoryRow(
                        "Snippets", key: "sync.snippets", isOn: model.isSyncSnippetsEnabled,
                        identifier: "flash.account.syncSnippets")
                    syncCategoryRow(
                        "Quicklinks", key: "sync.quicklinks", isOn: model.isSyncQuicklinksEnabled,
                        identifier: "flash.account.syncQuicklinks")
                    syncCategoryRow(
                        "Plugins & Features", key: "sync.plugins", isOn: model.isSyncPluginsEnabled,
                        identifier: "flash.account.syncPlugins")
                }
                StitchDivider(isDark: isDark)
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text(model.syncStatusText.isEmpty ? "Local only" : model.syncStatusText)
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(
                            model.syncRecord.reason == .none ? FlashStyle.textPrimary : FlashStyle.statusDanger
                        )
                        .accessibilityIdentifier("flash.account.syncStatus")
                    Text(model.syncUsageText)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .accessibilityIdentifier("flash.account.syncUsage")
                    if let tooLarge = model.syncTooLargeText {
                        Text(tooLarge)
                            .font(FlashTextStyle.onboardingBadge)
                            .foregroundStyle(FlashStyle.statusDanger)
                            .accessibilityIdentifier("flash.account.syncTooLarge")
                    }
                }
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "Sync Now", isDark: isDark, isDisabled: model.syncRecord.state == .syncing,
                        identifier: "flash.account.syncNow"
                    ) {
                        model.syncNow()
                    }
                    if model.syncRecord.conflictsCount > 0 {
                        StitchPillButton(
                            title: "Conflicts (\(model.syncRecord.conflictsCount))\u{2026}", isDark: isDark,
                            identifier: "flash.account.syncConflicts"
                        ) {
                            model.openConflictsSheet()
                        }
                    }
                    Spacer(minLength: 0)
                    Button("Delete Synced Data\u{2026}") { model.showingEraseSyncSheet = true }
                        .buttonStyle(StitchPlainButtonStyle())
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(FlashStyle.statusDanger)
                        .accessibilityIdentifier("flash.account.syncErase")
                }
            } else if let reason = AccountModel.syncReasonText(
                for: model.syncRecord.reason, hostStatus: model.syncRecord.hostStatus)
            {
                StitchDivider(isDark: isDark)
                Text(reason)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.account.syncReason")
            }
        }
        .padding(SettingsMetrics.cardPadH)
    }

    private func syncCategoryRow(_ title: String, key: String, isOn: Bool, identifier: String) -> some View {
        HStack {
            Text(title)
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(FlashStyle.textPrimary)
            Spacer(minLength: 0)
            StitchToggle(
                isOn: Binding(get: { isOn }, set: { model.setSyncCategory(key, $0) }), isDark: isDark,
                identifier: identifier)
        }
    }

    private var devicesCard: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.cardPadV) {
            HStack {
                Text("Connected Devices")
                    .font(FlashTextStyle.settingsSection)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                Text("This Mac")
                    .font(FlashTextStyle.keycap)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            HStack(spacing: SettingsMetrics.sidebarRowPadH) {
                Image(systemName: "laptopcomputer")
                    .font(FlashTextStyle.onboardingCardTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                    Text(Host.current().localizedName ?? "Mac")
                        .font(FlashTextStyle.onboardingCaptionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text("This Mac \u{2022} Active now")
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                Circle()
                    .fill(FlashStyle.onboardingGrantedColor(dark: isDark))
                    .frame(width: OnboardingMetrics.dotSize, height: OnboardingMetrics.dotSize)
            }
            .padding(.horizontal, SettingsMetrics.cardPadV)
            .padding(.vertical, SettingsMetrics.sidebarRowPadH)
            .background(
                RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                    .overlay(
                        RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
                            .strokeBorder(
                                FlashStyle.onboardingDivider(dark: isDark), lineWidth: PageMetrics.dividerWidth)
                    )
            )

            Spacer(minLength: 0)

            StitchDivider(isDark: isDark)

            Text(
                isSignedIn
                    ? ((model.isE2eeEnabled || backupSync.cloudE2ee?.enabled == true)
                        ? "End-to-end encrypted on this Mac before upload"
                        : "Encrypted on Flash's servers (optional E2EE available)")
                    : "Nothing leaves this Mac"
            )
            .font(FlashTextStyle.onboardingBadge)
            .foregroundStyle(FlashStyle.textSecondary)
        }
        .padding(SettingsMetrics.cardPadH)
    }
}
