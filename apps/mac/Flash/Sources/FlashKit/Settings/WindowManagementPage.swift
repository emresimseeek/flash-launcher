import AppKit
import FlashCore
import SwiftUI

struct WindowManagementPage: View {
    @Bindable var model: SettingsModel
    @Bindable var windows: WindowSettingsModel
    @State private var editingDraft: CustomCommandDraft?
    @State private var newLayoutName = ""
    @State private var minimizeOthers = false

    var body: some View {
        SettingsPageLayout(title: "Window Management") {
            StitchSectionCard("Placement") {
                StitchStepperRow(
                    "Gap",
                    valueLabel: "\(windows.gap) pt",
                    value: Binding(get: { windows.gap }, set: { windows.setGap($0) }),
                    in: 0...64
                )
                StitchStepperRow(
                    "Screen Edge Gap",
                    subtitle: "Margin at the screen edges; 0 uses Gap",
                    valueLabel: "\(windows.screenGap) pt",
                    value: Binding(get: { windows.screenGap }, set: { windows.setScreenGap($0) }),
                    in: 0...64,
                    identifier: "flash.settings.windows.screenGap"
                )
                StitchSettingRow(
                    "Respect Stage Manager", subtitle: "Keep windows clear of the visible strip", compact: true
                ) {
                    StitchToggle(
                        isOn: Binding(
                            get: { windows.respectStageManager }, set: { windows.setRespectStageManager($0) }),
                        isDark: FlashThemeStore.shared.isDarkTheme,
                        identifier: "flash.settings.windows.stageManager")
                }
                StitchMenuPicker(
                    "Repeat Action",
                    options: [
                        ("none", "Don't cycle"),
                        ("sizes", "Cycle sizes"),
                        ("displays", "Move between displays"),
                    ],
                    selection: Binding(get: { windows.repeatMode }, set: { windows.setRepeatMode($0) })
                )
                HStack {
                    Button("Use Suggested Hotkeys") {
                        windows.applySuggestedHotkeys()
                    }
                    .accessibilityIdentifier("flash.settings.windows.suggested")
                    Spacer()
                    Button("New Command…") {
                        editingDraft = CustomCommandDraft()
                    }
                    .accessibilityIdentifier("flash.settings.windows.newCommand")
                }
                if let note = windows.suggestedNote {
                    Text(note).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                if let err = windows.errorText {
                    Text(err).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                }
            }

            StitchSectionCard("Commands") {
                ForEach(windows.commands) { row in
                    WindowCommandItemRow(
                        model: model,
                        windows: windows,
                        row: row,
                        onEdit: { draft in editingDraft = draft }
                    )
                }
            }

            StitchSectionCard("Layouts") {
                HStack {
                    TextField("Layout name", text: $newLayoutName)
                    Toggle("Minimize others", isOn: $minimizeOthers)
                    Button("Save Current Layout") {
                        let name = newLayoutName.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !name.isEmpty else { return }
                        windows.saveCurrentLayout(name: name, others: minimizeOthers ? .minimize : .leave)
                        newLayoutName = ""
                    }
                    .disabled(newLayoutName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("flash.settings.windows.saveLayout")
                }
                if let note = windows.layoutNote {
                    Text(note).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                }
                ForEach(windows.layouts) { row in
                    WindowLayoutItemRow(model: model, windows: windows, row: row)
                }
            }
        }
        .sheet(isPresented: Binding(get: { editingDraft != nil }, set: { if !$0 { editingDraft = nil } })) {
            if let draft = editingDraft {
                WindowCommandEditorSheet(
                    windows: windows,
                    initial: draft,
                    onDismiss: { editingDraft = nil }
                )
            }
        }
    }
}

private struct WindowCommandItemRow: View {
    @Bindable var model: SettingsModel
    @Bindable var windows: WindowSettingsModel
    let row: WindowCommandRow
    let onEdit: (CustomCommandDraft) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack {
                Image(systemName: CommandSymbols.symbol(forIconKey: row.entry.iconKey))
                Text(row.entry.title)
                Spacer()
                if let customID = row.customID {
                    Button("Edit…") { onEdit(CustomCommandDraft(entry: row.entry, id: customID)) }
                    Button("Remove") { windows.removeCustomCommand(customID) }
                }
                RecorderButton(
                    model: model,
                    control: .hotkey(row.entry.itemKey),
                    combo: row.hotkey,
                    identifier: "flash.settings.windows.hotkey.\(row.entry.itemKey)"
                )
            }
            if let problem = row.problem {
                Text(problem).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }
            if let holderNote = row.holderNote {
                Text(holderNote).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
            ControlNote(
                error: model.errors[.hotkey(row.entry.itemKey)],
                warning: model.warnings[.hotkey(row.entry.itemKey)]
            )
        }
    }
}

private struct WindowLayoutItemRow: View {
    @Bindable var model: SettingsModel
    @Bindable var windows: WindowSettingsModel
    let row: WindowLayoutRow

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            HStack {
                Image(systemName: CommandSymbols.symbol(forIconKey: "layout"))
                Text(row.layout.name)
                Text("(\(row.layout.entries.count))")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                Spacer()
                Button("Update from Current Windows") {
                    windows.saveCurrentLayout(
                        name: row.layout.name,
                        others: row.layout.others,
                        replacing: row.layout.id
                    )
                }
                Button("Remove") { windows.removeLayout(row.layout.id) }
                RecorderButton(
                    model: model,
                    control: .hotkey(row.layout.itemKey),
                    combo: row.hotkey,
                    identifier: "flash.settings.windows.layout.hotkey.\(row.layout.id)"
                )
            }
            if let problem = row.problem {
                Text(problem).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }
            if let holderNote = row.holderNote {
                Text(holderNote).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
            ControlNote(
                error: model.errors[.hotkey(row.layout.itemKey)],
                warning: model.warnings[.hotkey(row.layout.itemKey)]
            )
        }
    }
}

