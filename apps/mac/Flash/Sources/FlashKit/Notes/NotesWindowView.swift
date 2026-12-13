import FlashCore
import SwiftUI

/// Always-on-top floating Markdown Notes & Local Flash Tasks window — 100% keyboard-first.
///
/// Shortcuts:
/// `⌘1` Notes · `⌘2` Tasks · `⌘N` New · `⌘F` Search / Quick-Add · `⌘[` / `⌘]` & `⌥↑↓` Switch
/// `⌘P` Preview · `⌘\` Zen Sidebar · `⌘⇧P` Pin Note · `⌘⇧T` Pin Window · `⌘⇧E` Export `.md`
/// `⌘↵` Toggle Task · `⌘⌫` Delete · `Esc` Clear search / Focus editor.
public struct NotesWindowView: View {
    enum FocusField: Hashable {
        case search
        case title
        case editor
        case quickAdd
    }

    @Bindable var model: NotesWindowModel
    @FocusState var focus: FocusField?
    @State private var hoveredNoteID: String?
    @State var hoveredTaskID: String?

    public init(model: NotesWindowModel) {
        self.model = model
    }

    public var body: some View {
        VStack(spacing: 0) {
            toolbar
            hairline
            if let status = model.statusMessage, !status.isEmpty {
                statusBanner(status)
                hairline
            }
            switch model.activeTab {
            case .notes:
                notesSplitView
            case .tasks:
                tasksPane
            }
            hairline
            statusFooter
        }
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .background(keyboardShortcutsLayer)
        .onAppear {
            focusInitialField()
        }
        .onChange(of: model.activeTab) { _, tab in
            switch tab {
            case .notes:
                focus = model.selectedNoteID == nil ? .search : .editor
            case .tasks:
                focus = .quickAdd
            }
        }
        .onExitCommand {
            handleEscape()
        }
    }

    // MARK: Hidden Keyboard Shortcuts Layer (Zero-Mouse Navigation)

