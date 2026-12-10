import FlashCore
import Foundation

extension PersonalSession {
    struct CachedCompletedReminder {
        let id: String
        let item: RawReminder
        let afterID: String?
        let fallbackIndex: Int
    }

    struct RemindersState {
        var generation: UInt64 = 0
        var isScopeOpen = false
        var isAddScopeOpen = false
        var isReading = false
        var activeReadID: UInt64?
        var nextReadID: UInt64 = 0
        var needsReRead = false
        var hasReadOpen = false
        var cachedItems: [RawReminder]?
        var defaultList = ""
        var cachedTruncated = false
        var sessionCompleted: [CachedCompletedReminder] = []
        var idToToken: [String: String] = [:]
        var tokenToID: [String: String] = [:]
        var nextTokenID: UInt64 = 0
        var changeObserver: AnyObject?
    }

    /// Enters `.reminders`: checks authorization, prompts on `notDetermined`, feeds cached items or reads off-main.
    public func enterRemindersScope() {
        guard let reminderStore else { return }
        remindersState.isScopeOpen = true
        remindersState.isAddScopeOpen = false
        installRemindersObserverIfNeeded()
        let startedAt = uptimeNanoseconds()
        let auth = reminderStore.authorizationStatus()
        logAccess(kind: "reminders", state: auth, elapsedMs: elapsedMilliseconds(since: startedAt))

        switch auth {
        case .authorized:
            feedRemindersCacheOrStartRead(generation: remindersState.generation)
        case .notDetermined:
            onRemindersEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
            let requestGen = remindersState.generation
            let promptStarted = uptimeNanoseconds()
            reminderStore.requestAccess { [weak self] grantedState in
                guard let self, self.remindersState.generation == requestGen, self.remindersState.isScopeOpen else {
                    return
                }
                self.logAccess(
                    kind: "reminders", state: grantedState,
                    elapsedMs: elapsedMilliseconds(since: promptStarted)
                )
                switch grantedState {
                case .authorized:
                    self.feedRemindersCacheOrStartRead(generation: requestGen)
                case .denied, .restricted:
                    self.onRemindersEmptyMessageChanged?(PersonalAccessText.remindersDeniedStatus)
                    self.onRemindersDenied?("Search Reminders")
                case .notDetermined, .couldNotCheck:
                    self.onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(0))
                }
            }
        case .denied, .restricted:
            onRemindersEmptyMessageChanged?(PersonalAccessText.remindersDeniedStatus)
            onRemindersDenied?("Search Reminders")
        case .couldNotCheck:
            onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(0))
        }
    }

    /// Enters `.reminderAdd`: checks authorization and feeds only the default list name.
    public func enterReminderAddScope() {
        guard let reminderStore else { return }
        remindersState.isAddScopeOpen = true
        remindersState.isScopeOpen = false
        let startedAt = uptimeNanoseconds()
        let auth = reminderStore.authorizationStatus()
        logAccess(kind: "reminders", state: auth, elapsedMs: elapsedMilliseconds(since: startedAt))

        switch auth {
        case .authorized:
            feedDefaultListOnly(generation: remindersState.generation)
        case .notDetermined:
            onRemindersEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
            let requestGen = remindersState.generation
            let promptStarted = uptimeNanoseconds()
            reminderStore.requestAccess { [weak self] grantedState in
                guard let self, self.remindersState.generation == requestGen, self.remindersState.isAddScopeOpen else {
                    return
                }
                self.logAccess(
                    kind: "reminders", state: grantedState,
                    elapsedMs: elapsedMilliseconds(since: promptStarted)
                )
                switch grantedState {
                case .authorized:
                    self.onRemindersEmptyMessageChanged?(nil)
                    self.feedDefaultListOnly(generation: requestGen)
                case .denied, .restricted:
                    self.onRemindersEmptyMessageChanged?(PersonalAccessText.remindersDeniedStatus)
                    self.onRemindersDenied?("Add Reminder")
                case .notDetermined, .couldNotCheck:
                    self.onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(0))
                }
            }
        case .denied, .restricted:
            onRemindersEmptyMessageChanged?(PersonalAccessText.remindersDeniedStatus)
            onRemindersDenied?("Add Reminder")
        case .couldNotCheck:
            onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(0))
        }
    }

    /// Leaves `.reminders`, cancelling any fetch and clearing core RAM while preserving per-show cache until hide.
    public func leaveRemindersScope() {
        remindersState.isScopeOpen = false
        remindersState.isReading = false
        remindersState.activeReadID = nil
        remindersState.needsReRead = false
        remindersState.generation += 1
        reminderStore?.cancelRead()
        removeRemindersObserver()
        clearRemindersCoreFeed()
    }

    /// Leaves `.reminderAdd`, emptying the core feed.
    public func leaveReminderAddScope() {
        remindersState.isAddScopeOpen = false
        remindersState.generation += 1
        clearRemindersCoreFeed()
    }

    /// Completes the reminder identified by `token`, keeping Flash open and keeping completed state across re-reads.
    public func completeReminder(token: String) {
        mutateCompletion(token: token, markCompleted: true)
    }

    /// Reopens a session-completed reminder identified by `token`.
    public func reopenReminder(token: String) {
        mutateCompletion(token: token, markCompleted: false)
    }

    /// Creates a reminder in the default list, reporting `nil` or `"Could not save the reminder"` via callback.
    public func addReminder(title: String) {
        guard let reminderStore else {
            onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
            return
        }
        let startedAt = uptimeNanoseconds()
        let auth = reminderStore.authorizationStatus()
        switch auth {
        case .authorized:
            performAddReminder(title: title, store: reminderStore, startedAt: startedAt)
        case .notDetermined:
            reminderStore.requestAccess { [weak self] grantedState in
                guard let self else {
                    reminderStore.releaseStore()
                    return
                }
                if grantedState == .authorized {
                    self.performAddReminder(title: title, store: reminderStore, startedAt: startedAt)
                } else {
                    self.logReminderOutcome(
                        kind: "add", outcome: grantedState.logName,
                        elapsedMs: elapsedMilliseconds(since: startedAt)
                    )
                    self.onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
                    if !self.remindersState.isScopeOpen && !self.remindersState.isAddScopeOpen {
                        reminderStore.releaseStore()
                    }
                }
            }
        case .denied, .restricted, .couldNotCheck:
            logReminderOutcome(
                kind: "add", outcome: auth.logName, elapsedMs: elapsedMilliseconds(since: startedAt)
            )
            onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
        }
    }

    /// Clears cached reminder data first and releases the per-show `ReminderStore` afterward.
    public func hideReminders() {
        remindersState.isScopeOpen = false
        remindersState.isAddScopeOpen = false
        remindersState.isReading = false
        remindersState.activeReadID = nil
        remindersState.needsReRead = false
        remindersState.generation += 1
        reminderStore?.cancelRead()
        removeRemindersObserver()
        remindersState.cachedItems = nil
        remindersState.hasReadOpen = false
        remindersState.defaultList = ""
        remindersState.cachedTruncated = false
        remindersState.sessionCompleted.removeAll()
        remindersState.idToToken.removeAll()
        remindersState.tokenToID.removeAll()
        remindersState.nextTokenID = 0
        clearRemindersCoreFeed()
        reminderStore?.releaseStore()
    }

    private func performAddReminder(title: String, store: any ReminderStore, startedAt: UInt64) {
        store.add(title: title) { [weak self] outcome in
            guard let self else {
                store.releaseStore()
                return
            }
            let elapsed = elapsedMilliseconds(since: startedAt)
            switch outcome {
            case .ok:
                self.logReminderOutcome(kind: "add", outcome: "ok", elapsedMs: elapsed)
                self.remindersState.cachedItems = nil
                self.remindersState.hasReadOpen = false
                self.onReminderMutationFinished?(nil)
            case .noDefaultList:
                self.logReminderOutcome(kind: "add", outcome: "no_default_list", elapsedMs: elapsed)
                self.onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
            case .notFound:
                self.logReminderOutcome(kind: "add", outcome: "not_found", elapsedMs: elapsed)
                self.onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
            case .failed(let code):
                self.logReminderOutcome(kind: "add", outcome: "error=\(code)", elapsedMs: elapsed)
                self.onReminderMutationFinished?(PersonalAccessText.reminderSaveFailed)
            }
            if !self.remindersState.isScopeOpen && !self.remindersState.isAddScopeOpen {
                store.releaseStore()
            }
        }
    }

    private func mutateCompletion(token: String, markCompleted: Bool) {
        let actionName = markCompleted ? "complete" : "reopen"
        guard let reminderStore, let id = remindersState.tokenToID[token] else {
            onReminderGone?(PersonalAccessText.reminderGone)
            if remindersState.isScopeOpen {
                remindersState.hasReadOpen = false
                startRemindersRead(generation: remindersState.generation)
            }
            return
        }
        let requestGen = remindersState.generation
        let capturedCompletedEntry = markCompleted ? makeCompletedSnapshot(id: id) : nil
        let startedAt = uptimeNanoseconds()
        let finish: @MainActor (ReminderMutationOutcome) -> Void = { [weak self] outcome in
            guard let self else { return }
            let elapsed = elapsedMilliseconds(since: startedAt)
            switch outcome {
            case .ok:
                self.logReminderOutcome(kind: actionName, outcome: "ok", elapsedMs: elapsed)
                guard self.remindersState.generation == requestGen else { return }
                self.applyCompletionChange(
                    id: id, markCompleted: markCompleted, fallback: capturedCompletedEntry)
                self.onReminderMutationFinished?(nil)
                if self.remindersState.isScopeOpen {
                    self.feedMergedReminders()
                }
            case .notFound:
                self.logReminderOutcome(kind: actionName, outcome: "not_found", elapsedMs: elapsed)
                guard self.remindersState.generation == requestGen else { return }
                self.removeMissingReminder(id: id)
                self.onReminderGone?(PersonalAccessText.reminderGone)
                if self.remindersState.isScopeOpen {
                    self.remindersState.hasReadOpen = false
                    self.startRemindersRead(generation: self.remindersState.generation)
                }
            case .noDefaultList:
                self.logReminderOutcome(kind: actionName, outcome: "no_default_list", elapsedMs: elapsed)
            case .failed(let code):
                self.logReminderOutcome(kind: actionName, outcome: "error=\(code)", elapsedMs: elapsed)
            }
        }
        if markCompleted {
            reminderStore.complete(id: id, done: finish)
        } else {
            reminderStore.reopen(id: id, done: finish)
        }
    }

    private func makeCompletedSnapshot(id: String) -> CachedCompletedReminder? {
        let merged = mergedCachedReminders()
        guard let idx = merged.firstIndex(where: { $0.item.id == id }) else { return nil }
        let afterID = idx > 0 ? merged[idx - 1].item.id : nil
        return CachedCompletedReminder(
            id: id,
            item: merged[idx].item,
            afterID: afterID,
            fallbackIndex: idx
        )
    }

    private func applyCompletionChange(
        id: String,
        markCompleted: Bool,
        fallback: CachedCompletedReminder? = nil
    ) {
        if markCompleted {
            let entry: CachedCompletedReminder
            if let current = makeCompletedSnapshot(id: id) {
                entry = current
            } else if let fallback {
                entry = fallback
            } else {
                return
            }
            remindersState.sessionCompleted.removeAll { $0.id == id }
            remindersState.sessionCompleted.append(entry)
            remindersState.cachedItems?.removeAll { $0.id == id }
        } else {
            guard let compIdx = remindersState.sessionCompleted.firstIndex(where: { $0.id == id }) else {
                return
            }
            let entry = remindersState.sessionCompleted.remove(at: compIdx)
            var currentOpen = remindersState.cachedItems ?? []
            if !currentOpen.contains(where: { $0.id == id }) {
                let insertIdx = resolvedInsertIndex(for: entry, in: currentOpen)
                currentOpen.insert(entry.item, at: insertIdx)
                remindersState.cachedItems = currentOpen
            }
        }
    }

    private func removeMissingReminder(id: String) {
        remindersState.sessionCompleted.removeAll { $0.id == id }
        remindersState.cachedItems?.removeAll { $0.id == id }
    }

    private func feedRemindersCacheOrStartRead(generation expectedGen: UInt64) {
        if remindersState.hasReadOpen, remindersState.cachedItems != nil {
            feedMergedReminders()
            return
        }
        startRemindersRead(generation: expectedGen)
    }

    private func startRemindersRead(generation readGen: UInt64) {
        guard let reminderStore else { return }
        if remindersState.isReading {
            remindersState.needsReRead = true
            onRemindersEmptyMessageChanged?(PersonalAccessText.readingReminders)
            return
        }
        remindersState.isReading = true
        remindersState.nextReadID += 1
        let readID = remindersState.nextReadID
        remindersState.activeReadID = readID
        onRemindersEmptyMessageChanged?(PersonalAccessText.readingReminders)
        let startedAt = uptimeNanoseconds()
        reminderStore.readOpen { [weak self] outcome in
            guard let self else { return }
            guard self.remindersState.activeReadID == readID else { return }
            self.remindersState.activeReadID = nil
            self.remindersState.isReading = false
            let elapsed = elapsedMilliseconds(since: startedAt)
            guard self.remindersState.generation == readGen else {
                self.retryRemindersIfNeeded()
                return
            }
            switch outcome {
            case .loaded(let items, let listCount, let defaultList, let truncated):
                let line =
                    "reminders read items=\(items.count) lists=\(listCount) source=\(reminderStore.sourceTag) ms=\(elapsed)"
                self.log.write(.info, line)
                self.probe?.write(line)
                self.remindersState.hasReadOpen = true
                self.remindersState.defaultList = defaultList
                self.remindersState.cachedItems = items
                self.remindersState.cachedTruncated = truncated
                let openIDs = Set(items.map(\.id))
                self.remindersState.sessionCompleted.removeAll { openIDs.contains($0.id) }
                if self.remindersState.isScopeOpen {
                    self.feedMergedReminders()
                }
                self.retryRemindersIfNeeded()
            case .failed(let code):
                self.log.write(
                    .warn, "reminders read error=\(code) source=\(reminderStore.sourceTag) ms=\(elapsed)"
                )
                self.remindersState.needsReRead = false
                if self.remindersState.isScopeOpen {
                    self.onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(code))
                }
            }
        }
    }

    private func feedDefaultListOnly(generation expectedGen: UInt64) {
        if remindersState.hasReadOpen || !remindersState.defaultList.isEmpty {
            let (today, nowMinute) = LocalDay.currentDayAndMinute()
            try? core.setReminders(
                ReminderFeed(
                    todayLocalDay: today,
                    nowLocalMinute: nowMinute,
                    defaultList: remindersState.defaultList,
                    records: []
                ))
            return
        }
        reminderStore?.defaultListName { [weak self] outcome in
            guard let self, self.remindersState.generation == expectedGen, self.remindersState.isAddScopeOpen else {
                return
            }
            switch outcome {
            case .loaded(let name):
                self.remindersState.defaultList = name
                let (today, nowMinute) = LocalDay.currentDayAndMinute()
                try? self.core.setReminders(
                    ReminderFeed(
                        todayLocalDay: today,
                        nowLocalMinute: nowMinute,
                        defaultList: name,
                        records: []
                    ))
            case .failed(let code):
                self.onRemindersEmptyMessageChanged?(PersonalAccessText.readRemindersError(code))
            }
        }
    }

    private func retryRemindersIfNeeded() {
        if remindersState.needsReRead, remindersState.isScopeOpen {
            remindersState.needsReRead = false
            remindersState.hasReadOpen = false
            startRemindersRead(generation: remindersState.generation)
        } else {
            remindersState.needsReRead = false
        }
    }

    private func mergedCachedReminders() -> [(item: RawReminder, isCompleted: Bool)] {
        var result = (remindersState.cachedItems ?? []).map { (item: $0, isCompleted: false) }
        for entry in remindersState.sessionCompleted {
            let openOnly = result.map(\.item)
            let idx = resolvedInsertIndex(for: entry, in: openOnly)
            result.insert((item: entry.item, isCompleted: true), at: idx)
        }
        return result
    }

    private func resolvedInsertIndex(for entry: CachedCompletedReminder, in items: [RawReminder]) -> Int {
        if let afterID = entry.afterID, let prevIdx = items.firstIndex(where: { $0.id == afterID }) {
            return prevIdx + 1
        }
        if entry.afterID == nil {
            return 0
        }
        return min(entry.fallbackIndex, items.count)
    }

    private func tokenForReminder(id: String) -> String {
        if let existing = remindersState.idToToken[id] {
            return existing
        }
        let token = "r.\(remindersState.nextTokenID)"
        remindersState.nextTokenID += 1
        remindersState.idToToken[id] = token
        remindersState.tokenToID[token] = id
        return token
    }

    private func feedMergedReminders() {
        let merged = mergedCachedReminders()
        let (today, nowMinute) = LocalDay.currentDayAndMinute()
        let maxDist = Int32(CoreLimits.reminderMaxDayDistance)
        let minDay = today - maxDist
        let maxDay = today + maxDist

        var records: [ReminderRecord] = []
        records.reserveCapacity(merged.count)

        for entry in merged {
            let token = tokenForReminder(id: entry.item.id)
            let clampedDay = entry.item.dueLocalDay.map { min(max($0, minDay), maxDay) }
            records.append(
                ReminderRecord(
                    token: token,
                    title: entry.item.title,
                    listName: entry.item.listName,
                    dueLocalDay: clampedDay,
                    dueLocalMinute: entry.item.dueLocalMinute,
                    isCompleted: entry.isCompleted
                ))
        }
        try? core.setReminders(
            ReminderFeed(
                todayLocalDay: today,
                nowLocalMinute: nowMinute,
                defaultList: remindersState.defaultList,
                records: records
            ))
        onRemindersEmptyMessageChanged?(records.isEmpty ? PersonalAccessText.noRemindersFound : nil)
        if remindersState.cachedTruncated {
            onRemindersTruncatedNotice?(PersonalAccessText.someRemindersOmitted)
        }
    }

    private func handleRemindersStoreChanged() {
        guard remindersState.isScopeOpen else { return }
        if remindersState.isReading {
            remindersState.needsReRead = true
            return
        }
        remindersState.hasReadOpen = false
        startRemindersRead(generation: remindersState.generation)
    }

    private func installRemindersObserverIfNeeded() {
        guard remindersState.changeObserver == nil, let reminderStore else { return }
        remindersState.changeObserver = reminderStore.addChangeObserver { [weak self] in
            self?.handleRemindersStoreChanged()
        }
    }

    private func removeRemindersObserver() {
        if let observer = remindersState.changeObserver {
            reminderStore?.removeChangeObserver(observer)
            remindersState.changeObserver = nil
        }
    }

    private func clearRemindersCoreFeed() {
        try? core.setReminders(.empty)
    }

    private func logReminderOutcome(kind: String, outcome: String, elapsedMs: Int) {
        let line = "reminder \(kind) \(outcome) ms=\(elapsedMs)"
        log.write(.info, line)
        probe?.write(line)
    }
}
