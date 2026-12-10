import FlashCore
import Foundation

extension AppDelegate {
    /// Returns the active Contacts source: an injected test double, a timing-mode fixture source,
    /// or the live `CNContactStore` reader. Never calls `CNContactStore` in timing mode.
    func makeContactSource(paths: DataPaths?) -> any ContactSource {
        if let injected = services.contactSource {
            return injected(paths)
        }
        if let paths, paths.timingFile != nil {
            return FixtureContactSource(
                fixtureDirectory: paths.switches.personalFixture,
                accessOverride: paths.switches.personalAccessOverride)
        }
        return MacContactSource()
    }

    /// Returns the active Reminders store: an injected test double, a timing-mode fixture store,
    /// or the live `EKEventStore` wrapper. Never calls EventKit in timing mode.
    func makeReminderStore(paths: DataPaths?) -> any ReminderStore {
        let timingProbe = probe.isEnabled ? probe : nil
        if let injected = services.reminderStore {
            return injected(paths, timingProbe)
        }
        if let paths, paths.timingFile != nil {
            return FixtureReminderStore(
                fixtureDirectory: paths.switches.personalFixture,
                accessOverride: paths.switches.personalAccessOverride,
                probe: timingProbe)
        }
        return MacReminderStore()
    }

    /// Returns the active Apple Notes source: an injected test double, a timing-mode fixture
    /// source, or the live `MacAppleNotesSource`. Never sends Apple Events in timing mode.
    func makeNotesSource(paths: DataPaths?, channel: AppleEventChannel) -> any NotesSource {
        let timingProbe = probe.isEnabled ? probe : nil
        if let injected = services.notesSource {
            return injected(paths, timingProbe, channel)
        }
        if let paths, paths.timingFile != nil {
            return FixtureNotesSource(
                fixtureDirectory: paths.switches.personalFixture,
                automationOverride: paths.switches.automationOverride,
                probe: timingProbe)
        }
        return MacAppleNotesSource(channel: channel, scheduler: services.scheduler)
    }

    /// Wires `PersonalSession` onto `LauncherController` for Contacts, Reminders, and Apple Notes scopes.
    func wirePersonal(controller: LauncherController, executor: ActionExecutor, paths: DataPaths) {
        guard let core else { return }
        let source = makeContactSource(paths: paths)
        let reminderStore = makeReminderStore(paths: paths)
        let channel =
            appleEventChannel
            ?? AppleEventChannel(platform: services.appleEventPlatform, scheduler: services.scheduler)
        let notesSource = makeNotesSource(paths: paths, channel: channel)
        let session = PersonalSession(
            core: core,
            contactSource: source,
            reminderStore: reminderStore,
            notesSource: notesSource,
            log: services.log,
            probe: probe.isEnabled ? probe : nil)
        self.personalSession = session
        wireContactsSession(session, controller: controller)
        wireRemindersSession(session, controller: controller, executor: executor)
        wireNotesSession(session, controller: controller, executor: executor)
        controller.personal.onHide = { [session] in
            session.hide()
        }
    }

    private func wireContactsSession(_ session: PersonalSession, controller: LauncherController) {
        session.onEmptyMessageChanged = { [weak controller] message in
            guard let controller else { return }
            controller.personal.emptyMessage = message
            if controller.isShown, controller.session.scope == .contacts {
                controller.refreshContent()
            }
        }
        session.onTruncatedNotice = { [weak controller] message in
            guard let controller else { return }
            controller.personal.truncatedMessage = message
            if controller.isShown, controller.session.scope == .contacts {
                controller.refreshContent()
            }
        }
        session.onContactsDenied = { [weak self] in
            self?.openContactsDeniedSheet()
        }
        controller.personal.onContactsScope = { [session] in
            session.enterContactsScope()
        }
        controller.personal.onLeaveContactsScope = { [session] in
            session.leaveContactsScope()
        }
        controller.personal.onDisableContacts = { [session] in
            session.hideContacts()
        }
    }

