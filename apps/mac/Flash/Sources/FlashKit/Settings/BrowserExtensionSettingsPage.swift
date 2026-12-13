import SwiftUI

/// Settings > Browser Extension: loopback Native Messaging bridge status, detected browsers with
/// one-click host install/uninstall, privacy & tab-matching controls, and sensitive domain exclusions.
struct BrowserExtensionSettingsPage: View {
    @Bindable var model: BrowserExtensionSettingsModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        SettingsPageLayout(title: SettingsPage.browserExtension.rawValue) {
            bridgeCard
            browsersCard
            privacyCard
            sensitiveDomainsCard
            StitchSettingsNote(error: model.errorText, warning: nil)
            if let notice = model.noticeText {
                Text(notice).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .accessibilityIdentifier("flash.settings.browserExtension")
        .onAppear { model.reload() }
    }

    // MARK: Bridge Status

    private var statusDotColor: Color {
        if model.connectedCount > 0 {
            return FlashStyle.statusSuccess
        }
        return model.isBridgeRunning ? FlashStyle.accentText : FlashStyle.textTertiary
    }

    private var bridgeCard: some View {
        StitchSectionCard(
            "Browser Bridge",
            footer:
                "Communicates locally over 127.0.0.1 with a per-launch 256-bit token in 0600 bridge.json. Never sends data to external servers."
        ) {
            StitchSettingRow("Native Messaging Bridge", subtitle: model.statusSubtitle, compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    statusBadge
                    StitchPillButton(
                        title: model.isBridgeRunning ? "Stop Bridge" : "Start Bridge",
                        isDark: isDark,
                        identifier: "flash.settings.browser.toggleBridge"
                    ) {
                        model.toggleBridge()
                    }
                    StitchPillButton(
                        title: "Refresh",
                        isDark: isDark,
                        identifier: "flash.settings.browser.refresh"
                    ) {
                        model.reload()
                    }
                }
            }
            StitchToggleRow(
                "Enable Browser Extension Bridge",
                subtitle: "Accept Native Messaging connections for @browser, Focus blocking, and tab switching",
                isOn: Binding(get: { model.isEnabled }, set: { model.setEnabled($0) }),
                identifier: "flash.settings.browser.enabled")
        }
    }

    private var statusBadge: some View {
        HStack(spacing: McpMetrics.spaceExtraSmall) {
            Circle()
                .fill(statusDotColor)
                .frame(width: McpMetrics.smallDotSize, height: McpMetrics.smallDotSize)
            Text(model.statusBadgeTitle)
                .font(FlashTextStyle.onboardingBadge)
                .foregroundStyle(statusDotColor)
        }
        .padding(.horizontal, McpMetrics.badgePadH)
        .padding(.vertical, McpMetrics.badgePadV)
        .background(
            RoundedRectangle(cornerRadius: McpMetrics.badgeRadius, style: .continuous)
                .fill(McpMetrics.badgeFill(statusDotColor))
        )
        .accessibilityIdentifier("flash.settings.browser.statusBadge")
    }

    // MARK: Detected Browsers

