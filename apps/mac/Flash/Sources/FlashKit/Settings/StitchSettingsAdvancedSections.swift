import FlashCore
import SwiftUI

/// The plugin-development rows Developer Mode reveals: where new plugins are created, the author
/// written into them, and the editor that opens them.
struct StitchAdvancedDeveloperRows: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        StitchDivider(isDark: isDark)
        StitchSettingRow("Plugin Folder", subtitle: "Where new plugins are created", compact: true) {
            HStack(spacing: SettingsMetrics.rowSpacing) {
                Text(model.pluginCreateFolder.isEmpty ? "~/Developer/Flash Plugins" : model.pluginCreateFolder)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: SettingsSidebarMetrics.rowPathMaxWidth, alignment: .trailing)
                StitchPillButton(title: "Choose\u{2026}", isDark: isDark, identifier: "flash.plugins.createFolder") {
                    model.choosePluginCreateFolder()
                }
            }
        }
        StitchDivider(isDark: isDark)
        StitchSettingRow("Author", subtitle: "Written into each new plugin's manifest", compact: true) {
            TextField("Your name", text: Binding(get: { model.pluginAuthor }, set: { model.setPluginAuthor($0) }))
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                .accessibilityIdentifier("flash.plugins.author")
        }
        StitchDivider(isDark: isDark)
        StitchMenuPicker(
            "Editor",
            subtitle: "Opens a plugin's folder after it is created",
            options: [
                (value: "", label: "Automatic"),
                (value: "com.microsoft.VSCode", label: "Visual Studio Code"),
                (value: "com.todesktop.230313mzl4w4u92", label: "Cursor"),
                (value: "dev.zed.Zed", label: "Zed"),
                (value: "com.apple.dt.Xcode", label: "Xcode"),
            ],
            selection: Binding(get: { model.pluginEditor }, set: { model.setPluginEditor($0) }),
            identifier: "flash.plugins.editor"
        )
        .stitchRowInset()
    }
}

/// Calculator: its history, number format, CSS units and the optional online rates.
struct StitchAdvancedCalculatorSection: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        StitchSettingsSection("Calculator", isDark: isDark) {
            StitchSettingRow("Keep History", subtitle: "Remember results you copied", compact: true) {
                StitchToggle(
                    isOn: Binding(get: { model.calcHistory }, set: { model.setCalcHistory($0) }),
                    isDark: isDark,
                    identifier: "flash.calculator.history")
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Clear History", subtitle: model.calcHistoryClearedText ?? "Delete every saved result", compact: true
            ) {
                StitchPillButton(title: "Clear\u{2026}", isDark: isDark, identifier: "flash.calculator.clear") {
                    model.isAskingToClearCalcHistory = true
                }
            }
            StitchDivider(isDark: isDark)
            StitchMenuPicker(
                "Decimal Separator",
                subtitle: "How numbers are read and written",
                options: [
                    (value: "auto", label: "Automatic"), (value: ".", label: "Dot"), (value: ",", label: "Comma"),
                ],
                selection: Binding(get: { model.decimalSeparator }, set: { model.setDecimalSeparator($0) })
            )
            .stitchRowInset()
            StitchDivider(isDark: isDark)
            StitchStepperRow(
                "Pixels per rem", subtitle: "Base size for px and rem conversions",
                valueLabel: "\(model.remPx)",
                value: Binding(get: { model.remPx }, set: { model.setRemPx($0) }),
                in: SettingsModel.minRemPx...SettingsModel.maxRemPx,
                identifier: "flash.calculator.remPx"
            )
            .stitchRowInset()
            StitchSettingsNote(
                error: model.errors[.calcHistory] ?? model.errors[.remPx] ?? model.errors[.clearCalcHistory]
                    ?? model.errors[.decimalSeparator],
                warning: nil)
            StitchDivider(isDark: isDark)
            StitchSettingRow("Online Rates", subtitle: "Fetch currency rates and your public IP", compact: true) {
                StitchToggle(
                    isOn: Binding(get: { model.rates.onlineRates }, set: { model.rates.setOnlineRates($0) }),
                    isDark: isDark,
                    identifier: "flash.calculator.onlineRates")
            }
            StitchSettingsNote(error: model.rates.onlineError, warning: nil)
            StitchDivider(isDark: isDark)
            StitchSettingRow("CoinGecko API Key", subtitle: model.rates.statusText, compact: true) {
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    SecureField(
                        "Optional",
                        text: Binding(get: { model.rates.keyInput }, set: { model.rates.keyInput = $0 })
                    )
                    .textFieldStyle(.plain)
                    .font(FlashTextStyle.onboardingCaption)
                    .stitchFieldChrome(isDark: isDark)
                    .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                    .disabled(!model.rates.canStoreKey || model.rates.isSavingKey)
                    .onSubmit { model.rates.submitKey() }
                    .accessibilityIdentifier("flash.calculator.ratesKey")
                    if model.rates.hasStoredKey {
                        StitchPillButton(
                            title: "Clear", isDark: isDark, isDisabled: model.rates.isSavingKey,
                            identifier: "flash.calculator.ratesKeyClear"
                        ) {
                            model.rates.clearKey()
                        }
                    }
                    StitchPillButton(
                        title: "Get Key\u{2026}", isDark: isDark, identifier: "flash.calculator.ratesKeyHelp"
                    ) {
                        model.rates.openCoinGeckoDashboard()
                    }
                }
            }
            StitchSettingsNote(error: model.rates.keyError, warning: nil)
        }
    }
}