    private func wireRemindersSession(
        _ session: PersonalSession, controller: LauncherController, executor: ActionExecutor
    ) {
        session.onRemindersEmptyMessageChanged = { [weak controller] message in
            guard let controller else { return }
            controller.personal.emptyMessage = message
            if controller.isShown,
                controller.session.scope == .reminders || controller.session.scope == .reminderAdd
            {
                controller.refreshContent()
            }
        }
        session.onRemindersTruncatedNotice = { [weak controller] message in
            guard let controller else { return }
            controller.personal.truncatedMessage = message
            if controller.isShown, controller.session.scope == .reminders {
                controller.refreshContent()
            }
        }
        session.onRemindersDenied = { [weak self] commandTitle in
            self?.openRemindersDeniedSheet(commandTitle: commandTitle)
        }
        session.onReminderGone = { [weak controller] message in
            guard let controller else { return }
            controller.personal.truncatedMessage = message
            if controller.isShown, controller.session.scope == .reminders {
                controller.refreshContent()
            }
        }
        session.onReminderMutationFinished = { [weak self, weak controller] statusText in
            guard let self else { return }
            if statusText == nil,
                let controller,
                controller.personal.truncatedMessage == PersonalAccessText.reminderGone
            {
                controller.personal.truncatedMessage = nil
            }
            self.model.actionFinished(statusText, kind: .reminders)
            self.refreshStatus()
        }
        controller.personal.onRemindersScope = { [session] in
            session.enterRemindersScope()
        }
        controller.personal.onReminderAddScope = { [session] in
            session.enterReminderAddScope()
        }
        controller.personal.onLeaveRemindersScope = { [session] in
            session.leaveRemindersScope()
        }
        controller.personal.onLeaveReminderAddScope = { [session] in
            session.leaveReminderAddScope()
        }
        controller.personal.onDisableReminders = { [session] in
            session.hideReminders()
        }
        controller.personal.onCompleteReminder = { [session] token in
            session.completeReminder(token: token)
        }
        controller.personal.onReopenReminder = { [session] token in
            session.reopenReminder(token: token)
        }
        executor.onCompleteReminder = { [session] token in
            session.completeReminder(token: token)
        }
        executor.onReopenReminder = { [session] token in
            session.reopenReminder(token: token)
        }
        executor.onAddReminder = { [session] title, _ in
            session.addReminder(title: title)
        }
    }

    private func wireNotesSession(
        _ session: PersonalSession, controller: LauncherController, executor: ActionExecutor
    ) {
        session.onNotesEmptyMessageChanged = { [weak controller] message in
            guard let controller else { return }
            controller.personal.emptyMessage = message
            if controller.isShown,
                controller.session.scope == .appNotes || controller.session.scope == .appNoteCreate
            {
                controller.refreshContent()
            }
        }
        session.onNotesTruncatedNotice = { [weak controller] message in
            guard let controller else { return }
            controller.personal.truncatedMessage = message
            if controller.isShown, controller.session.scope == .appNotes {
                controller.refreshContent()
            }
        }
        session.onNotesDenied = { [weak self] commandTitle in
            self?.openNotesDeniedSheet(commandTitle: commandTitle)
        }
        session.onNoteActionFinished = { [weak self] statusText in
            guard let self else { return }
            self.model.actionFinished(statusText, kind: .appNotes)
            self.refreshStatus()
        }
        controller.personal.onAppNotesScope = { [session] in
            session.enterAppNotesScope()
        }
        controller.personal.onAppNoteCreateScope = { [session] in
            session.enterAppNoteCreateScope()
        }
        controller.personal.onLeaveAppNotesScope = { [session] in
            session.leaveAppNotesScope()
        }
        controller.personal.onLeaveAppNoteCreateScope = { [session] in
            session.leaveAppNoteCreateScope()
        }
        controller.personal.onDisableAppNotes = { [session] in
            session.hideNotes()
        }
        controller.personal.onStageShowAppNote = { [session] token in
            session.stageShowAppNote(token: token)
        }
        executor.onShowAppNote = { [session] token in
            session.showAppNote(token: token)
        }
        executor.onCreateAppNote = { [session] text, _ in
            session.createAppNote(text: text)
        }
    }

    func openContactsDeniedSheet() {
        let panes = PaneNames.current
        openPersonalDeniedSheet(
            title: PersonalAccessText.contactsDeniedTitle,
            bodyText: PersonalAccessText.contactsDeniedBody(panes: panes),
            settingsURL: panes.contactsURL,
            targetID: "contacts")
    }

    func openRemindersDeniedSheet(commandTitle: String = "Search Reminders") {
        let panes = PaneNames.current
        openPersonalDeniedSheet(
            title: PersonalAccessText.remindersDeniedTitle,
            bodyText: PersonalAccessText.remindersDeniedBody(commandTitle: commandTitle, panes: panes),
            settingsURL: panes.remindersURL,
            targetID: "reminders")
    }

    func openNotesDeniedSheet(commandTitle: String = "Search Apple Notes") {
        openAutomationDeniedSheet(
            targetID: AutomationTarget.notesID,
            commandName: "app_notes.search",
            commandTitle: commandTitle)
    }
}