    private var browsersCard: some View {
        StitchSectionCard(
            "Detected Browsers",
            footer:
                "Installs app.flashlauncher.browser Native Messaging manifests pointing to Flash's bundled CLI helper."
        ) {
            StitchSettingRow(
                "Native Messaging Host",
                subtitle: "One-click install for all detected Chromium and Firefox browsers",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    StitchPillButton(
                        title: "Detect",
                        isDark: isDark,
                        identifier: "flash.settings.browser.detect"
                    ) {
                        model.detectBrowsers()
                    }
                    StitchPillButton(
                        title: "Install All Detected",
                        isDark: isDark,
                        identifier: "flash.settings.browser.installAll"
                    ) {
                        model.installHost()
                    }
                }
            }
            StitchSettingRow(
                "Custom Extension ID",
                subtitle: "Optional unpacked Chromium extension ID (32 letters a\u{2013}p)",
                compact: true
            ) {
                TextField("Leave empty for default", text: $model.customExtensionID)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                    .accessibilityIdentifier("flash.settings.browser.extensionId")
            }
            ForEach(model.detectedBrowsers) { browser in
                StitchSettingRow(
                    browser.name,
                    subtitle: browserRowSubtitle(browser),
                    compact: true
                ) {
                    HStack(spacing: SettingsMetrics.rowSpacing) {
                        if browser.installed {
                            StitchPillButton(
                                title: "Uninstall",
                                isDark: isDark,
                                identifier: "flash.settings.browser.uninstall.\(browser.id)"
                            ) {
                                model.uninstallHost(browsers: [browser.id])
                            }
                        } else {
                            StitchPillButton(
                                title: "Install",
                                isDark: isDark,
                                identifier: "flash.settings.browser.install.\(browser.id)"
                            ) {
                                model.installHost(browsers: [browser.id])
                            }
                        }
                    }
                }
            }
        }
    }

    private func browserRowSubtitle(_ browser: DetectedBrowserInfo) -> String {
        let familyLabel = browser.family == "mozilla" ? "Mozilla" : "Chromium"
        let presence = browser.detected ? "Detected" : "Not detected"
        let installLabel = browser.installed ? "Host installed" : "Not installed"
        return "\(familyLabel) \u{00B7} \(presence) \u{00B7} \(installLabel)"
    }

    // MARK: Privacy & Context

    private var privacyCard: some View {
        StitchSectionCard(
            "Web Context & Focus",
            footer:
                "Active tab metadata stays in RAM only and is never written to disk or logs. Page Markdown is extracted on demand and capped at 16 KB."
        ) {
            StitchToggleRow(
                "Allow Page Content Extraction",
                subtitle: "Allow @browser and {browser-tab:markdown} to extract sanitized page Markdown on demand",
                isOn: Binding(get: { model.allowPageContent }, set: { model.setAllowPageContent($0) }),
                identifier: "flash.settings.browser.allowPageContent")
            StitchToggleRow(
                "Allow Incognito / Private Context",
                subtitle: "Off by default; keeps private and incognito tabs excluded from tab context",
                isOn: Binding(get: { model.allowIncognitoContext }, set: { model.setAllowIncognitoContext($0) }),
                identifier: "flash.settings.browser.allowIncognito")
            StitchToggleRow(
                "Focus Website Blocking",
                subtitle: focusBlockingSubtitle,
                isOn: Binding(get: { model.focusWebsiteBlocking }, set: { model.setFocusWebsiteBlocking($0) }),
                identifier: "flash.settings.browser.focusBlocking")
            if model.focusWebsiteBlocking {
                StitchSettingRow(
                    "Focus Rules Sync",
                    subtitle: model.focusRulesActive
                        ? "Active (\(model.focusMode) \u{00B7} \(model.focusDomainCount) domain(s))"
                        : "No active Focus website rules",
                    compact: true
                ) {
                    StitchPillButton(
                        title: "Sync Rules",
                        isDark: isDark,
                        identifier: "flash.settings.browser.pushFocusRules"
                    ) {
                        model.pushFocusRules()
                    }
                }
            }
            StitchMenuPicker(
                "Prefer Existing Tab Matching",
                subtitle: "How Quicklinks with Prefer Existing Tab match open browser tabs",
                options: BrowserExtensionSettingsModel.tabMatchModes,
                selection: Binding(
                    get: { model.preferExistingTabMatch },
                    set: { model.setPreferExistingTabMatch($0) }),
                identifier: "flash.settings.browser.tabMatchMode")
        }
    }

    private var focusBlockingSubtitle: String {
        "Automatically push active Flash Focus website lists to connected browser extensions"
    }

    // MARK: Sensitive Domains

    private var sensitiveDomainsCard: some View {
        StitchSectionCard(
            "Sensitive Domains",
            footer:
                "Banking, password managers, auth portals, and internal browser URLs are always excluded automatically."
        ) {
            StitchSettingRow(
                "Exclude Domain",
                subtitle: "Never read tab URLs or page content from these domains",
                compact: true
            ) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    TextField("example.com", text: $model.sensitiveDomainInput)
                        .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                        .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                        .onSubmit { model.addSensitiveDomain() }
                        .accessibilityIdentifier("flash.settings.browser.sensitiveDomainInput")
                    StitchPillButton(
                        title: "Add",
                        isDark: isDark,
                        identifier: "flash.settings.browser.addSensitiveDomain"
                    ) {
                        model.addSensitiveDomain()
                    }
                }
            }
            ForEach(model.sensitiveDomains, id: \.self) { domain in
                StitchSettingRow(domain, compact: true) {
                    StitchPillButton(
                        title: "Remove",
                        isDark: isDark,
                        identifier: "flash.settings.browser.removeSensitiveDomain.\(domain)"
                    ) {
                        model.removeSensitiveDomain(domain)
                    }
                }
            }
        }
    }
}
