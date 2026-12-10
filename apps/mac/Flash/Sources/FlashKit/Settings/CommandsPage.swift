import FlashCore
import SwiftUI

struct CommandsPage: View {
    @Bindable var model: SettingsModel
    @State private var editingAliases: CommandsRow?

    var body: some View {
        SettingsPageLayout(title: "Commands") {
            Section {
                Table(model.commandRows, selection: selection) {
                    TableColumn("Name") { row in
                        CommandNameCell(row: row)
                    }
                    TableColumn("Aliases") { row in
                        CommandAliasesCell(row: row, onEdit: { editingAliases = row })
                    }
                    TableColumn("Hotkey") { row in
                        CommandHotkeyCell(model: model, row: row)
                    }
                }
                .frame(minHeight: SettingsMetrics.listMinHeight)
                if let dangling = model.danglingText {
                    Text(dangling).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                Text(
                    "Flash can only tell that another app uses a shortcut when that app claims it for itself; otherwise the other app stops getting it."
                )
                .font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .sheet(item: $editingAliases) { row in
            AliasEditorSheet(model: model, key: row.key, title: row.title, onDismiss: { editingAliases = nil })
        }
    }

    private var selection: Binding<String?> {
        Binding(get: { model.selectedKey }, set: { model.selectedKey = $0 })
    }
}

private struct CommandNameCell: View {
    let row: CommandsRow

    var body: some View {
        HStack {
            if let symbol = row.symbol { Image(systemName: symbol) }
            Text(row.title)
                .foregroundStyle(row.isUnknown ? FlashStyle.textSecondary : FlashStyle.textPrimary)
        }
    }
}

private struct CommandAliasesCell: View {
    let row: CommandsRow
    let onEdit: () -> Void

    var body: some View {
        HStack {
            Text(row.aliases.joined(separator: ", "))
            Spacer()
            Button("Edit…", action: onEdit)
        }
    }
}

private struct CommandHotkeyCell: View {
    @Bindable var model: SettingsModel
    let row: CommandsRow

    var body: some View {
        VStack(alignment: .leading) {
            RecorderButton(
                model: model, control: .hotkey(row.key), combo: row.hotkey,
                identifier: "flash.settings.hotkey")
            if let problem = row.problem {
                Text(problem).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }
            ControlNote(
                error: model.errors[.hotkey(row.key)], warning: model.warnings[.hotkey(row.key)])
        }
    }
}
