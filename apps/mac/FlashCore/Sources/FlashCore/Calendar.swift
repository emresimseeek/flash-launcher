import CFlash
import Foundation

/// Calendar provider kind (`FlashCalendarProvider`).
public enum CalendarProvider: UInt32, Sendable, Equatable, CaseIterable {
    case google = 1
    case microsoft = 2
    case icloud = 3

    init?(native: UInt32) {
        self.init(rawValue: native)
    }

    public var displayName: String {
        switch self {
        case .google: return "Google Calendar"
        case .microsoft: return "Outlook"
        case .icloud: return "iCloud"
        }
    }
}

/// Lifecycle state of a connected calendar account (`FlashCalendarAccountState`).
public enum CalendarAccountState: UInt32, Sendable, Equatable {
    case connected = 0
    case authorizing = 1
    case checking = 2
    case needsSignIn = 3
    case needsPassword = 4

    init(native: UInt32) {
        self = CalendarAccountState(rawValue: native) ?? .needsSignIn
    }
}

/// Last failure reason for a calendar account (`FlashCalendarReason`).
public enum CalendarReason: UInt32, Sendable, Equatable {
    case none = 0
    case offline = 1
    case proxy = 2
    case proxyAutoUnsupported = 3
    case tls = 4
    case declined = 5
    case timeout = 6
    case wrongPassword = 7
    case adminConsent = 8
    case rateLimited = 9
    case server = 10
    case secretStore = 11

    init(native: UInt32) {
        self = CalendarReason(rawValue: native) ?? .server
    }
}

/// One-shot notice bits delivered on `FlashEvent.calendarChanged` (`FLASH_CALENDAR_NOTICE_*`).
public struct CalendarNotices: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let openSettings = CalendarNotices(rawValue: UInt32(FLASH_CALENDAR_NOTICE_OPEN_SETTINGS))
}

/// Visibility and capability flags for a calendar (`FLASH_CALENDAR_FLAG_*`).
public struct CalendarFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let shown = CalendarFlags(rawValue: UInt32(FLASH_CALENDAR_FLAG_SHOWN))
    public static let defaultCalendar = CalendarFlags(rawValue: UInt32(FLASH_CALENDAR_FLAG_DEFAULT))
    public static let writable = CalendarFlags(rawValue: UInt32(FLASH_CALENDAR_FLAG_WRITABLE))
}

/// Flags on a cached calendar event (`FLASH_CALENDAR_EVENT_FLAG_*`).
public struct CalendarEventFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let allDay = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_ALL_DAY))
    public static let recurring = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_RECURRING))
    public static let organizer = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_ORGANIZER))
    public static let readOnly = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_READ_ONLY))
    public static let needsResponse = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_NEEDS_RESPONSE))
    public static let declined = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_DECLINED))
    public static let hasAttendees = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_HAS_ATTENDEES))
    public static let invitation = CalendarEventFlags(rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_INVITATION))
    public static let guestCanModify = CalendarEventFlags(
        rawValue: UInt32(FLASH_CALENDAR_EVENT_FLAG_GUEST_CAN_MODIFY))
}

/// Attendee response status on a calendar event.
public enum CalendarAttendeeResponse: UInt32, Sendable, Equatable {
    case accepted = 0
    case tentative = 1
    case declined = 2
    case needsAction = 3

    init(native: UInt32) {
        self = CalendarAttendeeResponse(rawValue: native) ?? .accepted
    }
}

/// One connected calendar account returned by `Core.calendarAccounts()`.
public struct CalendarAccountRecord: Sendable, Equatable, Identifiable {
    public var id: UInt64 { accountID }
    public let accountID: UInt64
    public let provider: CalendarProvider
    public let state: CalendarAccountState
    public let reason: CalendarReason
    public let hostStatus: Int32
    public let syncedAt: Int64
    public let address: String
    public let authorizeURL: String
    public let statusLine: String

    public init(
        accountID: UInt64,
        provider: CalendarProvider,
        state: CalendarAccountState,
        reason: CalendarReason = .none,
        hostStatus: Int32 = 0,
        syncedAt: Int64 = 0,
        address: String = "",
        authorizeURL: String = "",
        statusLine: String = ""
    ) {
        self.accountID = accountID
        self.provider = provider
        self.state = state
        self.reason = reason
        self.hostStatus = hostStatus
        self.syncedAt = syncedAt
        self.address = address
        self.authorizeURL = authorizeURL
        self.statusLine = statusLine
    }
}

/// One calendar belonging to a connected account returned by `Core.calendarList(accountID:)`.
public struct CalendarRecord: Sendable, Equatable, Identifiable {
    public var id: UInt64 { calendarID }
    public let accountID: UInt64
    public let calendarID: UInt64
    public let flags: CalendarFlags
    public let name: String
    public let colorHex: String

