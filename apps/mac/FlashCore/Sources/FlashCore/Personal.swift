import CFlash

/// Whether a `ContactRecord` represents an email address or a phone number.
public enum ContactValueKind: UInt32, Sendable, Equatable {
    case email = 1
    case phone = 2
}

/// One contact value record handed to `Core.setContacts`.
public struct ContactRecord: Sendable, Equatable {
    public let token: String
    public let name: String
    public let organization: String
    public let nickname: String
    public let value: String
    public let label: String
    public let valueKind: ContactValueKind

    public init(
        token: String,
        name: String,
        organization: String = "",
        nickname: String = "",
        value: String,
        label: String = "",
        valueKind: ContactValueKind
    ) {
        self.token = token
        self.name = name
        self.organization = organization
        self.nickname = nickname
        self.value = value
        self.label = label
        self.valueKind = valueKind
    }
}

private struct PackedContactSpans {
    let token: TextPacker.Span
    let name: TextPacker.Span
    let organization: TextPacker.Span
    let nickname: TextPacker.Span
    let value: TextPacker.Span
    let label: TextPacker.Span
    let valueKind: UInt32
}

extension Core {
    /// Replaces the RAM-only contacts feed searched by `.contacts` (`[]` clears it).
    public func setContacts(_ records: [ContactRecord]) throws(FlashError) {
        let stride = MemoryLayout<FlashContactRecord>.stride
        if records.isEmpty {
            try check { flash_contacts_set(handle, nil, 0, stride, $0) }
            return
        }
        var packer = TextPacker()
        var spans: [PackedContactSpans] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append(
                PackedContactSpans(
                    token: packer.append(rec.token),
                    name: packer.append(rec.name),
                    organization: packer.append(rec.organization),
                    nickname: packer.append(rec.nickname),
                    value: packer.append(rec.value),
                    label: packer.append(rec.label),
                    valueKind: rec.valueKind.rawValue
                ))
        }
        try packer.withBytes { buf throws(FlashError) in
            let native = spans.map { s in
                FlashContactRecord(
                    token: TextPacker.slice(s.token, in: buf),
                    name: TextPacker.slice(s.name, in: buf),
                    organization: TextPacker.slice(s.organization, in: buf),
                    nickname: TextPacker.slice(s.nickname, in: buf),
                    value: TextPacker.slice(s.value, in: buf),
                    label: TextPacker.slice(s.label, in: buf),
                    value_kind: s.valueKind
                )
            }
            try native.withUnsafeBufferPointer { ptr throws(FlashError) in
                try check {
                    flash_contacts_set(handle, ptr.baseAddress, records.count, stride, $0)
                }
            }
        }
    }
}

/// One reminder record handed inside `ReminderFeed` to `Core.setReminders`.
public struct ReminderRecord: Sendable, Equatable {
    public let token: String
    public let title: String
    public let listName: String
    public let dueLocalDay: Int32?
    public let dueLocalMinute: UInt16?
    public let isCompleted: Bool

    public init(
        token: String,
        title: String,
        listName: String,
        dueLocalDay: Int32? = nil,
        dueLocalMinute: UInt16? = nil,
        isCompleted: Bool = false
    ) {
        self.token = token
        self.title = title
        self.listName = listName
        self.dueLocalDay = dueLocalDay
        self.dueLocalMinute = dueLocalMinute
        self.isCompleted = isCompleted
    }
}

/// Replacement reminders feed passed to `Core.setReminders`.
public struct ReminderFeed: Sendable, Equatable {
    public let todayLocalDay: Int32
    public let nowLocalMinute: UInt32
    public let defaultList: String
    public let records: [ReminderRecord]

    public init(
        todayLocalDay: Int32,
        nowLocalMinute: UInt32,
        defaultList: String = "",
        records: [ReminderRecord]
    ) {
        self.todayLocalDay = todayLocalDay
        self.nowLocalMinute = nowLocalMinute
        self.defaultList = defaultList
        self.records = records
    }

    /// Empty feed used when clearing RAM on scope leave or panel hide.
    public static let empty = ReminderFeed(
        todayLocalDay: 0,
        nowLocalMinute: 0,
        defaultList: "",
        records: []
    )
}

private struct PackedReminderSpans {
    let token: TextPacker.Span
    let title: TextPacker.Span
    let listName: TextPacker.Span
    let dueLocalDay: Int32
    let dueLocalMinute: UInt16
    let flags: UInt16
}

extension Core {
    /// Replaces the RAM-only reminders feed searched by `.reminders` and `.reminderAdd`.
    public func setReminders(_ feed: ReminderFeed) throws(FlashError) {
        let recordStride = MemoryLayout<FlashReminderRecord>.stride
        let feedSize = UInt32(MemoryLayout<FlashReminderFeed>.size)
        var packer = TextPacker()
        let defaultListSpan = packer.append(feed.defaultList)
        var spans: [PackedReminderSpans] = []
        spans.reserveCapacity(feed.records.count)
        for rec in feed.records {
            spans.append(
                PackedReminderSpans(
                    token: packer.append(rec.token),
                    title: packer.append(rec.title),
                    listName: packer.append(rec.listName),
                    dueLocalDay: rec.dueLocalDay ?? CoreLimits.noLocalDay,
                    dueLocalMinute: rec.dueLocalMinute ?? UInt16(FLASH_NO_LOCAL_MINUTE),
                    flags: rec.isCompleted ? UInt16(FLASH_REMINDER_FLAG_COMPLETED) : 0
                ))
        }
        try packer.withBytes { buf throws(FlashError) in
            let defaultListStr = TextPacker.slice(defaultListSpan, in: buf)
            if spans.isEmpty {
                var rawFeed = FlashReminderFeed(
                    struct_size: feedSize,
                    today_local_day: feed.todayLocalDay,
                    now_local_minute: feed.nowLocalMinute,
                    default_list: defaultListStr,
                    records: nil,
                    count: 0,
                    record_size: recordStride
                )
                try check { flash_reminders_set(handle, &rawFeed, $0) }
                return
            }
            let native = spans.map { s in
                FlashReminderRecord(
                    token: TextPacker.slice(s.token, in: buf),
                    title: TextPacker.slice(s.title, in: buf),
                    list_name: TextPacker.slice(s.listName, in: buf),
                    due_local_day: s.dueLocalDay,
                    due_local_minute: s.dueLocalMinute,
                    flags: s.flags
                )
            }
            try native.withUnsafeBufferPointer { ptr throws(FlashError) in
                var rawFeed = FlashReminderFeed(
                    struct_size: feedSize,
                    today_local_day: feed.todayLocalDay,
                    now_local_minute: feed.nowLocalMinute,
                    default_list: defaultListStr,
                    records: ptr.baseAddress,
                    count: native.count,
                    record_size: recordStride
                )
                try check { flash_reminders_set(handle, &rawFeed, $0) }
            }
        }
    }
}

