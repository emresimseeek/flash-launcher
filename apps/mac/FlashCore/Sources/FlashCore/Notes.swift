import CFlash
import Foundation

/// Priority level of a local Flash task (`FlashTaskPriority`).
public enum FlashTaskPriorityLevel: UInt32, Sendable, Equatable, CaseIterable, Identifiable {
    case none = 0
    case low = 1
    case medium = 2
    case high = 3

    public var id: UInt32 { rawValue }

    init(native: UInt32) {
        self = FlashTaskPriorityLevel(rawValue: native) ?? .none
    }

    public var displayName: String {
        switch self {
        case .none: return "None"
        case .low: return "Low"
        case .medium: return "Medium"
        case .high: return "High"
        }
    }
}

/// One live first-party Markdown note returned by `Core.notesList()`.
public struct FlashNoteItem: Sendable, Equatable, Identifiable {
    public let id: String
    public let title: String
    public let body: String
    public let isPinned: Bool
    public let createdAtMs: Int64
    public let updatedAtMs: Int64

    public init(
        id: String,
        title: String,
        body: String,
        isPinned: Bool,
        createdAtMs: Int64,
        updatedAtMs: Int64
    ) {
        self.id = id
        self.title = title
        self.body = body
        self.isPinned = isPinned
        self.createdAtMs = createdAtMs
        self.updatedAtMs = updatedAtMs
    }
}

/// One live first-party Flash task returned by `Core.tasksList(includeCompleted:)`.
public struct FlashTaskItem: Sendable, Equatable, Identifiable {
    public let id: String
    public let title: String
    public let notes: String
    public let priority: FlashTaskPriorityLevel
    public let dueDate: String
    public let isCompleted: Bool
    public let completedAtMs: Int64
    public let createdAtMs: Int64
    public let updatedAtMs: Int64

    public init(
        id: String,
        title: String,
        notes: String,
        priority: FlashTaskPriorityLevel,
        dueDate: String,
        isCompleted: Bool,
        completedAtMs: Int64,
        createdAtMs: Int64,
        updatedAtMs: Int64
    ) {
        self.id = id
        self.title = title
        self.notes = notes
        self.priority = priority
        self.dueDate = dueDate
        self.isCompleted = isCompleted
        self.completedAtMs = completedAtMs
        self.createdAtMs = createdAtMs
        self.updatedAtMs = updatedAtMs
    }
}

