import FlashCore
import Foundation
import Observation

/// Active tab inside the floating Notes & Tasks window.
public enum NotesWindowTab: String, CaseIterable, Sendable, Identifiable {
    case notes
    case tasks

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .notes: "Notes"
        case .tasks: "Tasks"
        }
    }
}

/// Filter tabs for the local Flash Tasks list.
public enum FlashTaskFilter: String, CaseIterable, Sendable, Identifiable {
    case today
    case upcoming
    case all
    case completed

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .today: "Today"
        case .upcoming: "Upcoming"
        case .all: "All"
        case .completed: "Completed"
        }
    }
}

/// Edit vs rendered preview mode for the Markdown note editor.
public enum NoteEditorMode: String, CaseIterable, Sendable, Identifiable {
    case edit
    case preview

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .edit: "Edit"
        case .preview: "Preview"
        }
    }
}

/// One parsed Markdown block for clean native SwiftUI preview rendering.
public enum MarkdownPreviewBlock: Equatable, Sendable, Identifiable {
    case heading1(id: Int, text: String)
    case heading2(id: Int, text: String)
    case heading3(id: Int, text: String)
    case bullet(id: Int, text: String)
    case quote(id: Int, text: String)
    case code(id: Int, language: String?, text: String)
    case paragraph(id: Int, text: String)

    public var id: Int {
        switch self {
        case .heading1(let id, _), .heading2(let id, _), .heading3(let id, _),
            .bullet(let id, _), .quote(let id, _), .code(let id, _, _), .paragraph(let id, _):
            return id
        }
    }
}

/// State and commands for the always-on-top floating Markdown Notes & Tasks window.
@MainActor
@Observable
public final class NotesWindowModel {
    /// Debounce interval for live Markdown autosave.
    public static let autosaveDelay: Duration = .milliseconds(300)

    @ObservationIgnored private let core: any CoreClient
    @ObservationIgnored private let scheduler: Scheduler
    @ObservationIgnored private let now: () -> Date
    @ObservationIgnored private let exportHandler: @MainActor (_ suggestedName: String, _ markdown: String) -> Bool
    @ObservationIgnored private var autosaveWork: (any ScheduledWork)?
    @ObservationIgnored private var autosaveGeneration: UInt64 = 0

    /// Invoked whenever the user toggles Always on Top so the window controller updates `window.level`.
    @ObservationIgnored public var onAlwaysOnTopChanged: (@MainActor (Bool) -> Void)?
    /// Invoked when the user flips Hide While Screen Sharing so the controller updates `sharingType`.
    @ObservationIgnored public var onHideWhenSharingChanged: (@MainActor (Bool) -> Void)?

    public var activeTab: NotesWindowTab = .notes
    public var isAlwaysOnTop: Bool = true
    /// `notes.hide_when_sharing`.
    public var hideWhenSharing: Bool = false
    /// `notes.move_checked_tasks_down`: All keeps completed tasks, below the open ones.
    public var moveCheckedTasksDown: Bool = false
    public var isSidebarVisible: Bool = true
    public var statusMessage: String?

    // MARK: Notes state

    public private(set) var notes: [FlashNoteItem] = []
    public var searchQuery: String = ""
    public private(set) var selectedNoteID: String?
    public var draftTitle: String = ""
    public var draftBody: String = ""
    public var draftPinned: Bool = false
    public var editorMode: NoteEditorMode = .edit
    public private(set) var isDirty: Bool = false

    // MARK: Tasks state

    public private(set) var tasks: [FlashTaskItem] = []
    public var taskFilter: FlashTaskFilter = .all
    public var focusedTaskID: String?
    public var quickAddText: String = ""
    public var quickAddPriority: FlashTaskPriorityLevel = .none
    public var quickAddDueDate: String = ""

    public init(
        core: any CoreClient,
        scheduler: Scheduler,
        now: @escaping () -> Date = Date.init,
        isAlwaysOnTop: Bool = true,
        exportHandler: @escaping @MainActor (_ suggestedName: String, _ markdown: String) -> Bool = { _, _ in false }
    ) {
        self.core = core
        self.scheduler = scheduler
        self.now = now
        self.isAlwaysOnTop = isAlwaysOnTop
        self.exportHandler = exportHandler
    }

