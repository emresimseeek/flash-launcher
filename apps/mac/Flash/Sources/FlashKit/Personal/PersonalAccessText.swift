import Foundation

/// Authorization state of a personal macOS framework grant (Contacts or Reminders).
public enum PersonalAccess: Equatable, Sendable {
    case authorized
    case notDetermined
    case denied
    case restricted
    case couldNotCheck

    /// Stable lowercase token written into logs and timing probes (never user text).
    public var logName: String {
        switch self {
        case .authorized: return "authorized"
        case .notDetermined: return "not_asked"
        case .denied: return "denied"
        case .restricted: return "restricted"
        case .couldNotCheck: return "could_not_check"
        }
    }

    /// Short status label shown on the right of a row in Settings > App Actions.
    public var stateLabel: String {
        switch self {
        case .authorized: return "Allowed"
        case .notDetermined: return "Not asked yet"
        case .denied: return "Not allowed"
        case .restricted: return "Restricted"
        case .couldNotCheck: return "Could not check"
        }
    }
}

/// Which macOS personal data framework aSettings row or status text describes.
public enum PersonalAccessKind: Equatable, Sendable {
    case contacts
    case reminders

    public func paneName(in panes: PaneNames) -> String {
        switch self {
        case .contacts: panes.contactsName
        case .reminders: panes.remindersName
        }
    }

    public func settingsURL(in panes: PaneNames) -> URL {
        switch self {
        case .contacts: panes.contactsURL
        case .reminders: panes.remindersURL
        }
    }
}

/// Single home for user-facing strings covering personal macOS scopes and permission sheets.
public enum PersonalAccessText {
    public static let waitingForMacOS = "Waiting for macOS\u{2026}"
    public static let readingContacts = "Reading contacts\u{2026}"
    public static let noContactsFound = "No contacts found."
    public static let someContactsOmitted = "Some contacts are not shown"
    public static let contactsDeniedStatus = "Flash may not read your contacts"
    public static let contactsDeniedTitle = "Flash may not read your contacts"
    public static let contactsRowTitle = "Contacts"
    public static let contactsFeaturesFallback = "Search Contacts"

    public static let readingReminders = "Reading reminders\u{2026}"
    public static let noRemindersFound = "No open reminders."
    public static let someRemindersOmitted = "Some reminders are not shown"
    public static let typeAReminder = "Type a reminder"
    public static let remindersDeniedStatus = "Flash may not read your reminders"
    public static let remindersDeniedTitle = "Flash may not read your reminders"
    public static let remindersRowTitle = "Reminders"
    public static let remindersFeaturesFallback = "Search Reminders, Add Reminder"
    public static let reminderGone = "That reminder is gone"
    public static let reminderSaveFailed = "Could not save the reminder"

    public static let readingNotes = "Reading notes\u{2026}"
    public static let noNotesFound = "No notes found."
    public static let someNotesOmitted = "Some notes are not shown"
    public static let typeANote = "Type a note"
    public static let notesDidNotStart = "Notes did not start"
    public static let notesChanged = "Notes changed while it was read. Open the list again."
    public static let notesDidNotAnswer = "Notes did not answer"
    public static let notesDidNotAnswerOpenAgain = "Notes did not answer. Open the list again."
    public static let noteGone = "That note is gone"

    public static func readContactsError(_ code: Int) -> String {
        "Could not read your contacts (error \(code))"
    }

    public static func readRemindersError(_ code: Int) -> String {
        "Could not read your reminders (error \(code))"
    }

    public static func readNotesError(_ code: Int) -> String {
        "Could not read your notes (error \(code))"
    }

    public static func openNoteError(_ code: Int) -> String {
        "Could not open the note (error \(code))"
    }

    public static func createNoteError(_ code: Int) -> String {
        "Could not create the note (error \(code))"
    }

    public static func notesDeniedStatus(panes: PaneNames) -> String {
        if let target = AutomationTarget.byID(AutomationTarget.notesID) {
            return AutomationText.deniedStatus(target: target, panes: panes)
        }
        return AutomationText.deniedStatus(appName: "Notes", panes: panes)
    }

    public static func contactsDeniedBody(commandTitle: String = "Search Contacts", panes: PaneNames) -> String {
        deniedBody(kind: .contacts, commandTitle: commandTitle, panes: panes)
    }

    public static func remindersDeniedBody(commandTitle: String = "Search Reminders", panes: PaneNames) -> String {
        deniedBody(kind: .reminders, commandTitle: commandTitle, panes: panes)
    }

    public static func deniedBody(kind: PersonalAccessKind, commandTitle: String, panes: PaneNames) -> String {
        let pane = kind.paneName(in: panes)
        return panes.areNamesKnown
            ? "\(commandTitle) needs it. Switch Flash on in System Settings > Privacy & Security > \(pane)."
            : "\(commandTitle) needs it. Allow Flash in \(pane)."
    }

    public static func contactsRowNote(for state: PersonalAccess, panes: PaneNames) -> String? {
        rowNote(kind: .contacts, for: state, panes: panes)
    }

    public static func rowNote(kind: PersonalAccessKind, for state: PersonalAccess, panes: PaneNames) -> String? {
        switch state {
        case .notDetermined:
            return "macOS asks the first time you use it"
        case .denied:
            let pane = kind.paneName(in: panes)
            return panes.areNamesKnown
                ? "Switch Flash on in System Settings > Privacy & Security > \(pane)"
                : "Allow Flash in \(pane)"
        case .restricted:
            return "Restricted by a profile or Screen Time"
        case .authorized, .couldNotCheck:
            return nil
        }
    }
}

/// One personal-framework row displayed in Settings > App Actions (Contacts or Reminders).
public struct PersonalAccessRow: Equatable, Identifiable, Sendable {
    public let id: String
    public let kind: PersonalAccessKind
    public let title: String
    public let featuresText: String
    public var state: PersonalAccess
    public var isWaitingForMacOS: Bool

    public init(
        id: String,
        kind: PersonalAccessKind = .contacts,
        title: String,
        featuresText: String,
        state: PersonalAccess,
        isWaitingForMacOS: Bool = false
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.featuresText = featuresText
        self.state = state
        self.isWaitingForMacOS = isWaitingForMacOS
    }

    public var stateText: String {
        isWaitingForMacOS ? PersonalAccessText.waitingForMacOS : state.stateLabel
    }

    public func noteText(panes: PaneNames) -> String? {
        guard !isWaitingForMacOS else { return nil }
        return PersonalAccessText.rowNote(kind: kind, for: state, panes: panes)
    }

    public var showsAllowButton: Bool {
        !isWaitingForMacOS && state == .notDetermined
    }

    public var showsOpenPaneButton: Bool {
        !isWaitingForMacOS && state == .denied
    }
}
