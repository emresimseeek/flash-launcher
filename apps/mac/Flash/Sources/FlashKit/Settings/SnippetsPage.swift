import AppKit
import FlashCore
import SwiftUI

/// The Snippets page: the expansion switch and its state, the paste threshold, the searchable list
/// and the edit form. Typing here never expands: any Flash window being key turns every key into
/// OTHER for the key watcher.
struct SnippetsPage: View {
    @Bindable var model: SettingsModel
    @Bindable var editor: SnippetEditorModel

    var body: some View {
        SettingsPageLayout(title: "Snippets") {
            SnippetsExpansionSection(model: model, editor: editor)
            SnippetsListSection(editor: editor)
            if editor.isEditing {
                SnippetEditSection(editor: editor)
            }
        }
        .confirmationDialog(
            editor.deleteQuestion,
            isPresented: Binding(get: { editor.pendingDelete != nil }, set: { if !$0 { editor.cancelDelete() } })
        ) {
            Button("Delete", role: .destructive) { editor.confirmDelete() }
            Button("Cancel", role: .cancel) { editor.cancelDelete() }
        }
    }
}

private struct SnippetsExpansionSection: View {
    let model: SettingsModel
    let editor: SnippetEditorModel

    var body: some View {
        StitchSectionCard("Expansion") {
            VStack(alignment: .leading) {
                Toggle(
                    "Expand snippets as you type",
                    isOn: Binding(get: { editor.isExpandOn }, set: { editor.setExpand($0) })
                )
                .accessibilityIdentifier("flash.snippets.expand")
                HStack {
                    Text(model.snippetStatusCaption).font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .accessibilityIdentifier("flash.snippets.status")
                    if model.snippetStatus == .needsPermission && editor.isExpandOn {
                        Button("Open System Settings…") { editor.onOpenPermission?() }
                    }
                    if model.isPasteRefused {
                        Button("Open \(PaneNames.current.pasteboardName)…") { editor.onOpenPasteboardPane?() }
                    }
                }
            }
            StitchMenuPicker(
                "Trigger",
                options: [
                    ("immediately", "Immediately"),
                    ("after_delimiter_keep", "After Delimiter (Keep)"),
                    ("after_delimiter_discard", "After Delimiter (Discard)"),
                ],
                selection: Binding(get: { editor.expansionMode }, set: { editor.setExpansionMode($0) }),
                identifier: "flash.snippets.expansionMode"
            )
            Toggle(
                "Expand within words",
                isOn: Binding(get: { editor.withinWords }, set: { editor.setWithinWords($0) })
            )
            .accessibilityIdentifier("flash.snippets.withinWords")
            VStack(alignment: .leading) {
                HStack {
                    Text("Paste instead of typing from")
                    Spacer()
                    TextField(
                        "", value: Binding(get: { editor.threshold }, set: { editor.setThreshold($0) }),
                        format: .number
                    )
                    .frame(width: SettingsMetrics.controlMinWidth)
                    .accessibilityIdentifier("flash.snippets.threshold")
                    Stepper(
                        "", value: Binding(get: { editor.threshold }, set: { editor.setThreshold($0) }),
                        in: 1...65_537
                    )
                    .labelsHidden()
                }
                Text("characters. Snippets with a line break or tab are always pasted.")
                    .font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                ControlNote(error: editor.thresholdError, warning: nil)
            }
        }
    }
}

private struct SnippetsListSection: View {
    @Bindable var editor: SnippetEditorModel

