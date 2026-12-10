import FlashCore
import SwiftUI

struct AdvancedPage: View {
    @Bindable var model: SettingsModel

    var body: some View {
        SettingsPageLayout(title: "Advanced") {
            Section {
                Toggle(
                    "Learn from what I open",
                    isOn: Binding(get: { model.isLearning }, set: { model.setLearning($0) })
                )
                .tint(FlashStyle.accentFill)
                Picker(
                    "Calculator decimal separator",
                    selection: Binding(get: { model.decimalSeparator }, set: { model.setDecimalSeparator($0) })
                ) {
                    Text("Automatic").tag("auto")
                    Text("Dot").tag(".")
                    Text("Comma").tag(",")
                }
                Toggle(
                    "Keep calculator history",
                    isOn: Binding(get: { model.calcHistory }, set: { model.setCalcHistory($0) })
                )
                .tint(FlashStyle.accentFill)
                .accessibilityIdentifier("flash.calculator.history")
                Stepper(
                    value: Binding(get: { model.remPx }, set: { model.setRemPx($0) }),
                    in: SettingsModel.minRemPx...SettingsModel.maxRemPx
                ) {
                    Text("Pixels per rem: \(model.remPx)")
                }
                .accessibilityIdentifier("flash.calculator.remPx")
                HStack {
                    Text("Clear Calculator History")
                    Spacer()
                    Button("Clear…") { model.isAskingToClearCalcHistory = true }
                        .accessibilityIdentifier("flash.calculator.clear")
                }
                if let cleared = model.calcHistoryClearedText {
                    Text(cleared).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                ControlNote(
                    error: model.errors[.calcHistory] ?? model.errors[.remPx] ?? model.errors[.clearCalcHistory],
                    warning: nil)
                Toggle(
                    "Fetch currency rates and public IP online",
                    isOn: Binding(
                        get: { model.rates.onlineRates },
                        set: { model.rates.setOnlineRates($0) })
                )
                .tint(FlashStyle.accentFill)
                .accessibilityIdentifier("flash.calculator.onlineRates")
                ControlNote(error: model.rates.onlineError, warning: nil)
                HStack {
                    SecureField(
                        "CoinGecko API key (optional)",
                        text: Binding(
                            get: { model.rates.keyInput },
                            set: { model.rates.keyInput = $0 })
                    )
                    .disabled(!model.rates.canStoreKey || model.rates.isSavingKey)
                    .onSubmit { model.rates.submitKey() }
                    .accessibilityIdentifier("flash.calculator.ratesKey")
                    if model.rates.hasStoredKey {
                        Button("Clear") { model.rates.clearKey() }
                            .disabled(model.rates.isSavingKey)
                            .accessibilityIdentifier("flash.calculator.ratesKeyClear")
                    }
                    Button("Get a free key\u{2026}") { model.rates.openCoinGeckoDashboard() }
                        .accessibilityIdentifier("flash.calculator.ratesKeyHelp")
                }
                Text(model.rates.statusText)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: model.rates.keyError, warning: nil)
                Toggle(
                    "Developer mode",
                    isOn: Binding(get: { model.isDeveloperMode }, set: { model.setDeveloperMode($0) })
                )
                .tint(FlashStyle.accentFill)
                if model.isDeveloperMode {
                    HStack {
                        Text("Plugin folder")
                        Spacer()
                        Text(
                            model.pluginCreateFolder.isEmpty
                                ? "~/Developer/Flash Plugins" : model.pluginCreateFolder
                        )
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        Button("Choose…") { model.choosePluginCreateFolder() }
                            .accessibilityIdentifier("flash.plugins.createFolder")
                    }
                    TextField(
                        "Author",
                        text: Binding(
                            get: { model.pluginAuthor },
                            set: { model.setPluginAuthor($0) }
                        )
                    )
                    .accessibilityIdentifier("flash.plugins.author")
                    Picker(
                        "Editor",
                        selection: Binding(
                            get: { model.pluginEditor },
                            set: { model.setPluginEditor($0) }
                        )
                    ) {
                        Text("Automatic").tag("")
                        Text("Visual Studio Code").tag("com.microsoft.VSCode")
                        Text("Cursor").tag("com.todesktop.230313mzl4w4u92")
                        Text("Zed").tag("dev.zed.Zed")
                        Text("Xcode").tag("com.apple.dt.Xcode")
                    }
                    .accessibilityIdentifier("flash.plugins.editor")
                }
                AdvancedFilesRow(
                    onOpenLogFolder: { model.onOpenLogFolder?() },
                    onOpenConfig: { model.onOpenConfig?() })
            }
            Section("Generated Passwords") {
                Stepper(
                    value: Binding(get: { model.passwordLength }, set: { model.setPasswordLength($0) }),
                    in: 8...128
                ) {
                    Text("Length: \(model.passwordLength)")
                }
                Toggle(
                    "Include symbols (!#$%&*+-=?@^_)",
                    isOn: Binding(get: { model.passwordSymbols }, set: { model.setPasswordSymbols($0) })
                )
                .tint(FlashStyle.accentFill)
            }
            Section("Network") {
                Picker(
                    "Proxy",
                    selection: Binding(get: { model.proxyMode }, set: { model.setProxyMode($0) })
                ) {
                    Text("Use system settings").tag("system")
                    Text("No proxy").tag("off")
                    Text("Manual").tag("manual")
                }
                .accessibilityIdentifier("flash.network.proxyMode")
                if model.proxyMode == "manual" {
                    TextField(
                        "Proxy address (host:port)",
                        text: Binding(get: { model.manualProxy }, set: { model.setManualProxy($0) })
                    )
                    .accessibilityIdentifier("flash.network.proxyAddress")
                }
                ControlNote(error: model.errors[.networkProxy], warning: nil)
                Text(model.systemProxySummary)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .accessibilityIdentifier("flash.network.systemProxy")
            }
            Section("Web Panel") {
                Toggle(
                    "Keep web history",
                    isOn: Binding(get: { model.web.keepHistory }, set: { model.web.setKeepHistory($0) })
                )
                .tint(FlashStyle.accentFill)
                .accessibilityIdentifier("flash.web.history")
                HStack {
                    Text("Clear Web History")
                    Spacer()
                    Button("Clear Web History…") { model.web.isAskingToClearHistory = true }
                        .accessibilityIdentifier("flash.web.clearHistory")
                }
                if let cleared = model.web.historyStatusText {
                    Text(cleared).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                HStack {
                    Text("Clear Website Data")
                    Spacer()
                    Button("Clear Website Data…") { model.web.isAskingToClearWebsiteData = true }
                        .accessibilityIdentifier("flash.web.clearWebsiteData")
                }
                if let cleared = model.web.websiteDataStatusText {
                    Text(cleared).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                ControlNote(error: model.web.errorText, warning: nil)
            }
        }
        .onAppear {
            model.refreshSystemProxySummary()
            model.rates.refreshStatus()
            model.web.reload()
        }
        .confirmationDialog(
            SettingsModel.clearCalcHistoryQuestion, isPresented: $model.isAskingToClearCalcHistory
        ) {
            Button("Delete All", role: .destructive) { model.confirmClearCalcHistory() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            WebSettingsModel.clearHistoryQuestion,
            isPresented: Binding(
                get: { model.web.isAskingToClearHistory },
                set: { model.web.isAskingToClearHistory = $0 })
        ) {
            Button("Clear Web History", role: .destructive) { model.web.confirmClearHistory() }
            Button("Cancel", role: .cancel) {}
        }
        .confirmationDialog(
            WebSettingsModel.clearWebsiteDataQuestion,
            isPresented: Binding(
                get: { model.web.isAskingToClearWebsiteData },
                set: { model.web.isAskingToClearWebsiteData = $0 })
        ) {
            Button("Clear Website Data", role: .destructive) { model.web.confirmClearWebsiteData() }
            Button("Cancel", role: .cancel) {}
        }
    }
}

private struct AdvancedFilesRow: View {
    let onOpenLogFolder: () -> Void
    let onOpenConfig: () -> Void

    var body: some View {
        LabeledContent("Files") {
            HStack {
                Button("Open Log Folder", action: onOpenLogFolder)
                Button("Open Settings File", action: onOpenConfig)
            }
        }
    }
}
