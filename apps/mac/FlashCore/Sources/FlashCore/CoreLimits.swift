import CFlash

/// Core input and retention limits exported from `flash.h` so the app never duplicates them.
public enum CoreLimits {
    /// Maximum UTF-8 byte length of any string field on `AppRecord`.
    public static let appMaxStringBytes = Int(FLASH_APP_MAX_STRING_BYTES)
    /// Maximum number of alternate names on `AppRecord`.
    public static let appMaxAltNames = Int(FLASH_APP_MAX_ALT_NAMES)
    /// Maximum UTF-8 byte length of plain text on a clipboard item.
    public static let clipMaxTextBytes = Int(FLASH_CLIP_MAX_TEXT_BYTES)
    /// Maximum byte length of a PNG clipboard image.
    public static let clipMaxPngBytes = Int(FLASH_CLIP_MAX_PNG_BYTES)
    /// Maximum byte length of an HTML or RTF clipboard sidecar.
    public static let clipMaxRichBytes = Int(FLASH_CLIP_MAX_RICH_BYTES)
    /// Maximum number of file paths in a clipboard files item.
    public static let clipMaxPaths = Int(FLASH_CLIP_MAX_PATHS)
    /// Maximum UTF-8 byte length of a clip id or ignored-app bundle id.
    public static let clipMaxIdBytes = Int(FLASH_CLIP_MAX_ID_BYTES)
    /// Maximum number of change records in one `filesChanged` batch.
    public static let fileBatchMaxChanges = Int(FLASH_FILE_BATCH_MAX_CHANGES)
    /// Maximum byte length of the packed path text area in one `filesChanged` batch.
    public static let fileBatchMaxTextBytes = Int(FLASH_FILE_BATCH_MAX_TEXT_BYTES)
    /// Days an unreachable file-index root keeps its hidden entries before expiring.
    public static let indexUnreachableKeepDays = Int(FLASH_INDEX_UNREACHABLE_KEEP_DAYS)
    /// Maximum UTF-8 byte length of a text input accepted by `setTextInput`.
    public static let textInputMaxBytes = Int(FLASH_TEXT_INPUT_MAX_BYTES)
    /// Maximum contact value records accepted by `setContacts`.
    public static let contactMaxValues = Int(FLASH_CONTACT_MAX_VALUES)
    /// Maximum UTF-8 byte length of each text field on `ContactRecord`.
    public static let contactMaxTextBytes = Int(FLASH_CONTACT_MAX_TEXT_BYTES)
    /// Maximum ASCII byte length of a `ContactRecord` token.
    public static let contactMaxTokenBytes = Int(FLASH_CONTACT_MAX_TOKEN_BYTES)
    /// Maximum reminder records accepted by `setReminders`.
    public static let reminderMaxCount = Int(FLASH_REMINDER_MAX_COUNT)
    /// Maximum UTF-8 byte length of a `ReminderRecord` title.
    public static let reminderMaxTitleBytes = Int(FLASH_REMINDER_MAX_TITLE_BYTES)
    /// Maximum UTF-8 byte length of a `ReminderRecord` list name or `defaultList`.
    public static let reminderMaxListBytes = Int(FLASH_REMINDER_MAX_LIST_BYTES)
    /// Maximum ASCII byte length of a `ReminderRecord` token.
    public static let reminderMaxTokenBytes = Int(FLASH_REMINDER_MAX_TOKEN_BYTES)
    /// Maximum day distance from `todayLocalDay` accepted by `setReminders`.
    public static let reminderMaxDayDistance = Int(FLASH_REMINDER_MAX_DAY_DISTANCE)
    /// Sentinel `due_local_day` indicating no due date (`FLASH_NO_LOCAL_DAY`, `INT32_MIN`).
    public static let noLocalDay: Int32 = .min
    /// Sentinel `due_local_minute` indicating a date without time (`FLASH_NO_LOCAL_MINUTE`).
    public static let noLocalMinute = UInt16(FLASH_NO_LOCAL_MINUTE)
    /// Maximum note records accepted by `setAppNotes`.
    public static let appNoteMaxCount = Int(FLASH_APP_NOTE_MAX_COUNT)
    /// Maximum UTF-8 byte length of an `AppNoteRecord` title or create query text.
    public static let appNoteMaxTextBytes = Int(FLASH_APP_NOTE_MAX_TEXT_BYTES)
    /// Maximum UTF-8 byte length of an `AppNoteRecord` folder or `defaultFolder`.
    public static let appNoteMaxListBytes = Int(FLASH_APP_NOTE_MAX_LIST_BYTES)
    /// Maximum ASCII byte length of an `AppNoteRecord` token.
    public static let appNoteMaxTokenBytes = Int(FLASH_APP_NOTE_MAX_TOKEN_BYTES)
    /// Maximum day distance from `todayLocalDay` accepted by `setAppNotes`.
    public static let appNoteMaxDayDistance = Int(FLASH_APP_NOTE_MAX_DAY_DISTANCE)
}