    public var isShown: Bool { flags.contains(.shown) }
    public var isDefault: Bool { flags.contains(.defaultCalendar) }
    public var isWritable: Bool { flags.contains(.writable) }

    public init(
        accountID: UInt64,
        calendarID: UInt64,
        flags: CalendarFlags = .shown,
        name: String,
        colorHex: String = ""
    ) {
        self.accountID = accountID
        self.calendarID = calendarID
        self.flags = flags
        self.name = name
        self.colorHex = colorHex
    }
}

/// One cached calendar event returned by `Core.calendarEvents()`.
public struct CalendarEventRecord: Sendable, Equatable, Identifiable {
    public var id: String { itemKey }
    public let accountID: UInt64
    public let calendarID: UInt64
    public let startSeconds: Int64
    public let endSeconds: Int64
    public let flags: CalendarEventFlags
    public let response: CalendarAttendeeResponse
    public let itemKey: String
    public let title: String
    public let calendarName: String
    public let colorHex: String
    public let location: String
    public let notes: String
    public let joinURL: String
    public let webURL: String
    public let startDate: String
    public let endDate: String

    public var isAllDay: Bool { flags.contains(.allDay) }
    public var isRecurring: Bool { flags.contains(.recurring) }
    public var isOrganizer: Bool { flags.contains(.organizer) }
    public var isReadOnly: Bool { flags.contains(.readOnly) }
    public var isDeclined: Bool { flags.contains(.declined) }
    public var hasAttendees: Bool { flags.contains(.hasAttendees) }
    public var isInvitation: Bool { !isOrganizer && (flags.contains(.invitation) || flags.contains(.hasAttendees)) }
    public var guestCanModify: Bool { flags.contains(.guestCanModify) }
    public var hasJoinURL: Bool { !joinURL.isEmpty }
    public var canEdit: Bool { !isReadOnly && (!isInvitation || guestCanModify) }
    public var canDelete: Bool { !isReadOnly && (isOrganizer || !isInvitation) }
    public var deleteRequiresConfirmation: Bool { canDelete && isOrganizer && hasAttendees }
    public var canRespond: Bool { !isReadOnly && isInvitation }

    public init(
        accountID: UInt64,
        calendarID: UInt64,
        startSeconds: Int64,
        endSeconds: Int64,
        flags: CalendarEventFlags = [],
        response: CalendarAttendeeResponse = .accepted,
        itemKey: String,
        title: String,
        calendarName: String,
        colorHex: String = "",
        location: String = "",
        notes: String = "",
        joinURL: String = "",
        webURL: String = "",
        startDate: String = "",
        endDate: String = ""
    ) {
        self.accountID = accountID
        self.calendarID = calendarID
        self.startSeconds = startSeconds
        self.endSeconds = endSeconds
        self.flags = flags
        self.response = response
        self.itemKey = itemKey
        self.title = title
        self.calendarName = calendarName
        self.colorHex = colorHex
        self.location = location
        self.notes = notes
        self.joinURL = joinURL
        self.webURL = webURL
        self.startDate = startDate
        self.endDate = endDate
    }
}

extension Core {
    /// Notifies the core that the launcher panel finished drawing its first frame.
    /// Call off the main thread; returns immediately after an atomic check.
    public func panelShown() throws(FlashError) {
        try check { flash_panel_shown(handle, $0) }
    }