/// Network: how Flash's own requests reach the internet.
struct StitchAdvancedNetworkSection: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        StitchSettingsSection("Network", isDark: isDark) {
            StitchMenuPicker(
                "Proxy",
                subtitle: model.proxyMode == "system" ? model.systemProxySummary : "Used for Flash's own requests",
                options: [
                    (value: "system", label: "Use System Settings"), (value: "off", label: "No Proxy"),
                    (value: "manual", label: "Manual"),
                ],
                selection: Binding(get: { model.proxyMode }, set: { model.setProxyMode($0) }),
                identifier: "flash.network.proxyMode"
            )
            .stitchRowInset()
            if model.proxyMode == "manual" {
                StitchDivider(isDark: isDark)
                StitchSettingRow("Proxy Address", subtitle: "host:port", compact: true) {
                    TextField(
                        "proxy.example.com:8080",
                        text: Binding(get: { model.manualProxy }, set: { model.setManualProxy($0) })
                    )
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .frame(width: SettingsSidebarMetrics.rowFieldWidth)
                    .accessibilityIdentifier("flash.network.proxyAddress")
                }
            }
            StitchSettingsNote(error: model.errors[.networkProxy], warning: nil)
        }
    }
}

/// Web Panel: its history and stored website data.
struct StitchAdvancedWebPanelSection: View {
    @Bindable var model: SettingsModel
    let isDark: Bool

    var body: some View {
        StitchSettingsSection("Web Panel", isDark: isDark) {
            StitchSettingRow("Keep Web History", subtitle: "Pages opened in Flash's web panel", compact: true) {
                StitchToggle(
                    isOn: Binding(get: { model.web.keepHistory }, set: { model.web.setKeepHistory($0) }),
                    isDark: isDark,
                    identifier: "flash.web.history")
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Clear Web History", subtitle: model.web.historyStatusText ?? "Forget every page visited",
                compact: true
            ) {
                StitchPillButton(title: "Clear\u{2026}", isDark: isDark, identifier: "flash.web.clearHistory") {
                    model.web.isAskingToClearHistory = true
                }
            }
            StitchDivider(isDark: isDark)
            StitchSettingRow(
                "Clear Website Data",
                subtitle: model.web.websiteDataStatusText ?? "Cookies, sign-ins and site storage", compact: true
            ) {
                StitchPillButton(title: "Clear\u{2026}", isDark: isDark, identifier: "flash.web.clearWebsiteData") {
                    model.web.isAskingToClearWebsiteData = true
                }
            }
            StitchSettingsNote(error: model.web.errorText, warning: nil)
        }
    }
}

extension View {
    /// `StitchInputFieldStyle`'s chrome for a field that cannot take a `TextFieldStyle` of its own.
    func stitchFieldChrome(isDark: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        return
            self
            .foregroundStyle(FlashStyle.textPrimary)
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
