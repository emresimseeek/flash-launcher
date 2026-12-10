import FlashCore
import Foundation

/// Personal-scope callbacks and empty-state text wired from `AppDelegate+Personal` onto `LauncherController`.
@MainActor
public struct PersonalScopeHooks {
    public var onContactsScope: (@MainActor () -> Void)?
    public var onLeaveContactsScope: (@MainActor () -> Void)?
    public var onRemindersScope: (@MainActor () -> Void)?
    public var onReminderAddScope: (@MainActor () -> Void)?
    public var onLeaveRemindersScope: (@MainActor () -> Void)?
    public var onLeaveReminderAddScope: (@MainActor () -> Void)?
    public var onAppNotesScope: (@MainActor () -> Void)?
    public var onAppNoteCreateScope: (@MainActor () -> Void)?
    public var onLeaveAppNotesScope: (@MainActor () -> Void)?
    public var onLeaveAppNoteCreateScope: (@MainActor () -> Void)?
    public var onHide: (@MainActor () -> Void)?
    public var onDisableContacts: (@MainActor () -> Void)?
    public var onDisableReminders: (@MainActor () -> Void)?
    public var onDisableAppNotes: (@MainActor () -> Void)?
    public var onCompleteReminder: (@MainActor (String) -> Void)?
    public var onReopenReminder: (@MainActor (String) -> Void)?
    public var onStageShowAppNote: (@MainActor (String) -> Void)?
    public var emptyMessage: String?
    public var truncatedMessage: String?

    public init() {}
}

extension LauncherController {
    func onPanelHideTransientScopes() {
        onPanelHideForCapture()
        personal.onHide?()
    }

    func enterPersonalScopeNamed(_ name: String) -> Bool {
        switch name {
        case "contacts":
            enter(.contacts)
            return true
        case "reminders":
            enter(.reminders)
            return true
        case "reminder_add":
            enter(.reminderAdd)
            return true
        case "app_notes":
            enter(.appNotes)
            return true
        case "app_note_create":
            enter(.appNoteCreate)
            return true
        default:
            return false
        }
    }

    func enterPersonalScope(_ scope: SessionScope) {
        personal.emptyMessage = nil
        personal.truncatedMessage = nil
        switch scope {
        case .contacts: personal.onContactsScope?()
        case .reminders: personal.onRemindersScope?()
        case .reminderAdd: personal.onReminderAddScope?()
        case .appNotes: personal.onAppNotesScope?()
        case .appNoteCreate: personal.onAppNoteCreateScope?()
        default: break
        }
    }

    func leavePersonalScope(previous: SessionScope, next: SessionScope) {
        if previous == .contacts && next != .contacts {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
            personal.onLeaveContactsScope?()
        }
        if previous == .reminders && next != .reminders {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
            personal.onLeaveRemindersScope?()
        }
        if previous == .reminderAdd && next != .reminderAdd {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
            personal.onLeaveReminderAddScope?()
        }
        if previous == .appNotes && next != .appNotes {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
            personal.onLeaveAppNotesScope?()
        }
        if previous == .appNoteCreate && next != .appNoteCreate {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
            personal.onLeaveAppNoteCreateScope?()
        }
    }

    func clearPersonalScopeMessagesIfNeeded() {
        if session.scope == .contacts || session.scope == .reminders || session.scope == .reminderAdd
            || session.scope == .appNotes || session.scope == .appNoteCreate
        {
            personal.emptyMessage = nil
            personal.truncatedMessage = nil
        }
    }

    func refreshScopedListContent() -> PanelContent? {
        if session.scope == .screenshots {
            return refreshScreenshotsContent()
        }
        if session.scope == .contacts {
            return refreshPersonalContent(emptyDefault: PersonalAccessText.noContactsFound)
        }
        if session.scope == .reminders {
            return refreshPersonalContent(emptyDefault: PersonalAccessText.noRemindersFound)
        }
        if session.scope == .reminderAdd {
            return refreshAddPromptContent(defaultPrompt: PersonalAccessText.typeAReminder)
        }
        if session.scope == .appNotes {
            return refreshPersonalContent(emptyDefault: PersonalAccessText.noNotesFound)
        }
        if session.scope == .appNoteCreate {
            return refreshAddPromptContent(defaultPrompt: PersonalAccessText.typeANote)
        }
        return refreshLegacyScopeContent()
    }

    func refreshPersonalContent(emptyDefault: String) -> PanelContent {
        let header =
            if let truncated = personal.truncatedMessage, !truncated.isEmpty {
                "\(listHeader) \u{00B7} \(truncated)"
            } else {
                listHeader
            }
        content.setHeader(header)
        if session.rowCount > 0 {
            return .list
        }
        if let msg = personal.emptyMessage, !msg.isEmpty {
            let isEmptyPlaceholder = msg == emptyDefault
            if !(isEmptyPlaceholder && session.showsNoResults) {
                content.message.stringValue = msg
                return .message
            }
        }
        if session.showsNoResults {
            content.message.stringValue = StatusText.noResults
            return .message
        }
        return content.content
    }
    func refreshAddPromptContent(defaultPrompt: String) -> PanelContent {
        content.setHeader(listHeader)
        if session.rowCount > 0 {
            return .list
        }
        if let msg = personal.emptyMessage, !msg.isEmpty {
            content.message.stringValue = msg
            return .message
        }
        if session.queryIsEmpty {
            content.message.stringValue = defaultPrompt
            return .message
        }
        if session.showsNoResults {
            content.message.stringValue = StatusText.noResults
            return .message
        }
        return content.content
    }
}