extension Core {
    /// Lists all live first-party Markdown notes (pinned first, then newest updated).
    public func notesList() throws(FlashError) -> [FlashNoteItem] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_notes_list(handle, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_FLASH_NOTES.rawValue,
            minimumRecordSize: MemoryLayout<FlashNoteRecord>.size
        ) { list throws(FlashError) in
            var out: [FlashNoteItem] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let raw = list.record(i, as: FlashNoteRecord.self)
                out.append(
                    FlashNoteItem(
                        id: try list.text(raw.id),
                        title: try list.text(raw.title),
                        body: try list.text(raw.body),
                        isPinned: (raw.flags & UInt32(FLASH_NOTE_FLAG_PINNED)) != 0,
                        createdAtMs: raw.created_at,
                        updatedAtMs: raw.updated_at
                    ))
            }
            return out
        }
    }

    /// Creates a new note (when `id` is empty) or updates an existing note; returns its id.
    @discardableResult
    public func notesSave(
        id: String = "",
        title: String,
        body: String,
        pinned: Bool = false
    ) throws(FlashError) -> String {
        var outID = FlashStr(ptr: nil, len: 0)
        var idCopy = id
        var titleCopy = title
        var bodyCopy = body
        try idCopy.withTypedUTF8 { idBuf throws(FlashError) in
            try titleCopy.withTypedUTF8 { titleBuf throws(FlashError) in
                try bodyCopy.withTypedUTF8 { bodyBuf throws(FlashError) in
                    var input = FlashNoteInput(
                        struct_size: UInt32(MemoryLayout<FlashNoteInput>.size),
                        flags: pinned ? UInt32(FLASH_NOTE_FLAG_PINNED) : 0,
                        id: FlashStr(ptr: idBuf.baseAddress, len: idBuf.count),
                        title: FlashStr(ptr: titleBuf.baseAddress, len: titleBuf.count),
                        body: FlashStr(ptr: bodyBuf.baseAddress, len: bodyBuf.count)
                    )
                    try check { flash_notes_save(handle, &input, &outID, $0) }
                }
            }
        }
        defer { flash_string_free(outID) }
        return string(outID)
    }

    /// Soft-deletes the note with `id`.
    public func notesDelete(id: String) throws(FlashError) {
        var idCopy = id
        try idCopy.withTypedUTF8 { buf throws(FlashError) in
            try check { flash_notes_delete(handle, buf.baseAddress, buf.count, $0) }
        }
    }

    /// Formats one live note as YAML frontmatter + Markdown text.
    public func notesExportMarkdown(id: String) throws(FlashError) -> String {
        var outMD = FlashStr(ptr: nil, len: 0)
        var idCopy = id
        try idCopy.withTypedUTF8 { buf throws(FlashError) in
            try check { flash_notes_export_md(handle, buf.baseAddress, buf.count, &outMD, $0) }
        }
        defer { flash_string_free(outMD) }
        return string(outMD)
    }

    /// Lists live first-party tasks; includes completed tasks when `includeCompleted` is true.
    public func tasksList(includeCompleted: Bool = false) throws(FlashError) -> [FlashTaskItem] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        let flags: UInt32 = includeCompleted ? UInt32(FLASH_TASKS_LIST_FLAG_INCLUDE_COMPLETED) : 0
        try check { flash_tasks_list(handle, flags, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_FLASH_TASKS.rawValue,
            minimumRecordSize: MemoryLayout<FlashTaskRecord>.size
        ) { list throws(FlashError) in
            var out: [FlashTaskItem] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let raw = list.record(i, as: FlashTaskRecord.self)
                out.append(
                    FlashTaskItem(
                        id: try list.text(raw.id),
                        title: try list.text(raw.title),
                        notes: try list.text(raw.notes),
                        priority: FlashTaskPriorityLevel(native: raw.priority),
                        dueDate: try list.text(raw.due_date),
                        isCompleted: (raw.flags & UInt32(FLASH_TASK_FLAG_COMPLETED)) != 0,
                        completedAtMs: raw.completed_at,
                        createdAtMs: raw.created_at,
                        updatedAtMs: raw.updated_at
                    ))
            }
            return out
        }
    }

    /// Creates a new task (when `id` is empty) or updates an existing task; returns its id.
    @discardableResult
    public func tasksSave(
        id: String = "",
        title: String,
        notes: String = "",
        priority: FlashTaskPriorityLevel = .none,
        dueDate: String = "",
        completed: Bool = false
    ) throws(FlashError) -> String {
        var outID = FlashStr(ptr: nil, len: 0)
        var idCopy = id
        var titleCopy = title
        var notesCopy = notes
        var dueCopy = dueDate
        try idCopy.withTypedUTF8 { idBuf throws(FlashError) in
            try titleCopy.withTypedUTF8 { titleBuf throws(FlashError) in
                try notesCopy.withTypedUTF8 { notesBuf throws(FlashError) in
                    try dueCopy.withTypedUTF8 { dueBuf throws(FlashError) in
                        var input = FlashTaskInput(
                            struct_size: UInt32(MemoryLayout<FlashTaskInput>.size),
                            priority: priority.rawValue,
                            flags: completed ? UInt32(FLASH_TASK_FLAG_COMPLETED) : 0,
                            reserved: 0,
                            id: FlashStr(ptr: idBuf.baseAddress, len: idBuf.count),
                            title: FlashStr(ptr: titleBuf.baseAddress, len: titleBuf.count),
                            notes: FlashStr(ptr: notesBuf.baseAddress, len: notesBuf.count),
                            due_date: FlashStr(ptr: dueBuf.baseAddress, len: dueBuf.count)
                        )
                        try check { flash_tasks_save(handle, &input, &outID, $0) }
                    }
                }
            }
        }
        defer { flash_string_free(outID) }
        return string(outID)
    }

    /// Toggles completion of the task with `id`; returns its new completion state.
    @discardableResult
    public func tasksToggle(id: String) throws(FlashError) -> Bool {
        var completed: UInt32 = 0
        var idCopy = id
        try idCopy.withTypedUTF8 { buf throws(FlashError) in
            try check { flash_tasks_toggle(handle, buf.baseAddress, buf.count, &completed, $0) }
        }
        return completed != 0
    }

    /// Soft-deletes the task with `id`.
    public func tasksDelete(id: String) throws(FlashError) {
        var idCopy = id
        try idCopy.withTypedUTF8 { buf throws(FlashError) in
            try check { flash_tasks_delete(handle, buf.baseAddress, buf.count, $0) }
        }
    }
}