    // MARK: Derived views

    public var todayString: String {
        Self.formatISODate(now())
    }

    public var tomorrowString: String {
        let next = Calendar.current.date(byAdding: .day, value: 1, to: now()) ?? now()
        return Self.formatISODate(next)
    }

    public var filteredNotes: [FlashNoteItem] {
        let needle = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !needle.isEmpty else { return notes }
        return notes.filter {
            $0.title.localizedCaseInsensitiveContains(needle)
                || $0.body.localizedCaseInsensitiveContains(needle)
        }
    }

    public var selectedNote: FlashNoteItem? {
        guard let id = selectedNoteID else { return nil }
        return notes.first { $0.id == id }
    }

    public var filteredTasks: [FlashTaskItem] {
        let today = todayString
        switch taskFilter {
        case .today:
            return tasks.filter { !$0.isCompleted && !$0.dueDate.isEmpty && $0.dueDate <= today }
        case .upcoming:
            return tasks.filter { !$0.isCompleted && !$0.dueDate.isEmpty && $0.dueDate > today }
        case .all:
            return Self.orderedForAll(tasks, moveCheckedDown: moveCheckedTasksDown)
        case .completed:
            return tasks.filter { $0.isCompleted }
        }
    }

    /// All: open tasks only, or open tasks then completed ones (each group in core order) when
    /// checked tasks move down.
    public static func orderedForAll(_ tasks: [FlashTaskItem], moveCheckedDown: Bool) -> [FlashTaskItem] {
        let open = tasks.filter { !$0.isCompleted }
        guard moveCheckedDown else { return open }
        return open + tasks.filter(\.isCompleted)
    }

    public func taskCount(for filter: FlashTaskFilter) -> Int {
        let today = todayString
        switch filter {
        case .today:
            return tasks.count { !$0.isCompleted && !$0.dueDate.isEmpty && $0.dueDate <= today }
        case .upcoming:
            return tasks.count { !$0.isCompleted && !$0.dueDate.isEmpty && $0.dueDate > today }
        case .all:
            return tasks.count { !$0.isCompleted }
        case .completed:
            return tasks.count { $0.isCompleted }
        }
    }

    public var previewBlocks: [MarkdownPreviewBlock] {
        Self.parseMarkdownBlocks(draftBody)
    }

    public var draftWordCount: Int {
        draftBody.split { $0.isWhitespace || $0.isNewline }.count
    }

    public var draftCharCount: Int {
        draftBody.count
    }

    /// Steps note selection through `filteredNotes` without leaving the keyboard (`⌘[` / `⌘]` / `⌥↑↓`).
    @discardableResult
    public func selectAdjacentNote(delta: Int) -> Bool {
        let list = filteredNotes
        guard !list.isEmpty else { return false }
        guard let currentID = selectedNoteID, let index = list.firstIndex(where: { $0.id == currentID }) else {
            selectNote(id: list[0].id)
            return true
        }
        let next = (index + delta + list.count) % list.count
        selectNote(id: list[next].id)
        return true
    }

    /// Deletes the currently selected note, if any (`⌘⌫`).
    public func deleteSelectedNote() {
        guard let id = selectedNoteID else { return }
        deleteNote(id: id)
    }

    /// Steps task focus through `filteredTasks` without leaving the keyboard (`⌥↑↓` / `⌘[` / `⌘]`).
    @discardableResult
    public func selectAdjacentTask(delta: Int) -> Bool {
        let list = filteredTasks
        guard !list.isEmpty else {
            focusedTaskID = nil
            return false
        }
        guard let currentID = focusedTaskID, let index = list.firstIndex(where: { $0.id == currentID }) else {
            focusedTaskID = list[0].id
            return true
        }
        let next = (index + delta + list.count) % list.count
        focusedTaskID = list[next].id
        return true
    }