/// One note record handed inside `AppNoteFeed` to `Core.setAppNotes(_:)`.
public struct AppNoteRecord: Sendable, Equatable {
    public let token: String
    public let title: String
    public let folder: String
    public let modifiedLocalDay: Int32?
    public let modifiedLocalMinute: UInt16?
    public let isLocked: Bool

    public init(
        token: String,
        title: String,
        folder: String = "",
        modifiedLocalDay: Int32? = nil,
        modifiedLocalMinute: UInt16? = nil,
        isLocked: Bool = false
    ) {
        self.token = token
        self.title = title
        self.folder = folder
        self.modifiedLocalDay = modifiedLocalDay
        self.modifiedLocalMinute = modifiedLocalMinute
        self.isLocked = isLocked
    }
}

/// Replacement notes feed passed to `Core.setAppNotes(_:)`.
public struct AppNoteFeed: Sendable, Equatable {
    public let todayLocalDay: Int32
    public let nowLocalMinute: UInt32
    public let defaultFolder: String
    public let records: [AppNoteRecord]

    public init(
        todayLocalDay: Int32,
        nowLocalMinute: UInt32,
        defaultFolder: String = "",
        records: [AppNoteRecord]
    ) {
        self.todayLocalDay = todayLocalDay
        self.nowLocalMinute = nowLocalMinute
        self.defaultFolder = defaultFolder
        self.records = records
    }

    /// Empty feed used when clearing RAM on scope leave or panel hide.
    public static let empty = AppNoteFeed(
        todayLocalDay: 0,
        nowLocalMinute: 0,
        defaultFolder: "",
        records: []
    )
}

private struct PackedAppNoteSpans {
    let token: TextPacker.Span
    let title: TextPacker.Span
    let folder: TextPacker.Span
    let modifiedLocalDay: Int32
    let modifiedLocalMinute: UInt16
    let flags: UInt16
}

extension Core {
    /// Replaces the RAM-only notes feed searched by `.appNotes` and `.appNoteCreate`.
    public func setAppNotes(_ feed: AppNoteFeed) throws(FlashError) {
        let recordStride = MemoryLayout<FlashAppNoteRecord>.stride
        let feedSize = UInt32(MemoryLayout<FlashAppNoteFeed>.size)
        var packer = TextPacker()
        let defaultFolderSpan = packer.append(feed.defaultFolder)
        var spans: [PackedAppNoteSpans] = []
        spans.reserveCapacity(feed.records.count)
        for rec in feed.records {
            spans.append(
                PackedAppNoteSpans(
                    token: packer.append(rec.token),
                    title: packer.append(rec.title),
                    folder: packer.append(rec.folder),
                    modifiedLocalDay: rec.modifiedLocalDay ?? CoreLimits.noLocalDay,
                    modifiedLocalMinute: rec.modifiedLocalMinute ?? UInt16(FLASH_NO_LOCAL_MINUTE),
                    flags: rec.isLocked ? UInt16(FLASH_APP_NOTE_FLAG_LOCKED) : 0
                ))
        }
        try packer.withBytes { buf throws(FlashError) in
            let defaultFolderStr = TextPacker.slice(defaultFolderSpan, in: buf)
            if spans.isEmpty {
                var rawFeed = FlashAppNoteFeed(
                    struct_size: feedSize,
                    today_local_day: feed.todayLocalDay,
                    now_local_minute: feed.nowLocalMinute,
                    default_folder: defaultFolderStr,
                    records: nil,
                    count: 0,
                    record_size: recordStride
                )
                try check { flash_app_notes_set(handle, &rawFeed, $0) }
                return
            }
            let native = spans.map { s in
                FlashAppNoteRecord(
                    token: TextPacker.slice(s.token, in: buf),
                    title: TextPacker.slice(s.title, in: buf),
                    folder: TextPacker.slice(s.folder, in: buf),
                    modified_local_day: s.modifiedLocalDay,
                    modified_local_minute: s.modifiedLocalMinute,
                    flags: s.flags
                )
            }
            try native.withUnsafeBufferPointer { ptr throws(FlashError) in
                var rawFeed = FlashAppNoteFeed(
                    struct_size: feedSize,
                    today_local_day: feed.todayLocalDay,
                    now_local_minute: feed.nowLocalMinute,
                    default_folder: defaultFolderStr,
                    records: ptr.baseAddress,
                    count: native.count,
                    record_size: recordStride
                )
                try check { flash_app_notes_set(handle, &rawFeed, $0) }
            }
        }
    }
}
