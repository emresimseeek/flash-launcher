import FlashCore
import SwiftUI

/// The `Use "x" with…` section that ends every root list: the shown entries in their order, which a
/// drag, ⌥⌘↑/↓ or the context menu changes, and the removed ones, which Add brings back. Every change
/// is a typed write through the core; the page never writes config.toml itself.
struct FallbacksPage: View {
    @Bindable var model: SettingsModel
    @State private var selection: String?

    var body: some View {
        SettingsPageLayout(title: "Fallbacks") {
            StitchSectionCard("Shown") {
                Text("Shown at the end of every search, with what you typed.")
                    .font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                // A List, not rows of the grouped form: `onMove` is documented for a list's
                // dynamic rows, and a list keeps a selection for the keyboard moves.
                List(selection: $selection) {
                    ForEach(model.shownFallbacks, id: \.itemKey) { entry in
                        row(entry)
                            .tag(entry.itemKey)
                            .contextMenu {
                                Button("Move Up") { model.moveFallback(entry.itemKey, up: true) }
                                Button("Move Down") { model.moveFallback(entry.itemKey, up: false) }
                                Button("Remove") { model.removeFallback(entry.itemKey) }
                            }
                            .accessibilityAction(named: "Move Up") { model.moveFallback(entry.itemKey, up: true) }
                            .accessibilityAction(named: "Move Down") { model.moveFallback(entry.itemKey, up: false) }
                    }
                    .onMove { source, destination in model.moveFallbacks(from: source, to: destination) }
                }
                .scrollContentBackground(.hidden)
                .frame(minHeight: SettingsMetrics.listMinHeight)
                .accessibilityIdentifier("flash.settings.fallbacks.shown")
                // The launcher's own pin-move keys, on the selected entry.
                HStack {
                    Button("Move Up") { model.moveFallback(selection, up: true) }
                        .keyboardShortcut(.upArrow, modifiers: [.command, .option])
                    Button("Move Down") { model.moveFallback(selection, up: false) }
                        .keyboardShortcut(.downArrow, modifiers: [.command, .option])
                }
                .disabled(selection == nil)
                ControlNote(error: model.errors[.fallbacks], warning: nil)
            }
            if !model.hiddenFallbacks.isEmpty {
                StitchSectionCard("Removed") {
                    ForEach(model.hiddenFallbacks, id: \.itemKey) { entry in
                        HStack {
                            Text(entry.title)
                            Spacer()
                            Button("Add") { model.addFallback(entry.itemKey) }
                        }
                    }
                }
            }
        }
        .onAppear { model.reloadFallbacks() }
    }

    private func row(_ entry: FallbackEntry) -> some View {
        HStack {
            Text(entry.title)
            Text(kindLabel(for: entry.kind)).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            Spacer()
            Button("Remove") { model.removeFallback(entry.itemKey) }
        }
    }
}