    /// Toggles completion on the currently focused (or first visible) task (`⌘↵`).
    @discardableResult
    public func toggleFocusedTask() -> Bool {
        let list = filteredTasks
        guard !list.isEmpty else { return false }
        let targetID = focusedTaskID.flatMap { id in list.contains(where: { $0.id == id }) ? id : nil } ?? list[0].id
        toggleTask(id: targetID)
        return true
    }

    /// Deletes the currently focused task (`⌘⌫` in Tasks tab).
    @discardableResult
    public func deleteFocusedTask() -> Bool {
        let list = filteredTasks
        guard !list.isEmpty else { return false }
        let targetIndex = focusedTaskID.flatMap { id in list.firstIndex(where: { $0.id == id }) } ?? 0
        let targetID = list[targetIndex].id
        let nextID: String?
        if list.count > 1 {
            nextID = list[min(targetIndex + 1, list.count - 1)].id
            if nextID == targetID {
                focusedTaskID = list[max(0, targetIndex - 1)].id
            } else {
                focusedTaskID = nextID
            }
        } else {
            focusedTaskID = nil
        }
        deleteTask(id: targetID)
        return true
    }

    /// Cycles the active Tasks filter (`Today -> Upcoming -> All -> Completed`).
    public func cycleTaskFilter(delta: Int) {
        let all = FlashTaskFilter.allCases
        let current = all.firstIndex(of: taskFilter) ?? 0
        let next = (current + delta + all.count) % all.count
        taskFilter = all[next]
        if let first = filteredTasks.first {
            focusedTaskID = first.id
        } else {
            focusedTaskID = nil
        }
    }

    // MARK: Lifecycle & Sync

    public func reloadFromCore() {
        do {
            notes = try core.notesList()
            tasks = try core.tasksList(includeCompleted: true)
            reconcileSelectedNoteAfterReload()
        } catch {
            statusMessage = "Could not load notes or tasks."
        }
    }

    /// Applies an open target string (`""`, `"new"`, `"tab:tasks"`, `"task:<id>"`, or `<note-id>`).
    public func applyOpenTarget(_ target: String) {
        statusMessage = nil
        if target == "new" {
            activeTab = .notes
            createNewNote()
            return
        }
        if target == "tab:tasks" {
            activeTab = .tasks
            return
        }
        if target.hasPrefix("task:") {
            let id = String(target.dropFirst("task:".count))
            activeTab = .tasks
            focusedTaskID = id
            if let task = tasks.first(where: { $0.id == id }), task.isCompleted {
                taskFilter = .completed
            } else {
                taskFilter = .all
            }
            return
        }
        if !target.isEmpty, notes.contains(where: { $0.id == target }) {
            activeTab = .notes
            selectNote(id: target)
            return
        }
        if selectedNoteID == nil, let first = notes.first {
            loadDraft(from: first)
        }
    }

    public func toggleAlwaysOnTop() {
        isAlwaysOnTop.toggle()
        onAlwaysOnTopChanged?(isAlwaysOnTop)
    }

    public func setAlwaysOnTop(_ enabled: Bool) {
        guard isAlwaysOnTop != enabled else { return }
        isAlwaysOnTop = enabled
        onAlwaysOnTopChanged?(enabled)
    }

    /// Reads `[notes]` from the core (open and on `settingsChanged("notes")`).
    public func reloadSettings() {
        hideWhenSharing = core.boolSetting("notes.hide_when_sharing") ?? false
        moveCheckedTasksDown = core.boolSetting("notes.move_checked_tasks_down") ?? false
    }

    public func setHideWhenSharing(_ hide: Bool) {
        guard persist("notes.hide_when_sharing", hide) else { return }
        hideWhenSharing = hide
        onHideWhenSharingChanged?(hide)
    }

    public func setMoveCheckedTasksDown(_ on: Bool) {
        guard persist("notes.move_checked_tasks_down", on) else { return }
        moveCheckedTasksDown = on
    }

    private func persist(_ key: String, _ value: Bool) -> Bool {
        do {
            try core.setSetting(key, TomlList.encodeBool(value))
            return true
        } catch {
            statusMessage = "Could not save the setting."
            return false
        }
    }