    var body: some View {
        StitchSectionCard("Your snippets") {
            TextField("Search snippets", text: $editor.search)
                .accessibilityIdentifier("flash.snippets.search")
            Table(editor.filtered, selection: Binding(get: { editor.selection }, set: { editor.select($0) })) {
                TableColumn("Name") { entry in
                    VStack(alignment: .leading) {
                        Text(entry.name)
                        if entry.isDisabled {
                            Text("Not expanding: keyword clashes with an older snippet")
                                .font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                        }
                    }
                }
                TableColumn("Keyword") { entry in Text(entry.keyword).font(FlashTextStyle.keyword) }
                TableColumn("Tags") { entry in
                    Text(TagText.toDisplay(entry.tags)).foregroundStyle(FlashStyle.textSecondary)
                }
                TableColumn("Text") { entry in
                    Text(firstLine(entry.text)).foregroundStyle(FlashStyle.textSecondary)
                }
            }
            .scrollContentBackground(.hidden)
            .frame(minHeight: SettingsMetrics.listMinHeight)
            .accessibilityIdentifier("flash.snippets.table")
            .onDeleteCommand { editor.requestDelete() }
            HStack {
                Button("+") { editor.startNew() }.accessibilityIdentifier("flash.snippets.add")
                Button("−") { editor.requestDelete() }
                    .disabled(editor.selection == nil)
                    .accessibilityIdentifier("flash.snippets.remove")
                Spacer()
                Text(editor.countText).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
    }

    private func firstLine(_ text: String) -> String {
        text.split(whereSeparator: \.isNewline).first.map(String.init) ?? ""
    }
}

private struct SnippetEditSection: View {
    @Bindable var editor: SnippetEditorModel

    var body: some View {
        StitchSectionCard("Edit") {
            TextField("Name", text: $editor.name).accessibilityIdentifier("flash.snippets.name")
            ControlNote(error: editor.nameError, warning: nil)
            TextField("Keyword", text: $editor.keyword)
                .font(FlashTextStyle.keyword)
                .onChange(of: editor.keyword) { editor.keywordChanged() }
                .accessibilityIdentifier("flash.snippets.keyword")
            Text("Leave empty to use this snippet from Search Snippets only.")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            ControlNote(error: editor.keywordError, warning: nil)
                .accessibilityIdentifier("flash.snippets.keyword.error")
            TextField("Tags (comma-separated)", text: $editor.tags)
                .accessibilityIdentifier("flash.snippets.tags")
            PlainSnippetTextEditor(text: $editor.text, identifier: "flash.snippets.text")
                .frame(minHeight: SettingsMetrics.editorMinHeight, maxHeight: SettingsMetrics.editorMaxHeight)
                .onChange(of: editor.text) { editor.updatePreview() }
            ControlNote(error: editor.textError, warning: nil)
            if let preview = editor.preview {
                VStack(alignment: .leading) {
                    Text("Preview")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Text(preview.displayText)
                        .font(FlashTextStyle.note)
                        .accessibilityIdentifier("flash.snippets.preview")
                }
            }
            HStack {
                Menu("Insert Placeholder") {
                    ForEach(SnippetEditorModel.placeholderMenuItems, id: \.snippet) { item in
                        Button(item.title) { editor.insertPlaceholder(item.snippet) }
                    }
                }
                .accessibilityIdentifier("flash.snippets.insertPlaceholder")
                Spacer()
                Button("Revert") { editor.revert() }
                Button("Save") { editor.save() }
                    .keyboardShortcut("s", modifiers: .command)
                    .disabled(!editor.canSave)
                    .accessibilityIdentifier("flash.snippets.save")
            }
        }
    }
}

/// Plain-text snippet body editor with Smart Quotes, Smart Dashes, and automatic text replacement
/// disabled so template placeholders such as `{date format="yyyy-MM-dd"}` keep straight ASCII quotes.
private struct PlainSnippetTextEditor: NSViewRepresentable {
    @Binding var text: String
    let identifier: String

    func makeCoordinator() -> Coordinator {
        Coordinator(text: $text)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = false
        scroll.autohidesScrollers = true
        scroll.borderType = .noBorder
        scroll.drawsBackground = false
        scroll.wantsLayer = true
        scroll.layer?.cornerRadius = SettingsMetrics.pillButtonRadius
        scroll.layer?.borderWidth = PageMetrics.dividerWidth
        scroll.layer?.borderColor = FlashColor.cgColor(FlashColor.strokeControl, for: scroll)
        scroll.layer?.backgroundColor = FlashColor.cgColor(FlashColor.bgElevated, for: scroll)

        let textView = NSTextView()
        textView.delegate = context.coordinator
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.drawsBackground = false
        textView.font = FlashFont.body
        textView.textColor = FlashColor.textPrimary
        textView.insertionPointColor = FlashColor.textPrimary
        textView.textContainerInset = NSSize(width: SettingsMetrics.rowSpacing, height: SettingsMetrics.tabPadV)
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.textContainer?.widthTracksTextView = true
        textView.setAccessibilityIdentifier(identifier)
        textView.string = text

        scroll.documentView = textView
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.text = $text
        guard let textView = scroll.documentView as? NSTextView else { return }
        if textView.string != text {
            textView.string = text
        }
        textView.setAccessibilityIdentifier(identifier)
    }

    @MainActor
    final class Coordinator: NSObject, NSTextViewDelegate {
        var text: Binding<String>

        init(text: Binding<String>) {
            self.text = text
        }

        func textDidChange(_ notification: Notification) {
            guard let textView = notification.object as? NSTextView else { return }
            let next = textView.string
            if text.wrappedValue != next {
                text.wrappedValue = next
            }
        }
    }
}

extension SettingsModel {
    /// The secondary caption under the expansion switch.
    public var snippetStatusCaption: String {
        switch snippetStatus {
        case .expanding: return "Expanding in all apps"
        case .needsPermission: return "Needs permission"
        case .securePaused: return "Paused: secure input is on"
        case .noSnippets: return "No snippets yet"
        case .off: return "Off: snippets stay searchable and pasteable from Flash"
        case .watchersOff: return StatusText.watchersOff
        }
    }
}