    /// Reads connected calendar accounts from RAM.
    public func calendarAccounts() throws(FlashError) -> [CalendarAccountRecord] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_calendar_accounts(handle, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_CALENDAR_ACCOUNTS.rawValue,
            minimumRecordSize: MemoryLayout<FlashCalendarAccountRecord>.size
        ) { list throws(FlashError) in
            var out: [CalendarAccountRecord] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let raw = list.record(i, as: FlashCalendarAccountRecord.self)
                guard let provider = CalendarProvider(native: raw.provider) else { continue }
                out.append(
                    CalendarAccountRecord(
                        accountID: raw.account_id,
                        provider: provider,
                        state: CalendarAccountState(native: raw.state),
                        reason: CalendarReason(native: raw.reason),
                        hostStatus: raw.host_status,
                        syncedAt: raw.synced_at,
                        address: try list.text(raw.address),
                        authorizeURL: try list.text(raw.authorize_url),
                        statusLine: try list.text(raw.status_line)
                    ))
            }
            return out
        }
    }

    /// Reads calendars for `accountID` (`0` returns calendars across all connected accounts).
    public func calendarList(accountID: UInt64 = 0) throws(FlashError) -> [CalendarRecord] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_calendar_list(handle, accountID, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_CALENDARS.rawValue,
            minimumRecordSize: MemoryLayout<FlashCalendarRecord>.size
        ) { list throws(FlashError) in
            var out: [CalendarRecord] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let raw = list.record(i, as: FlashCalendarRecord.self)
                out.append(
                    CalendarRecord(
                        accountID: raw.account_id,
                        calendarID: raw.calendar_id,
                        flags: CalendarFlags(rawValue: raw.flags),
                        name: try list.text(raw.name),
                        colorHex: try list.text(raw.color_hex)
                    ))
            }
            return out
        }
    }

    /// Reads cached events in the current 14-day window across shown calendars from RAM.
    public func calendarEvents() throws(FlashError) -> [CalendarEventRecord] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_calendar_events(handle, &block, $0) }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_CALENDAR_EVENTS.rawValue,
            minimumRecordSize: MemoryLayout<FlashCalendarEventRecord>.size
        ) { list throws(FlashError) in
            var out: [CalendarEventRecord] = []
            out.reserveCapacity(list.count)
            for i in 0..<list.count {
                let raw = list.record(i, as: FlashCalendarEventRecord.self)
                out.append(
                    CalendarEventRecord(
                        accountID: raw.account_id,
                        calendarID: raw.calendar_id,
                        startSeconds: raw.start_s,
                        endSeconds: raw.end_s,
                        flags: CalendarEventFlags(rawValue: raw.flags),
                        response: CalendarAttendeeResponse(native: raw.response),
                        itemKey: try list.text(raw.item_key),
                        title: try list.text(raw.title),
                        calendarName: try list.text(raw.calendar_name),
                        colorHex: try list.text(raw.color_hex),
                        location: try list.text(raw.location),
                        notes: try list.text(raw.notes),
                        joinURL: try list.text(raw.join_url),
                        webURL: try list.text(raw.web_url),
                        startDate: try list.text(raw.start_date),
                        endDate: try list.text(raw.end_date)
                    ))
            }
            return out
        }
    }

    /// Starts connecting a calendar account. `user` and `password` are empty for OAuth providers
    /// and required for iCloud CalDAV.
    public func calendarAccountAdd(
        provider: CalendarProvider,
        user: String = "",
        password: String = ""
    ) throws(FlashError) {
        var userCopy = user
        var passwordCopy = password
        try userCopy.withTypedUTF8 { (uBytes) throws(FlashError) in
            try passwordCopy.withTypedUTF8 { (pBytes) throws(FlashError) in
                try check {
                    flash_calendar_account_add(
                        handle,
                        provider.rawValue,
                        uBytes.baseAddress,
                        uBytes.count,
                        pBytes.baseAddress,
                        pBytes.count,
                        $0)
                }
            }
        }
    }

    /// Removes a connected calendar account, clearing its cached events and stored credentials.
    public func calendarAccountRemove(accountID: UInt64) throws(FlashError) {
        try check { flash_calendar_account_remove(handle, accountID, $0) }
    }

    /// Updates visibility flags (`CalendarFlags.shown`) for one calendar.
    public func calendarSet(accountID: UInt64, calendarID: UInt64, flags: CalendarFlags) throws(FlashError) {
        try check { flash_calendar_set(handle, accountID, calendarID, flags.rawValue, $0) }
    }

    /// Triggers an immediate sync of all connected calendar accounts on the lazy worker thread.
    public func calendarRefresh() throws(FlashError) {
        try check { flash_calendar_refresh(handle, $0) }
    }

    /// Runs a calendar event write action (`op`: `"create"`, `"edit"`, `"edit-all"`, `"delete"`,
    /// `"delete-all"`, `"delete-confirmed"`, `"delete-all-confirmed"`, `"accept"`, `"tentative"`,
    /// `"decline"`).
    public func calendarEventAction(itemKey: String, op: String) throws(FlashError) {
        var keyCopy = itemKey
        var opCopy = op
        try keyCopy.withTypedUTF8 { (kBytes) throws(FlashError) in
            try opCopy.withTypedUTF8 { (oBytes) throws(FlashError) in
                try check {
                    flash_calendar_event_action(
                        handle,
                        kBytes.baseAddress,
                        kBytes.count,
                        oBytes.baseAddress,
                        oBytes.count,
                        $0)
                }
            }
        }
    }

    /// Test hook: redirects calendar provider requests to an offline fixture folder (empty resets).
    public func testSetCalendarSource(_ folder: String) throws(FlashError) {
        var path = folder
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_test_set_calendar_source(handle, bytes.baseAddress, bytes.count, $0)
            }
        }
    }
}