    /// Opens today's note, titled with the local date (`2026-12-12`), creating it when no note has
    /// that exact title yet.
    public func openOrCreateDailyNote() {
        flushAutosaveIfNeeded()
        activeTab = .notes
        let title = todayString
        if let existing = notes.first(where: { $0.title == title }) {
            editorMode = .edit
            loadDraft(from: existing)
            return
        }
        do {
            let id = try core.notesSave(id: "", title: title, body: "", pinned: false)
            notes = try core.notesList()
            editorMode = .edit
            if let created = notes.first(where: { $0.id == id }) {
                loadDraft(from: created)
            } else {
                selectedNoteID = id
                draftTitle = title
                draftBody = ""
                draftPinned = false
                isDirty = false
            }
            statusMessage = nil
        } catch {
            statusMessage = "Could not create today's note."
        }
    }

    // MARK: Notes actions

    public func createNewNote() {
        flushAutosaveIfNeeded()
        statusMessage = nil
        do {
            let id = try core.notesSave(id: "", title: "Untitled Note", body: "", pinned: false)
            notes = try core.notesList()
            editorMode = .edit
            if let created = notes.first(where: { $0.id == id }) {
                loadDraft(from: created)
            } else {
                selectedNoteID = id
                draftTitle = "Untitled Note"
                draftBody = ""
                draftPinned = false
                isDirty = false
            }
        } catch {
            statusMessage = "Could not create note."
        }
    }

    public func selectNote(id: String) {
        if id == selectedNoteID { return }
        flushAutosaveIfNeeded()
        statusMessage = nil
        if let found = notes.first(where: { $0.id == id }) {
            loadDraft(from: found)
        }
    }

    public func updateDraftTitle(_ value: String) {
        guard value != draftTitle else { return }
        draftTitle = value
        scheduleAutosave()
    }

    public func updateDraftBody(_ value: String) {
        guard value != draftBody else { return }
        draftBody = value
        scheduleAutosave()
    }

    public func togglePinSelectedNote() {
        guard let id = selectedNoteID else { return }
        draftPinned.toggle()
        isDirty = true
        persistSelectedNote(id: id)
    }

    public func deleteNote(id: String) {
        if id == selectedNoteID {
            cancelAutosave()
            isDirty = false
        }
        statusMessage = nil
        do {
            try core.notesDelete(id: id)
            notes = try core.notesList()
            if selectedNoteID == id {
                if let next = notes.first {
                    loadDraft(from: next)
                } else {
                    clearDraft()
                }
            }
        } catch {
            statusMessage = "Could not delete note."
        }
    }

    @discardableResult
    public func exportSelectedNoteMarkdown() -> Bool {
        flushAutosaveIfNeeded()
        guard let id = selectedNoteID else { return false }
        statusMessage = nil
        do {
            let markdown = try core.notesExportMarkdown(id: id)
            let suggested = Self.suggestedFilename(for: draftTitle)
            let saved = exportHandler(suggested, markdown)
            if saved {
                statusMessage = "Exported Markdown file."
            }
            return saved
        } catch {
            statusMessage = "Could not export note."
            return false
        }
    }

    public func flushAutosaveIfNeeded() {
        cancelAutosave()
        guard isDirty, let id = selectedNoteID else { return }
        persistSelectedNote(id: id)
    }

    private func scheduleAutosave() {
        guard selectedNoteID != nil else { return }
        isDirty = true
        cancelAutosave()
        autosaveGeneration &+= 1
        let expectedGen = autosaveGeneration
        autosaveWork = scheduler.schedule(after: Self.autosaveDelay) { [weak self] in
            guard let self, self.autosaveGeneration == expectedGen else { return }
            self.flushAutosaveIfNeeded()
        }
    }

    private func cancelAutosave() {
        autosaveWork?.cancel()
        autosaveWork = nil
    }

    private func persistSelectedNote(id: String) {
        do {
            _ = try core.notesSave(id: id, title: draftTitle, body: draftBody, pinned: draftPinned)
            isDirty = false
            notes = try core.notesList()
        } catch {
            statusMessage = "Could not save note."
        }
    }

