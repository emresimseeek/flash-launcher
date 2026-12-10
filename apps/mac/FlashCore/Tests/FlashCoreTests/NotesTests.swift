import CFlash
import FlashCore
import Foundation
import Testing

@Suite("Flash Notes & Tasks")
struct NotesTests {
    @Test("Feature bit, scope codes, and C struct sizes match the ABI")
    func abiConstants() {
        #expect(Core.Features.notes.rawValue == 0)
        #expect(Core.Features.notes.flags2 == UInt64(FLASH_CONFIG_FLAG2_NOTES))
        #expect(Core.Features.notes.flags2 == 32)
        #expect(SearchScope.flashNotes.rawValue == FLASH_SCOPE_FLASH_NOTES.rawValue)
        #expect(SearchScope.flashNotes.rawValue == 49)
        #expect(SearchScope.flashTasks.rawValue == FLASH_SCOPE_FLASH_TASKS.rawValue)
        #expect(SearchScope.flashTasks.rawValue == 50)
        #expect(MemoryLayout<FlashNoteRecord>.size == 48)
        #expect(MemoryLayout<FlashNoteInput>.size == 56)
        #expect(MemoryLayout<FlashTaskRecord>.size == 64)
        #expect(MemoryLayout<FlashTaskInput>.size == 80)
    }

    @Test("Notes and Tasks CRUD, Markdown export, toggle, and search scopes round-trip")
    func roundTrip() async throws {
        let dir = testDataDirectory("notes-wrapper-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.notes]) { events.record($0) }

        let noteID = try core.notesSave(title: "Project Plan", body: "# Goals\nShip fast", pinned: true)
        #expect(noteID.count == 32)
        let notes = try core.notesList()
        #expect(notes.count == 1)
        #expect(notes[0].id == noteID)
        #expect(notes[0].title == "Project Plan")
        #expect(notes[0].isPinned == true)

        let md = try core.notesExportMarkdown(id: noteID)
        #expect(md.contains("title: \"Project Plan\""))
        #expect(md.contains("# Goals\nShip fast"))

        let taskID = try core.tasksSave(
            title: "Buy espresso beans",
            notes: "Medium roast",
            priority: .high,
            dueDate: "2026-12-08"
        )
        #expect(taskID.count == 32)
        let active = try core.tasksList(includeCompleted: false)
        #expect(active.count == 1)
        #expect(active[0].priority == .high)

        let nowDone = try core.tasksToggle(id: taskID)
        #expect(nowDone == true)
        #expect(try core.tasksList(includeCompleted: false).isEmpty)
        #expect(try core.tasksList(includeCompleted: true).count == 1)

        // Scope::FlashNotes search finds the saved note.
        let qNotes = try core.search("Goals", scope: .flashNotes)
        let notesBlock = try await events.block(qNotes)
        #expect(notesBlock.count >= 2)
        #expect(try notesBlock.record(at: 0).title == "Project Plan")

        // Scope::FlashTasks quick-add row 0 creates a task immediately.
        let qTasks = try core.search("call dentist !med 2026-12-09", scope: .flashTasks)
        let tasksBlock = try await events.block(qTasks)
        let addAction = try core.activate(
            queryNo: qTasks, blockNo: tasksBlock.blockNo, row: 0, pick: .primary)
        guard case .quickAddFlashTask(let createdTaskID) = addAction else {
            Issue.record("expected quickAddFlashTask, got \(addAction)")
            return
        }
        #expect(createdTaskID.count == 32)

        try core.notesDelete(id: noteID)
        #expect(try core.notesList().isEmpty)
        try core.tasksDelete(id: taskID)
        try core.tasksDelete(id: createdTaskID)
        #expect(try core.tasksList(includeCompleted: true).isEmpty)
    }

    @Test("Without .notes feature bit, APIs and scopes are refused")
    func requiresFeatureBit() throws {
        let dir = testDataDirectory("notes-wrapper-off")
        let core = try Core(dataDirectory: dir) { _ in }
        do {
            _ = try core.notesList()
            Issue.record("expected notFound when .notes bit is off")
        } catch let err {
            #expect(err.kind == .notFound)
        }
        do {
            _ = try core.search("hello", scope: .flashNotes)
            Issue.record("expected invalidArgument for .flashNotes when .notes bit is off")
        } catch let err {
            #expect(err.kind == .invalidArgument)
        }
    }
}