private struct WindowCommandEditorSheet: View {
    @Bindable var windows: WindowSettingsModel
    @State private var draft: CustomCommandDraft
    @State private var errorMessage: String?
    let onDismiss: () -> Void

    init(windows: WindowSettingsModel, initial: CustomCommandDraft, onDismiss: @escaping () -> Void) {
        self.windows = windows
        self._draft = State(initialValue: initial)
        self.onDismiss = onDismiss
    }

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.sheetSpacing) {
            Text(draft.editingID == nil ? "New Window Command" : "Edit Window Command")
                .font(FlashTextStyle.sheetTitle)
            TextField("Name", text: $draft.name)
            WindowPlacementPreview(draft: draft)
            AnchorGridPicker(selection: $draft.anchor)
            LengthFieldRow(label: "Width", value: $draft.widthValue, unit: $draft.widthUnit)
            LengthFieldRow(label: "Height", value: $draft.heightValue, unit: $draft.heightUnit)
            LengthFieldRow(label: "Offset X", value: $draft.offsetXValue, unit: $draft.offsetXUnit)
            LengthFieldRow(label: "Offset Y", value: $draft.offsetYValue, unit: $draft.offsetYUnit)
            if let err = errorMessage {
                Text(err).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
            }
            HStack {
                Spacer()
                Button("Cancel", action: onDismiss)
                Button("Save") {
                    if let err = windows.saveCustomCommand(draft) {
                        errorMessage = err
                    } else {
                        onDismiss()
                    }
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(SettingsMetrics.sheetPadding)
        .frame(minWidth: SettingsMetrics.sheetWidth)
    }
}

private struct WindowPlacementPreview: View {
    let draft: CustomCommandDraft

    private var previewScreen: WindowScreen {
        let screens = ScreenCoordinates.flipToAX(screens: NSScreen.screens.map { ($0.frame, $0.visibleFrame) })
        if let first = screens.first, first.visible.width > 0, first.visible.height > 0 {
            return first
        }
        let fallback = WindowRect(
            x: .zero, y: .zero, width: Double(SettingsMetrics.width), height: Double(SettingsMetrics.height)
        )
        return WindowScreen(frame: fallback, visible: fallback, scale: 1)
    }

    var body: some View {
        let screen = previewScreen
        let frame = WindowSettingsModel.previewFrame(for: draft, on: screen)
        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: SettingsMetrics.iconRadius)
                    .fill(FlashStyle.fillControl)
                if let frame, screen.visible.width > 0, screen.visible.height > 0 {
                    let rx = CGFloat((frame.x - screen.visible.x) / screen.visible.width)
                    let ry = CGFloat((frame.y - screen.visible.y) / screen.visible.height)
                    let rw = CGFloat(frame.width / screen.visible.width)
                    let rh = CGFloat(frame.height / screen.visible.height)
                    RoundedRectangle(cornerRadius: SettingsMetrics.iconRadius)
                        .fill(FlashStyle.accentFill)
                        .frame(width: max(0, geo.size.width * rw), height: max(0, geo.size.height * rh))
                        .offset(x: geo.size.width * rx, y: geo.size.height * ry)
                }
            }
        }
        .frame(height: SettingsMetrics.editorMinHeight)
        .accessibilityIdentifier("flash.settings.windows.editor.preview")
    }
}

private struct AnchorOption: Identifiable {
    let id: WindowAnchor
    let label: String
}

private struct AnchorGridPicker: View {
    @Binding var selection: WindowAnchor

    private let rows: [[AnchorOption]] = [
        [
            AnchorOption(id: .topLeft, label: "TL"), AnchorOption(id: .top, label: "T"),
            AnchorOption(id: .topRight, label: "TR"),
        ],
        [
            AnchorOption(id: .left, label: "L"), AnchorOption(id: .center, label: "C"),
            AnchorOption(id: .right, label: "R"),
        ],
        [
            AnchorOption(id: .bottomLeft, label: "BL"), AnchorOption(id: .bottom, label: "B"),
            AnchorOption(id: .bottomRight, label: "BR"),
        ],
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: SettingsMetrics.rowSpacing) {
            Text("Anchor").font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            ForEach(0..<rows.count, id: \.self) { r in
                HStack(spacing: SettingsMetrics.rowSpacing) {
                    ForEach(rows[r]) { opt in
                        Button(opt.label) { selection = opt.id }
                            .buttonStyle(.bordered)
                            .tint(selection == opt.id ? FlashStyle.accentFill : FlashStyle.fillControl)
                    }
                }
            }
        }
    }
}

private struct LengthFieldRow: View {
    let label: String
    @Binding var value: String
    @Binding var unit: WindowUnit

    var body: some View {
        HStack {
            Text(label).frame(minWidth: SettingsMetrics.controlMinWidth, alignment: .leading)
            TextField(label, text: $value)
            Picker("", selection: $unit) {
                Text("%").tag(WindowUnit.percent)
                Text("pt").tag(WindowUnit.points)
            }
            .labelsHidden()
        }
    }
}