    private func reconcileSelectedNoteAfterReload() {
        guard let id = selectedNoteID else {
            if let first = notes.first {
                loadDraft(from: first)
            }
            return
        }
        guard let existing = notes.first(where: { $0.id == id }) else {
            if let first = notes.first {
                loadDraft(from: first)
            } else {
                clearDraft()
            }
            return
        }
        if !isDirty {
            draftTitle = existing.title
            draftBody = existing.body
            draftPinned = existing.isPinned
        }
    }

    private func loadDraft(from note: FlashNoteItem) {
        selectedNoteID = note.id
        draftTitle = note.title
        draftBody = note.body
        draftPinned = note.isPinned
        isDirty = false
    }

    private func clearDraft() {
        selectedNoteID = nil
        draftTitle = ""
        draftBody = ""
        draftPinned = false
        isDirty = false
    }

    // MARK: Tasks actions

    public func addTaskFromQuickAdd() {
        let trimmed = quickAddText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        statusMessage = nil
        let parsed = Self.parseInlineTask(
            trimmed,
            today: todayString,
            tomorrow: tomorrowString,
            fallbackPriority: quickAddPriority,
            fallbackDue: quickAddDueDate
        )
        guard !parsed.title.isEmpty else { return }
        do {
            let id = try core.tasksSave(
                id: "",
                title: parsed.title,
                notes: "",
                priority: parsed.priority,
                dueDate: parsed.dueDate,
                completed: false
            )
            quickAddText = ""
            quickAddPriority = .none
            quickAddDueDate = ""
            focusedTaskID = id
            tasks = try core.tasksList(includeCompleted: true)
            if taskFilter == .completed {
                taskFilter = .all
            }
        } catch {
            statusMessage = "Could not add task."
        }
    }

    public func toggleTask(id: String) {
        statusMessage = nil
        do {
            _ = try core.tasksToggle(id: id)
            tasks = try core.tasksList(includeCompleted: true)
        } catch {
            statusMessage = "Could not update task."
        }
    }

    public func setTaskPriority(id: String, priority: FlashTaskPriorityLevel) {
        guard let task = tasks.first(where: { $0.id == id }) else { return }
        statusMessage = nil
        do {
            _ = try core.tasksSave(
                id: task.id,
                title: task.title,
                notes: task.notes,
                priority: priority,
                dueDate: task.dueDate,
                completed: task.isCompleted
            )
            tasks = try core.tasksList(includeCompleted: true)
        } catch {
            statusMessage = "Could not update task priority."
        }
    }

    public func setTaskDueDate(id: String, dueDate: String) {
        guard let task = tasks.first(where: { $0.id == id }) else { return }
        statusMessage = nil
        do {
            _ = try core.tasksSave(
                id: task.id,
                title: task.title,
                notes: task.notes,
                priority: task.priority,
                dueDate: dueDate,
                completed: task.isCompleted
            )
            tasks = try core.tasksList(includeCompleted: true)
        } catch {
            statusMessage = "Could not update due date."
        }
    }

    public func deleteTask(id: String) {
        statusMessage = nil
        do {
            try core.tasksDelete(id: id)
            tasks = try core.tasksList(includeCompleted: true)
            if focusedTaskID == id {
                focusedTaskID = nil
            }
        } catch {
            statusMessage = "Could not delete task."
        }
    }

    // MARK: Pure helpers

    public static func formatISODate(_ date: Date) -> String {
        let comps = Calendar.current.dateComponents([.year, .month, .day], from: date)
        let y = comps.year ?? 1970
        let m = comps.month ?? 1
        let d = comps.day ?? 1
        return String(format: "%04d-%02d-%02d", y, m, d)
    }

    public static func suggestedFilename(for title: String) -> String {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let base = trimmed.isEmpty ? "untitled-note" : trimmed
        let invalid = CharacterSet(charactersIn: "/:\\?%*|\"<>")
        let safe = base.components(separatedBy: invalid).joined(separator: "-")
        return safe.hasSuffix(".md") ? safe : "\(safe).md"
    }

