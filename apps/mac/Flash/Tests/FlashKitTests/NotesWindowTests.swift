import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class FakeNotesActivator: AppActivator {
    var activateCalls = 0
    func activate() { activateCalls += 1 }
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

@MainActor
private func makeLiveNotesCore(
    name: String,
    onEvent: @escaping @Sendable (FlashEvent) -> Void = { _ in }
) throws -> (Core, URL) {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent(
        "flash-notes-kit-\(name)-\(UUID().uuidString)",
        isDirectory: true
    )
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    let core = try Core(dataDirectory: dir, features: [.notes], onEvent: onEvent)
    return (core, dir)
}

@MainActor
private func makeController(
    core: any CoreClient,
    scheduler: ManualScheduler,
    now: @escaping () -> Date = Date.init,
    exportHandler: (@MainActor (_ suggestedName: String, _ markdown: String) -> Bool)? = nil
) -> NotesWindowController {
    let ctrl = NotesWindowController(
        core: core,
        activator: FakeNotesActivator(),
        scheduler: scheduler,
        probe: nil,
        registry: HostedWindows(),
        now: now,
        exportHandler: exportHandler ?? { _, _ in true }
    )
    ctrl.orderFront = { _ in }
    ctrl.isKey = { _ in true }
    return ctrl
}

@Suite("Floating Notes and Tasks Window")
@MainActor
struct NotesWindowTests {
    @Test("window stays unallocated when idle, toggles floating vs normal level, and releases on close")
    func alwaysOnTopWindowLevelAndLifecycle() throws {
        let (core, dir) = try makeLiveNotesCore(name: "lifecycle")
        defer { try? FileManager.default.removeItem(at: dir) }

        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler)

        #expect(!ctrl.isOpen)
        #expect(ctrl.window == nil)
        #expect(ctrl.model == nil)

        ctrl.show()
        #expect(ctrl.isOpen)
        #expect(ctrl.model != nil)
        #expect(ctrl.window?.level == .floating)
        #expect(ctrl.window?.collectionBehavior.contains(.canJoinAllSpaces) == true)

        ctrl.model?.toggleAlwaysOnTop()
        #expect(ctrl.isAlwaysOnTop == false)
        #expect(ctrl.window?.level == .normal)
        #expect(ctrl.window?.collectionBehavior.isEmpty == true)

        ctrl.setAlwaysOnTop(true)
        #expect(ctrl.isAlwaysOnTop == true)
        #expect(ctrl.window?.level == .floating)

        ctrl.close()
        #expect(!ctrl.isOpen)
        #expect(ctrl.window == nil)
        #expect(ctrl.model == nil)
    }

    @Test("notes CRUD, pin ordering, search filter, and 300ms debounced autosave")
    func notesCrudAndDebouncedAutosave() throws {
        let (core, dir) = try makeLiveNotesCore(name: "autosave")
        defer { try? FileManager.default.removeItem(at: dir) }

        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler)
        ctrl.show(target: "new")

        let model = try #require(ctrl.model)
        let firstID = try #require(model.selectedNoteID)
        #expect(model.notes.count == 1)

        model.updateDraftTitle("Release Plan")
        model.updateDraftBody("# Goals\n- Ship notes\n- Ship tasks")
        #expect(model.isDirty)

        // Not persisted yet before 300ms debounce expires.
        scheduler.advance(by: .milliseconds(200))
        #expect(model.isDirty)
        let beforeSave = try core.notesList().first { $0.id == firstID }
        #expect(beforeSave?.title == "Untitled Note")

        // Persisted cleanly once 300ms has elapsed.
        scheduler.advance(by: .milliseconds(150))
        #expect(!model.isDirty)
        let afterSave = try core.notesList().first { $0.id == firstID }
        #expect(afterSave?.title == "Release Plan")
        #expect(afterSave?.body == "# Goals\n- Ship notes\n- Ship tasks")

        // Create second note, verify pin sorts pinned note first and search filters cleanly.
        model.createNewNote()
        let secondID = try #require(model.selectedNoteID)
        model.updateDraftTitle("Shopping List")
        model.updateDraftBody("Coffee beans")
        model.flushAutosaveIfNeeded()

        model.selectNote(id: firstID)
        model.togglePinSelectedNote()
        #expect(model.notes.first?.id == firstID)
        #expect(model.notes.first?.isPinned == true)

        model.searchQuery = "coffee"
        #expect(model.filteredNotes.map(\.id) == [secondID])
        model.searchQuery = ""

        model.deleteNote(id: secondID)
        #expect(model.notes.map(\.id) == [firstID])
        ctrl.close()
    }

    @Test("Markdown export produces YAML frontmatter and body and hands off to save handler")
    func markdownExportFormatting() throws {
        let (core, dir) = try makeLiveNotesCore(name: "export")
        defer { try? FileManager.default.removeItem(at: dir) }

        var exportedName = ""
        var exportedBody = ""
        let scheduler = ManualScheduler()
        let ctrl = makeController(
            core: core,
            scheduler: scheduler,
            exportHandler: { name, md in
                exportedName = name
                exportedBody = md
                return true
            }
        )
        ctrl.show(target: "new")
        let model = try #require(ctrl.model)
        model.updateDraftTitle("Design/Notes")
        model.updateDraftBody("## Summary\n**Bold** and `code`")
        model.togglePinSelectedNote()

        let ok = model.exportSelectedNoteMarkdown()
        #expect(ok)
        #expect(exportedName == "Design-Notes.md")
        #expect(exportedBody.contains("title: \"Design/Notes\""))
        #expect(exportedBody.contains("pinned: true"))
        #expect(exportedBody.contains("## Summary\n**Bold** and `code`"))

        let blocks = model.previewBlocks
        #expect(blocks.count == 2)
        if case .heading2(_, let heading) = blocks[0] {
            #expect(heading == "Summary")
        } else {
            Issue.record("expected heading2 block")
        }
        ctrl.close()
    }

    @Test("tasks quick-add, priority, due dates, Today/Upcoming/All/Completed filters, and toggle")
    func tasksQuickAddFiltersAndToggle() throws {
        let (core, dir) = try makeLiveNotesCore(name: "tasks")
        defer { try? FileManager.default.removeItem(at: dir) }

        var comps = DateComponents()
        comps.year = 2026
        comps.month = 12
        comps.day = 6
        comps.hour = 12
        let fixedDate = Calendar.current.date(from: comps)!

        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler, now: { fixedDate })
        ctrl.show(target: "tab:tasks")
        let model = try #require(ctrl.model)
        #expect(model.activeTab == .tasks)

        // Add one due today (high), one upcoming (medium), one undated (low).
        model.quickAddText = "Ship release !high today"
        model.addTaskFromQuickAdd()

        model.quickAddText = "Write blog post !med tomorrow"
        model.addTaskFromQuickAdd()

        model.quickAddText = "Clean desk"
        model.quickAddPriority = .low
        model.addTaskFromQuickAdd()

        #expect(model.taskCount(for: .today) == 1)
        #expect(model.taskCount(for: .upcoming) == 1)
        #expect(model.taskCount(for: .all) == 3)
        #expect(model.taskCount(for: .completed) == 0)

        model.taskFilter = .today
        #expect(model.filteredTasks.map(\.title) == ["Ship release"])
        #expect(model.filteredTasks.first?.priority == .high)

        model.taskFilter = .upcoming
        #expect(model.filteredTasks.map(\.title) == ["Write blog post"])
        #expect(model.filteredTasks.first?.dueDate == "2026-12-07")

        let todayTaskID = try #require(model.tasks.first(where: { $0.title == "Ship release" })?.id)
        model.toggleTask(id: todayTaskID)
        #expect(model.taskCount(for: .today) == 0)
        #expect(model.taskCount(for: .all) == 2)
        #expect(model.taskCount(for: .completed) == 1)

        model.taskFilter = .completed
        #expect(model.filteredTasks.map(\.id) == [todayTaskID])

        model.deleteTask(id: todayTaskID)
        #expect(model.taskCount(for: .completed) == 0)
        ctrl.close()
    }

    @Test("notesChanged refreshes open window live while keeping unsaved local edits intact")
    func notesChangedLiveRefresh() throws {
        let (core, dir) = try makeLiveNotesCore(name: "live-refresh")
        defer { try? FileManager.default.removeItem(at: dir) }

        let noteID = try core.notesSave(id: "", title: "Initial", body: "v1", pinned: false)
        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler)
        ctrl.show(target: noteID)
        let model = try #require(ctrl.model)
        #expect(model.notes.count == 1)
        #expect(model.draftBody == "v1")

        // External mutation (e.g. launcher quick-add or Sync F2) arrives while window is open.
        _ = try core.notesSave(id: "", title: "Synced Note", body: "from remote", pinned: false)
        _ = try core.tasksSave(id: "", title: "Synced Task", notes: "", priority: .high, dueDate: "", completed: false)
        ctrl.handleNotesChanged()

        #expect(model.notes.count == 2)
        #expect(model.tasks.count == 1)
        #expect(model.tasks.first?.title == "Synced Task")

        // Local unsaved draft is preserved across refresh.
        model.updateDraftBody("unsaved typing")
        #expect(model.isDirty)
        ctrl.handleNotesChanged()
        #expect(model.draftBody == "unsaved typing")

        ctrl.close()
    }

    @Test("quick-add validates strict civil ISO dates and preserves token-only input literally")
    func quickAddDateValidationAndTokenOnlyFallback() throws {
        let (core, dir) = try makeLiveNotesCore(name: "quick-add-dates")
        defer { try? FileManager.default.removeItem(at: dir) }

        #expect(NotesWindowModel.isISODate("2024-02-29"))
        #expect(NotesWindowModel.isISODate("2000-02-29"))
        #expect(NotesWindowModel.isISODate("1970-01-01"))
        #expect(!NotesWindowModel.isISODate("2025-02-29"))
        #expect(!NotesWindowModel.isISODate("2100-02-29"))
        #expect(!NotesWindowModel.isISODate("2026-02-31"))
        #expect(!NotesWindowModel.isISODate("1969-12-31"))
        #expect(!NotesWindowModel.isISODate("2026-+1-+1"))
        #expect(!NotesWindowModel.isISODate("+026-01-01"))
        #expect(!NotesWindowModel.isISODate("--2026-01-01"))
        #expect(!NotesWindowModel.isISODate("٢٠٢٦-٠١-٠١"))

        var comps = DateComponents()
        comps.year = 2026
        comps.month = 12
        comps.day = 6
        comps.hour = 12
        let fixedDate = Calendar.current.date(from: comps)!

        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler, now: { fixedDate })
        ctrl.show(target: "tab:tasks")
        let model = try #require(ctrl.model)

        // Invalid calendar date stays in the title instead of failing core save.
        model.quickAddText = "Review budget 2026-02-31"
        model.addTaskFromQuickAdd()
        #expect(model.statusMessage == nil)
        let invalidDateTask = try #require(model.tasks.first { $0.title == "Review budget 2026-02-31" })
        #expect(invalidDateTask.dueDate.isEmpty)

        // Leap-year date is accepted; non-leap-year Feb 29 stays part of the title.
        model.quickAddText = "Audit leap 2024-02-29"
        model.addTaskFromQuickAdd()
        let leapTask = try #require(model.tasks.first { $0.title == "Audit leap" })
        #expect(leapTask.dueDate == "2024-02-29")

        model.quickAddText = "Audit non-leap 2025-02-29"
        model.addTaskFromQuickAdd()
        let nonLeapTask = try #require(model.tasks.first { $0.title == "Audit non-leap 2025-02-29" })
        #expect(nonLeapTask.dueDate.isEmpty)

        // Token-only input keeps raw title and fallback priority/due instead of parsed tokens.
        model.quickAddText = "!high tomorrow"
        model.addTaskFromQuickAdd()
        let tokenOnlyDefault = try #require(model.tasks.first { $0.title == "!high tomorrow" })
        #expect(tokenOnlyDefault.priority == .none)
        #expect(tokenOnlyDefault.dueDate.isEmpty)

        model.quickAddText = "!high tomorrow"
        model.quickAddPriority = .low
        model.quickAddDueDate = "2026-12-10"
        model.addTaskFromQuickAdd()
        let tokenOnlyFallbacks = model.tasks.filter { $0.title == "!high tomorrow" }
        #expect(tokenOnlyFallbacks.count == 2)
        #expect(tokenOnlyFallbacks.contains { $0.priority == .low && $0.dueDate == "2026-12-10" })

        ctrl.close()
    }

    @Test("keyboard helpers cycle notes, tasks, filters, and compute live word/char counts")
    func keyboardNavigationHelpers() throws {
        let (core, dir) = try makeLiveNotesCore(name: "keyboard-nav")
        defer { try? FileManager.default.removeItem(at: dir) }

        let scheduler = ManualScheduler()
        let ctrl = makeController(core: core, scheduler: scheduler)
        ctrl.show(target: "new")
        let model = try #require(ctrl.model)

        let firstID = try #require(model.selectedNoteID)
        model.updateDraftTitle("First Note")
        model.updateDraftBody("one two three four")
        #expect(model.draftWordCount == 4)
        #expect(model.draftCharCount == 18)

        model.createNewNote()
        let secondID = try #require(model.selectedNoteID)
        model.updateDraftTitle("Second Note")
        #expect(secondID != firstID)

        #expect(model.selectAdjacentNote(delta: 1))
        #expect(model.selectedNoteID == firstID)
        #expect(model.selectAdjacentNote(delta: -1))
        #expect(model.selectedNoteID == secondID)

        model.activeTab = .tasks
        model.quickAddText = "Alpha task"
        model.addTaskFromQuickAdd()
        let alphaID = try #require(model.focusedTaskID)
        model.quickAddText = "Beta task"
        model.addTaskFromQuickAdd()
        let betaID = try #require(model.focusedTaskID)
        #expect(betaID != alphaID)

        #expect(model.selectAdjacentTask(delta: 1))
        #expect(model.focusedTaskID == alphaID)
        #expect(model.toggleFocusedTask())
        #expect(model.tasks.first { $0.id == alphaID }?.isCompleted == true)

        model.cycleTaskFilter(delta: 1)
        #expect(model.taskFilter == .completed)
        #expect(model.deleteFocusedTask())
        #expect(model.tasks.contains { $0.id == alphaID } == false)

        ctrl.close()
    }
}
