import FlashCore
import SwiftUI

/// Shared sheet for adding and removing aliases on any command or plugin entry key.
struct AliasEditorSheet: View {
    let model: SettingsModel
    let key: String
    let title: String
    let onDismiss: () -> Void
    @State private var newAlias = ""

    private var trimmedAlias: String {
        newAlias.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func commitNewAlias() {
        let alias = trimmedAlias
        guard !alias.isEmpty else { return }
        model.addAlias(alias, for: key)
        newAlias = ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text("Aliases for \(title)").font(FlashTextStyle.sheetTitle)
            ForEach(model.aliases(for: key), id: \.self) { alias in
                HStack {
                    Text(alias)
                    Spacer()
                    Button("Remove") { model.removeAlias(alias, for: key) }
                }
            }
            HStack {
                TextField("New alias", text: $newAlias)
                    .onSubmit(commitNewAlias)
                Button("Add", action: commitNewAlias)
                    .disabled(trimmedAlias.isEmpty)
            }
            ControlNote(error: model.errors[.alias(key)], warning: nil)
            HStack {
                Spacer()
                Button("Done", action: onDismiss).keyboardShortcut(.cancelAction)
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
    }
}

/// Identifies one entry whose alias sheet is open.
struct AliasEditTarget: Identifiable, Equatable {
    var id: String { key }
    let key: String
    let title: String
}