    public static func inlineAttributedMarkdown(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace
        )
        return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }

    public static func parseMarkdownBlocks(_ body: String) -> [MarkdownPreviewBlock] {
        var blocks: [MarkdownPreviewBlock] = []
        var nextID = 0
        var inCodeFence = false
        var codeLanguage: String?
        var codeLines: [String] = []

        func push(_ block: MarkdownPreviewBlock) {
            blocks.append(block)
            nextID += 1
        }

        for rawLine in body.split(separator: "\n", omittingEmptySubsequences: false) {
            let line = String(rawLine)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if inCodeFence {
                    push(.code(id: nextID, language: codeLanguage, text: codeLines.joined(separator: "\n")))
                    codeLines.removeAll()
                    codeLanguage = nil
                    inCodeFence = false
                } else {
                    let info = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                    let lang = info.split(whereSeparator: \.isWhitespace).first.map(String.init)
                    codeLanguage = (lang?.isEmpty == false) ? lang?.lowercased() : nil
                    inCodeFence = true
                }
                continue
            }
            if inCodeFence {
                codeLines.append(line)
                continue
            }
            if trimmed.isEmpty {
                continue
            }
            if trimmed.hasPrefix("### ") {
                push(.heading3(id: nextID, text: String(trimmed.dropFirst(4))))
            } else if trimmed.hasPrefix("## ") {
                push(.heading2(id: nextID, text: String(trimmed.dropFirst(3))))
            } else if trimmed.hasPrefix("# ") {
                push(.heading1(id: nextID, text: String(trimmed.dropFirst(2))))
            } else if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") {
                push(.bullet(id: nextID, text: String(trimmed.dropFirst(2))))
            } else if trimmed.hasPrefix("> ") {
                push(.quote(id: nextID, text: String(trimmed.dropFirst(2))))
            } else {
                push(.paragraph(id: nextID, text: line))
            }
        }
        if inCodeFence, !codeLines.isEmpty {
            push(.code(id: nextID, language: codeLanguage, text: codeLines.joined(separator: "\n")))
        }
        return blocks
    }

    private struct ParsedInlineTask {
        var title: String
        var priority: FlashTaskPriorityLevel
        var dueDate: String
    }

    private static func parseInlineTask(
        _ raw: String,
        today: String,
        tomorrow: String,
        fallbackPriority: FlashTaskPriorityLevel,
        fallbackDue: String
    ) -> ParsedInlineTask {
        var priority = fallbackPriority
        var due = fallbackDue
        var words: [String] = []
        for token in raw.split(whereSeparator: \.isWhitespace).map(String.init) {
            switch token.lowercased() {
            case "!high", "p1":
                priority = .high
            case "!med", "!medium", "p2":
                priority = .medium
            case "!low", "p3":
                priority = .low
            case "!none":
                priority = .none
            case "today", "@today":
                due = today
            case "tomorrow", "@tomorrow":
                due = tomorrow
            default:
                if isISODate(token) {
                    due = token
                } else {
                    words.append(token)
                }
            }
        }
        if words.isEmpty {
            return ParsedInlineTask(title: raw, priority: fallbackPriority, dueDate: fallbackDue)
        }
        return ParsedInlineTask(title: words.joined(separator: " "), priority: priority, dueDate: due)
    }

    static func isISODate(_ value: String) -> Bool {
        let parts = value.split(separator: "-", omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0].count == 4, parts[1].count == 2, parts[2].count == 2 else {
            return false
        }
        guard parts.allSatisfy({ $0.allSatisfy { $0.isASCII && $0.isNumber } }) else {
            return false
        }
        guard let year = Int(parts[0]), let month = Int(parts[1]), let day = Int(parts[2]) else {
            return false
        }
        guard (1970...9999).contains(year), (1...12).contains(month), day >= 1 else {
            return false
        }
        return day <= daysInMonth(year: year, month: month)
    }

    private static func daysInMonth(year: Int, month: Int) -> Int {
        switch month {
        case 1, 3, 5, 7, 8, 10, 12: 31
        case 4, 6, 9, 11: 30
        case 2: (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 ? 29 : 28
        default: 0
        }
    }
}
