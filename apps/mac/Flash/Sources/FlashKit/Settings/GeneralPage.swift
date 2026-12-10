import FlashCore
import SwiftUI

struct GeneralPage: View {
    @Bindable var model: SettingsModel

    var body: some View {
        SettingsPageLayout(title: "General") {
            Section {
                LabeledContent("Launcher shortcut") {
                    VStack(alignment: .trailing) {
                        RecorderButton(
                            model: model, control: .launcherShortcut, combo: model.launcherCombo,
                            identifier: "flash.settings.launcher-shortcut")
                        ControlNote(error: model.errors[.launcherShortcut], warning: model.warnings[.launcherShortcut])
                    }
                }
                if loginItemSwitchShown {
                    Toggle(
                        "Open Flash at login",
                        isOn: Binding(get: { model.loginState != .off }, set: { model.setLoginItem($0) })
                    )
                    .tint(FlashStyle.accentFill)
                    if model.loginState == .needsApproval {
                        LabeledContent("Approve Flash in System Settings > General > Login Items") {
                            Button("Open Login Items") { model.openLoginItemSettings() }
                        }
                    }
                    ControlNote(error: model.errors[.loginItem], warning: nil)
                }
            }
            AppearanceSettingsSection(model: model)
            Section("Launcher") {
                Picker("Show on", selection: Binding(get: { model.showOn }, set: { model.setShowOn($0) })) {
                    Text("Screen with mouse").tag("mouse")
                    Text("Screen with active window").tag("active_window")
                    Text("Primary screen").tag("primary")
                }
                ControlNote(error: model.errors[.showOn], warning: nil)
                Picker(
                    "Keep search open after closing",
                    selection: Binding(get: { model.popToRootSeconds }, set: { model.setPopToRootSeconds($0) })
                ) {
                    Text("Immediately").tag(0)
                    ForEach(SettingsModel.popToRootChoices.filter { $0 > 0 }, id: \.self) { seconds in
                        Text("\(seconds) seconds").tag(seconds)
                    }
                    if !SettingsModel.popToRootChoices.contains(model.popToRootSeconds) {
                        Text("\(model.popToRootSeconds) seconds").tag(model.popToRootSeconds)
                    }
                }
                ControlNote(error: model.errors[.popToRoot], warning: nil)
                Picker(
                    "Keyboard layout when Flash opens",
                    selection: Binding(get: { model.inputSourceMacOS }, set: { model.setInputSourceMacOS($0) })
                ) {
                    Text("Don't change").tag("")
                    ForEach(model.availableInputSources) { source in
                        Text(source.localizedName).tag(source.id)
                    }
                    if !model.inputSourceMacOS.isEmpty,
                        !model.availableInputSources.contains(where: { $0.id == model.inputSourceMacOS })
                    {
                        Text("\(model.inputSourceMacOS) (not enabled)").tag(model.inputSourceMacOS)
                    }
                }
                ControlNote(error: model.errors[.inputSourceMacOS], warning: nil)
                Picker(
                    "Navigation keys",
                    selection: Binding(get: { model.navigationKeys }, set: { model.setNavigationKeys($0) })
                ) {
                    Text("macOS (⌃N ⌃P)").tag("standard")
                    Text("Also Vim (⌃J ⌃K)").tag("vim")
                }
                ControlNote(error: model.errors[.navigationKeys], warning: nil)
            }
            Section("Empty window") {
                Picker("Window", selection: Binding(get: { model.windowMode }, set: { model.setWindowMode($0) })) {
                    Text("Expanded").tag("expanded")
                    Text("Compact").tag("compact")
                }
                Toggle(
                    "Show suggestions",
                    isOn: Binding(get: { model.showsSuggestions }, set: { model.setSuggestions($0) })
                )
                .tint(FlashStyle.accentFill)
                Stepper(
                    "Number of suggestions: \(model.suggestionCount)",
                    value: Binding(get: { model.suggestionCount }, set: { model.setSuggestionCount($0) }),
                    in: 1...SettingsModel.maxSuggestionCount)
                if !model.pins.isEmpty {
                    ForEach(model.pins) { pin in
                        PinRow(
                            pin: pin,
                            onMoveUp: { model.movePin(pin.key, up: true) },
                            onMoveDown: { model.movePin(pin.key, up: false) },
                            onRemove: { model.removePin(pin.key) })
                    }
                }
                ControlNote(error: model.errors[.pins], warning: nil)
                Button("Reset Hidden Suggestions") { model.resetHidden() }
                    .disabled(!model.hasHidden)
                ClearHistoryRow(model: model)
                ControlNote(error: model.errors[.history], warning: nil)
            }
        }
    }
}

private struct PinRow: View {
    let pin: PinnedEntry
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onRemove: () -> Void

    var body: some View {
        HStack {
            Text(pinLabel)
                .foregroundStyle(pin.isMissing || pin.isDisabled ? FlashStyle.textSecondary : FlashStyle.textPrimary)
            Spacer()
            Button("Up", systemImage: "chevron.up", action: onMoveUp)
                .labelStyle(.iconOnly)
            Button("Down", systemImage: "chevron.down", action: onMoveDown)
                .labelStyle(.iconOnly)
            Button("Remove", systemImage: "minus.circle", action: onRemove)
                .labelStyle(.iconOnly)
        }
    }

    private var pinLabel: String {
        if pin.isMissing {
            return "\(pin.title) (\(pin.key))"
        }
        if pin.isDisabled {
            return "\(pin.title) (disabled)"
        }
        return pin.title
    }
}

private struct ClearHistoryRow: View {
    @Bindable var model: SettingsModel

    var body: some View {
        LabeledContent("Search history") {
            Button("Clear…") { model.isAskingToClear = true }
                .accessibilityIdentifier("flash.settings.clear-history")
        }
        .confirmationDialog("Clear search history?", isPresented: $model.isAskingToClear) {
            Button("Clear", role: .destructive) { model.clearHistory() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Flash forgets what you opened, how often, and your recent searches. Pins, aliases and hotkeys stay.")
        }
    }
}

/// Whether the "Open Flash at login" switch is shown. Turned off only if registering fails for
/// the development build; it then waits for the distribution signature.
public let loginItemSwitchShown = true