    private var keyboardShortcutsLayer: some View {
        ZStack {
            Button("") { model.activeTab = .notes }
                .keyboardShortcut("1", modifiers: .command)
            Button("") { model.activeTab = .tasks }
                .keyboardShortcut("2", modifiers: .command)
            Button("") { handleNewAction() }
                .keyboardShortcut("n", modifiers: .command)
            Button("") { handleSearchAction() }
                .keyboardShortcut("f", modifiers: .command)
            Button("") {
                if model.activeTab == .notes, model.selectedNoteID != nil {
                    model.editorMode = model.editorMode == .edit ? .preview : .edit
                    if model.editorMode == .edit { focus = .editor }
                }
            }
            .keyboardShortcut("p", modifiers: .command)
            Button("") {
                if model.activeTab == .notes {
                    model.isSidebarVisible.toggle()
                }
            }
            .keyboardShortcut("\\", modifiers: .command)
            Button("") { stepSelection(delta: -1) }
                .keyboardShortcut("[", modifiers: .command)
            Button("") { stepSelection(delta: 1) }
                .keyboardShortcut("]", modifiers: .command)
            Button("") { stepSelection(delta: -1) }
                .keyboardShortcut(.upArrow, modifiers: .option)
            Button("") { stepSelection(delta: 1) }
                .keyboardShortcut(.downArrow, modifiers: .option)
            Button("") {
                if model.activeTab == .notes {
                    model.togglePinSelectedNote()
                }
            }
            .keyboardShortcut("p", modifiers: [.command, .shift])
            Button("") { model.toggleAlwaysOnTop() }
                .keyboardShortcut("t", modifiers: [.command, .shift])
            Button("") {
                if model.activeTab == .notes {
                    model.exportSelectedNoteMarkdown()
                }
            }
            .keyboardShortcut("e", modifiers: [.command, .shift])
            Button("") {
                if model.activeTab == .tasks {
                    model.toggleFocusedTask()
                }
            }
            .keyboardShortcut(.return, modifiers: .command)
            Button("") {
                if model.activeTab == .tasks {
                    model.cycleTaskFilter(delta: 1)
                }
            }
            .keyboardShortcut("]", modifiers: [.command, .shift])
            Button("") {
                if model.activeTab == .tasks {
                    model.cycleTaskFilter(delta: -1)
                }
            }
            .keyboardShortcut("[", modifiers: [.command, .shift])
            Button("") {
                if model.activeTab == .notes {
                    model.deleteSelectedNote()
                } else {
                    model.deleteFocusedTask()
                }
            }
            .keyboardShortcut(.delete, modifiers: .command)
        }
        .opacity(0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func focusInitialField() {
        if model.activeTab == .tasks {
            focus = .quickAdd
        } else if model.selectedNoteID != nil {
            focus = model.draftTitle == "Untitled Note" && model.draftBody.isEmpty ? .title : .editor
        } else {
            focus = .search
        }
    }

    private func handleNewAction() {
        if model.activeTab == .notes {
            model.createNewNote()
            focus = .title
        } else {
            focus = .quickAdd
        }
    }

    private func handleSearchAction() {
        if model.activeTab == .notes {
            model.isSidebarVisible = true
            focus = .search
        } else {
            focus = .quickAdd
        }
    }

    private func stepSelection(delta: Int) {
        if model.activeTab == .notes {
            model.selectAdjacentNote(delta: delta)
        } else {
            model.selectAdjacentTask(delta: delta)
        }
    }

    private func handleEscape() {
        if model.activeTab == .notes {
            if focus == .search && !model.searchQuery.isEmpty {
                model.searchQuery = ""
                return
            }
            if focus == .search, model.selectedNoteID != nil {
                focus = .editor
                return
            }
            if model.editorMode == .preview {
                model.editorMode = .edit
                focus = .editor
            }
        } else if !model.quickAddText.isEmpty {
            model.quickAddText = ""
        }
    }

    // MARK: Toolbar

    private var toolbar: some View {
        HStack(spacing: NotesMetrics.spaceSmall) {
            if model.activeTab == .notes {
                Button {
                    model.isSidebarVisible.toggle()
                } label: {
                    Image(systemName: "sidebar.left")
                        .font(FlashTextStyle.onboardingCaption)
                        .foregroundStyle(model.isSidebarVisible ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .frame(width: NotesMetrics.pillHeight, height: NotesMetrics.pillHeight)
                        .background(
                            RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                                .fill(model.isSidebarVisible ? FlashStyle.fillControl : FlashStyle.clear)
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Toggle Sidebar (⌘\\)")
                .accessibilityIdentifier("flash.notes.toggle-sidebar")
            }

            tabSwitcher
            Spacer(minLength: 0)
            if model.activeTab == .notes {
                notesToolbarControls
            }
            hideWhenSharingButton
            pinOnTopButton
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .frame(height: NotesMetrics.toolbarHeight)
        .background(FlashStyle.bgElevated)
    }

    private var tabSwitcher: some View {
        HStack(spacing: NotesMetrics.spaceExtraSmall) {
            ForEach(NotesWindowTab.allCases) { tab in
                let selected = model.activeTab == tab
                Button {
                    model.activeTab = tab
                } label: {
                    Text(tab.title)
                        .font(selected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                        .foregroundStyle(selected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .padding(.horizontal, NotesMetrics.pillPadH)
                        .frame(height: NotesMetrics.pillHeight)
                        .background(
                            RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                                .fill(selected ? FlashStyle.fillSelected : FlashStyle.clear)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                                .strokeBorder(
                                    selected ? FlashStyle.strokeControl : FlashStyle.clear,
                                    lineWidth: NotesMetrics.dividerWidth
                                )
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityIdentifier("flash.notes.tab.\(tab.rawValue)")
            }
        }
        .padding(NotesMetrics.spaceExtraSmall)
        .background(
            RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                .fill(FlashStyle.bgCard)
        )
    }

    @ViewBuilder
    private var notesToolbarControls: some View {
        toolbarPillButton(
            title: "New",
            symbol: "square.and.pencil",
            help: "New Note (⌘N)",
            identifier: "flash.notes.new"
        ) {
            handleNewAction()
        }

        if model.selectedNoteID != nil {
            toolbarPillButton(
                title: model.editorMode == .edit ? "Preview" : "Edit",
                symbol: model.editorMode == .edit ? "eye" : "pencil",
                active: model.editorMode == .preview,
                help: "Toggle Preview (⌘P)",
                identifier: "flash.notes.toggle-preview"
            ) {
                model.editorMode = model.editorMode == .edit ? .preview : .edit
                if model.editorMode == .edit { focus = .editor }
            }

            toolbarPillButton(
                title: "Export",
                symbol: "square.and.arrow.up",
                help: "Export Markdown (⌘⇧E)",
                identifier: "flash.notes.export-md"
            ) {
                model.exportSelectedNoteMarkdown()
            }
        }
    }

    private func toolbarPillButton(
        title: String,
        symbol: String,
        active: Bool = false,
        help: String,
        identifier: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: NotesMetrics.spaceExtraSmall) {
                Image(systemName: symbol)
                    .font(FlashTextStyle.badge)
                Text(title)
                    .font(FlashTextStyle.onboardingCaption)
            }
            .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
            .padding(.horizontal, NotesMetrics.pillPadH)
            .frame(height: NotesMetrics.pillHeight)
            .background(
                RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                    .fill(active ? FlashStyle.fillSelected : FlashStyle.fillControl)
            )
            .overlay(
                RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                    .strokeBorder(
                        active ? FlashStyle.strokeControl : FlashStyle.clear,
                        lineWidth: NotesMetrics.dividerWidth
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(help)
        .accessibilityIdentifier(identifier)
    }

    private var hideWhenSharingButton: some View {
        Button {
            model.setHideWhenSharing(!model.hideWhenSharing)
        } label: {
            Image(systemName: model.hideWhenSharing ? "eye.slash.fill" : "eye")
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(model.hideWhenSharing ? FlashStyle.accentText : FlashStyle.textSecondary)
                .frame(width: NotesMetrics.pillHeight, height: NotesMetrics.pillHeight)
                .background(
                    RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                        .fill(model.hideWhenSharing ? FlashStyle.fillSelected : FlashStyle.clear)
                )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(model.hideWhenSharing ? "Hidden While Screen Sharing: On" : "Hidden While Screen Sharing: Off")
        .accessibilityLabel(model.hideWhenSharing ? "Show While Screen Sharing" : "Hide While Screen Sharing")
        .accessibilityIdentifier("flash.notes.hide-when-sharing")
    }

    private var pinOnTopButton: some View {
        Button {
            model.toggleAlwaysOnTop()
        } label: {
            Image(systemName: model.isAlwaysOnTop ? "pin.fill" : "pin")
                .font(FlashTextStyle.onboardingCaption)
                .foregroundStyle(model.isAlwaysOnTop ? FlashStyle.accentText : FlashStyle.textSecondary)
                .frame(width: NotesMetrics.pillHeight, height: NotesMetrics.pillHeight)
                .background(
                    RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                        .fill(model.isAlwaysOnTop ? FlashStyle.fillSelected : FlashStyle.clear)
                )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(model.isAlwaysOnTop ? "Always on Top: On (⌘⇧T)" : "Always on Top: Off (⌘⇧T)")
        .accessibilityLabel(model.isAlwaysOnTop ? "Unpin Window From Top" : "Pin Window Always on Top")
        .accessibilityIdentifier("flash.notes.always-on-top")
    }

    private func statusBanner(_ message: String) -> some View {
        HStack(spacing: NotesMetrics.spaceSmall) {
            Text(message)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
            Spacer(minLength: 0)
            Button {
                model.statusMessage = nil
            } label: {
                Image(systemName: "xmark")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            .buttonStyle(StitchPlainButtonStyle())
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .padding(.vertical, NotesMetrics.spaceExtraSmall)
        .background(FlashStyle.bgCard)
    }

    // MARK: Notes Tab

    private var notesSplitView: some View {
        HStack(spacing: 0) {
            if model.isSidebarVisible {
                notesSidebar
                verticalHairline
            }
            noteEditorPane
        }
    }

    private var notesSidebar: some View {
        VStack(spacing: NotesMetrics.spaceSmall) {
            HStack(spacing: NotesMetrics.spaceSmall) {
                Image(systemName: "magnifyingglass")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                TextField("Search notes… (⌘F)", text: $model.searchQuery)
                    .textFieldStyle(.plain)
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .focused($focus, equals: .search)
                    .onSubmit {
                        if let first = model.filteredNotes.first {
                            model.selectNote(id: first.id)
                            focus = .editor
                        }
                    }
                    .onKeyPress(.downArrow) {
                        model.selectAdjacentNote(delta: 1)
                        return .handled
                    }
                    .onKeyPress(.upArrow) {
                        model.selectAdjacentNote(delta: -1)
                        return .handled
                    }
                    .accessibilityIdentifier("flash.notes.search")

                if !model.searchQuery.isEmpty {
                    Button {
                        model.searchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                }
            }
            .padding(.horizontal, NotesMetrics.spaceSmall)
            .frame(height: NotesMetrics.searchFieldHeight)
            .background(
                RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                    .fill(FlashStyle.fillField)
            )
            .overlay(
                RoundedRectangle(cornerRadius: NotesMetrics.pillRadius, style: .continuous)
                    .strokeBorder(
                        focus == .search ? FlashStyle.strokeControl : FlashStyle.strokeDivider,
                        lineWidth: NotesMetrics.dividerWidth
                    )
            )
            .padding(.top, NotesMetrics.spaceSmall)
            .padding(.horizontal, NotesMetrics.spaceSmall)

            if model.filteredNotes.isEmpty {
                VStack(spacing: NotesMetrics.spaceSmall) {
                    Spacer(minLength: 0)
                    Text(model.notes.isEmpty ? "No notes yet" : "No matching notes")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                    if model.notes.isEmpty {
                        Button("New Note  ⌘N") {
                            handleNewAction()
                        }
                        .buttonStyle(StitchPrimaryButtonStyle())
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, NotesMetrics.spaceMedium)
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: NotesMetrics.spaceExtraSmall) {
                        ForEach(model.filteredNotes) { note in
                            noteSidebarRow(note)
                        }
                    }
                    .padding(.horizontal, NotesMetrics.spaceSmall)
                    .padding(.bottom, NotesMetrics.spaceSmall)
                }
            }
        }
        .frame(width: NotesMetrics.sidebarWidth)
        .background(FlashStyle.bgSidebar)
    }

    private func noteSidebarRow(_ note: FlashNoteItem) -> some View {
        let selected = model.selectedNoteID == note.id
        let hovered = hoveredNoteID == note.id
        return HStack(spacing: NotesMetrics.spaceExtraSmall) {
            Button {
                model.selectNote(id: note.id)
                focus = .editor
            } label: {
                VStack(alignment: .leading, spacing: NotesMetrics.spaceExtraSmall) {
                    HStack(spacing: NotesMetrics.spaceExtraSmall) {
                        if note.isPinned {
                            Image(systemName: "pin.fill")
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        Text(note.title.isEmpty ? "Untitled Note" : note.title)
                            .font(selected ? FlashTextStyle.onboardingCaptionMedium : FlashTextStyle.onboardingCaption)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(NotesMetrics.singleLine)
                    }
                    Text(firstLine(of: note.body) ?? "No additional text")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .lineLimit(NotesMetrics.singleLine)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, NotesMetrics.spaceSmall)
                .padding(.horizontal, NotesMetrics.spaceSmall)
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if hovered {
                Button {
                    model.deleteNote(id: note.id)
                } label: {
                    Image(systemName: "trash")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .padding(.trailing, NotesMetrics.spaceSmall)
                .help("Delete Note (⌘⌫)")
                .accessibilityLabel("Delete Note")
            }
        }
        .background(
            RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                .fill(
                    selected
                        ? FlashStyle.fillSelected
                        : hovered ? FlashStyle.fillHover : FlashStyle.clear
                )
        )
        .overlay(
            RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                .strokeBorder(
                    selected ? FlashStyle.strokeControl : FlashStyle.clear,
                    lineWidth: NotesMetrics.dividerWidth
                )
        )
        .onHover { inside in
            hoveredNoteID = inside ? note.id : (hoveredNoteID == note.id ? nil : hoveredNoteID)
        }
        .contextMenu {
            Button(note.isPinned ? "Unpin Note" : "Pin Note") {
                model.selectNote(id: note.id)
                model.togglePinSelectedNote()
            }
            Divider()
            Button("Delete Note", role: .destructive) {
                model.deleteNote(id: note.id)
            }
        }
        .accessibilityIdentifier("flash.notes.row.\(note.id)")
    }

    @ViewBuilder
    private var noteEditorPane: some View {
        if model.selectedNoteID == nil {
            VStack(spacing: NotesMetrics.spaceMedium) {
                Spacer(minLength: 0)
                Text("Press ⌘N to start a new Markdown note")
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.textSecondary)
                Button("New Note  ⌘N") {
                    handleNewAction()
                }
                .buttonStyle(StitchPrimaryButtonStyle())
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(FlashStyle.bgWindow)
        } else {
            VStack(spacing: 0) {
                noteTitleBar
                hairline
                if model.editorMode == .edit {
                    markdownEditor
                } else {
                    markdownPreview
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(FlashStyle.bgWindow)
        }
    }

    private var noteTitleBar: some View {
        HStack(spacing: NotesMetrics.spaceSmall) {
            TextField(
                "Note title",
                text: Binding(
                    get: { model.draftTitle },
                    set: { model.updateDraftTitle($0) }
                )
            )
            .textFieldStyle(.plain)
            .font(FlashTextStyle.pageTitle)
            .foregroundStyle(FlashStyle.textPrimary)
            .focused($focus, equals: .title)
            .onSubmit {
                focus = .editor
            }
            .accessibilityIdentifier("flash.notes.title")

            Button {
                model.togglePinSelectedNote()
            } label: {
                Image(systemName: model.draftPinned ? "pin.fill" : "pin")
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(model.draftPinned ? FlashStyle.accentText : FlashStyle.textTertiary)
                    .frame(width: NotesMetrics.pillHeight, height: NotesMetrics.pillHeight)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help(model.draftPinned ? "Unpin Note (⌘⇧P)" : "Pin Note (⌘⇧P)")
            .accessibilityIdentifier("flash.notes.pin-note")
        }
        .padding(.horizontal, NotesMetrics.editorPadding)
        .padding(.vertical, NotesMetrics.spaceMedium)
    }

    private var markdownEditor: some View {
        TextEditor(
            text: Binding(
                get: { model.draftBody },
                set: { model.updateDraftBody($0) }
            )
        )
        .font(FlashTextStyle.body)
        .foregroundStyle(FlashStyle.textPrimary)
        .scrollContentBackground(.hidden)
        .focused($focus, equals: .editor)
        .padding(.horizontal, NotesMetrics.editorPadding)
        .padding(.vertical, NotesMetrics.spaceMedium)
        .background(FlashStyle.bgWindow)
        .accessibilityIdentifier("flash.notes.editor")
    }

    private var markdownPreview: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: NotesMetrics.spaceSmall) {
                if model.previewBlocks.isEmpty {
                    Text("Empty note — press ⌘P to edit")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                } else {
                    ForEach(model.previewBlocks) { block in
                        previewBlockView(block)
                    }
                }
            }
            .frame(maxWidth: NotesMetrics.editorMaxWidth, alignment: .leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(NotesMetrics.editorPadding)
        }
        .accessibilityIdentifier("flash.notes.preview")
    }

    @ViewBuilder
    private func previewBlockView(_ block: MarkdownPreviewBlock) -> some View {
        switch block {
        case .heading1(_, let text):
            Text(NotesWindowModel.inlineAttributedMarkdown(text))
                .font(FlashTextStyle.pageTitle)
                .foregroundStyle(FlashStyle.textPrimary)
        case .heading2(_, let text):
            Text(NotesWindowModel.inlineAttributedMarkdown(text))
                .font(FlashTextStyle.heading)
                .foregroundStyle(FlashStyle.textPrimary)
        case .heading3(_, let text):
            Text(NotesWindowModel.inlineAttributedMarkdown(text))
                .font(FlashTextStyle.subheading)
                .foregroundStyle(FlashStyle.textPrimary)
        case .bullet(_, let text):
            HStack(alignment: .top, spacing: NotesMetrics.spaceSmall) {
                Text("\u{2022}")
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.accentText)
                Text(NotesWindowModel.inlineAttributedMarkdown(text))
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.textPrimary)
            }
        case .quote(_, let text):
            HStack(alignment: .top, spacing: NotesMetrics.spaceSmall) {
                Rectangle()
                    .fill(FlashStyle.accentFill)
                    .frame(width: PageMetrics.quoteBarWidth)
                Text(NotesWindowModel.inlineAttributedMarkdown(text))
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
        case .code(_, _, let text):
            Text(text)
                .font(FlashTextStyle.code)
                .foregroundStyle(FlashStyle.textPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(NotesMetrics.spaceSmall)
                .background(
                    RoundedRectangle(cornerRadius: NotesMetrics.controlRadius, style: .continuous)
                        .fill(FlashStyle.bgCard)
                )
        case .paragraph(_, let text):
            Text(NotesWindowModel.inlineAttributedMarkdown(text))
                .font(FlashTextStyle.body)
                .foregroundStyle(FlashStyle.textPrimary)
        }
    }

    // MARK: Footer Status Bar

    private var statusFooter: some View {
        HStack(spacing: NotesMetrics.spaceSmall) {
            if model.activeTab == .notes, model.selectedNoteID != nil {
                Circle()
                    .fill(model.isDirty ? FlashStyle.statusWarning : FlashStyle.statusSuccess)
                    .frame(width: NotesMetrics.statusDotSize, height: NotesMetrics.statusDotSize)
                Text(model.isDirty ? "Saving\u{2026}" : "Saved")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
                Text("\u{00B7}")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
                Text("\(model.draftWordCount) words \u{00B7} \(model.draftCharCount) chars")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else if model.activeTab == .tasks {
                Text("\(model.filteredTasks.count) tasks")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            Spacer(minLength: 0)

            Text(
                model.activeTab == .notes
                    ? "\u{2318}N New  \u{00B7}  \u{2318}[] Switch  \u{00B7}  \u{2318}P Preview  \u{00B7}  \u{2318}\\ Zen  \u{00B7}  \u{2318}F Search  \u{00B7}  \u{2318}2 Tasks"
                    : "\u{2325}\u{2191}\u{2193} Select  \u{00B7}  \u{2318}\u{21B5} Complete  \u{00B7}  \u{2318}\u{232B} Delete  \u{00B7}  \u{2318}\u{21E7}[] Filter  \u{00B7}  \u{2318}1 Notes"
            )
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textTertiary)
            .lineLimit(NotesMetrics.singleLine)
        }
        .padding(.horizontal, NotesMetrics.spaceMedium)
        .frame(height: NotesMetrics.footerHeight)
        .background(FlashStyle.bgElevated)
    }

    var hairline: some View {
        Rectangle()
            .fill(FlashStyle.strokeDivider)
            .frame(height: NotesMetrics.dividerWidth)
    }

    private var verticalHairline: some View {
        Rectangle()
            .fill(FlashStyle.strokeDivider)
            .frame(width: NotesMetrics.dividerWidth)
    }

    private func firstLine(of text: String) -> String? {
        text.split(separator: "\n")
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .first { !$0.isEmpty }
    }
}
