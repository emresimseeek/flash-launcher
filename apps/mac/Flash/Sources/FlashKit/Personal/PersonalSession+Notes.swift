import Carbon
import FlashCore
import Foundation

extension PersonalSession {
    struct NotesState {
        var generation: UInt64 = 0
        var isScopeOpen = false
        var isCreateScopeOpen = false
        var isReading = false
        var activeReadID: UInt64?
        var nextReadID: UInt64 = 0
        var needsReRead = false
        var hasRead = false
        var cachedItems: [RawAppNote]?
        var defaultFolder = ""
        var cachedTruncated = false
        var idToToken: [String: String] = [:]
        var tokenToID: [String: String] = [:]
        var nextTokenID: UInt64 = 0
        var stagedShow: (token: String, id: String)?
    }

    /// Enters `.appNotes`: feeds the per-show cache if already loaded, or starts the seven-event read.
    public func enterAppNotesScope() {
        guard let notesSource else { return }
        notesState.isScopeOpen = true
        notesState.isCreateScopeOpen = false
        notesState.stagedShow = nil
        if notesState.hasRead, let cached = notesState.cachedItems {
            feedNotes(items: cached, truncated: notesState.cachedTruncated)
            return
        }
        startNotesRead(generation: notesState.generation, source: notesSource)
    }

    /// Enters `.appNoteCreate`: feeds the cached default folder or reads only the default folder name.
    public func enterAppNoteCreateScope() {
        guard let notesSource else { return }
        notesState.isCreateScopeOpen = true
        notesState.isScopeOpen = false
        notesState.stagedShow = nil
        if notesState.hasRead || !notesState.defaultFolder.isEmpty {
            feedDefaultFolderOnly()
            return
        }
        onNotesEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
        let expectedGen = notesState.generation
        let startedAt = uptimeNanoseconds()
        notesSource.defaultFolderName { [weak self] outcome in
            guard let self, self.notesState.generation == expectedGen, self.notesState.isCreateScopeOpen else {
                return
            }
            let elapsed = elapsedMilliseconds(since: startedAt)
            switch outcome {
            case .loaded(let folder):
                self.logNoteOutcome(kind: "folder", outcome: "ok", elapsedMs: elapsed)
                self.notesState.defaultFolder = folder
                self.onNotesEmptyMessageChanged?(nil)
                self.feedDefaultFolderOnly()
            case .denied:
                self.logNoteOutcome(kind: "folder", outcome: "denied", elapsedMs: elapsed)
                self.onNotesEmptyMessageChanged?(PersonalAccessText.notesDeniedStatus(panes: PaneNames.current))
                self.onNotesDenied?("Create Apple Note")
            case .didNotStart, .notRunning:
                self.logNoteOutcome(kind: "folder", outcome: "did_not_start", elapsedMs: elapsed)
                self.onNotesEmptyMessageChanged?(PersonalAccessText.notesDidNotStart)
            case .timedOut:
                self.logNoteOutcome(kind: "folder", outcome: "timeout", elapsedMs: elapsed)
                self.onNotesEmptyMessageChanged?(PersonalAccessText.notesDidNotAnswer)
            case .failed(let code):
                self.logNoteOutcome(kind: "folder", outcome: "error=\(code)", elapsedMs: elapsed)
                self.onNotesEmptyMessageChanged?(PersonalAccessText.readNotesError(code))
            }
        }
    }

    /// Leaves `.appNotes`, cancelling any in-flight read and clearing core RAM while preserving per-show cache.
    public func leaveAppNotesScope() {
        notesState.isScopeOpen = false
        notesState.isReading = false
        notesState.activeReadID = nil
        notesState.needsReRead = false
        notesState.generation += 1
        notesSource?.cancelRead()
        clearNotesCoreFeed()
    }

    /// Leaves `.appNoteCreate`, emptying core RAM.
    public func leaveAppNoteCreateScope() {
        notesState.isCreateScopeOpen = false
        notesState.generation += 1
        clearNotesCoreFeed()
    }

    /// Captures the note id for `token` immediately before the panel hides and drops the per-show cache.
    public func stageShowAppNote(token: String) {
        guard let id = notesState.tokenToID[token] else {
            notesState.stagedShow = nil
            return
        }
        notesState.stagedShow = (token, id)
    }

    /// Reveals the note identified by `token` in Apple Notes after the panel has hidden.
    public func showAppNote(token: String) {
        let staged = notesState.stagedShow?.token == token ? notesState.stagedShow?.id : nil
        notesState.stagedShow = nil
        guard let notesSource, let id = staged ?? notesState.tokenToID[token] else {
            logNoteOutcome(kind: "show", outcome: "not_found", elapsedMs: 0)
            onNoteActionFinished?(PersonalAccessText.noteGone)
            return
        }
        let startedAt = uptimeNanoseconds()
        notesSource.show(id: id) { [weak self] outcome in
            guard let self else { return }
            let elapsed = elapsedMilliseconds(since: startedAt)
            switch outcome {
            case .ok:
                self.logNoteOutcome(kind: "show", outcome: "ok", elapsedMs: elapsed)
                self.onNoteActionFinished?(nil)
            case .notFound:
                self.logNoteOutcome(kind: "show", outcome: "not_found", elapsedMs: elapsed)
                self.notesState.cachedItems?.removeAll { $0.id == id }
                self.notesState.hasRead = false
                self.onNoteActionFinished?(PersonalAccessText.noteGone)
            case .denied:
                self.logNoteOutcome(kind: "show", outcome: "denied", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.notesDeniedStatus(panes: PaneNames.current))
                self.onNotesDenied?("Search Apple Notes")
            case .didNotStart, .notRunning:
                self.logNoteOutcome(kind: "show", outcome: "did_not_start", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.notesDidNotStart)
            case .failed(let code):
                self.logNoteOutcome(kind: "show", outcome: "error=\(code)", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.openNoteError(code))
            }
        }
    }

    /// Creates a new note in the default folder, reveals it in Apple Notes, and drops the per-show cache.
    public func createAppNote(text: String) {
        guard let notesSource else {
            onNoteActionFinished?(PersonalAccessText.createNoteError(1))
            return
        }
        let startedAt = uptimeNanoseconds()
        notesSource.create(text: text) { [weak self] outcome in
            guard let self else { return }
            let elapsed = elapsedMilliseconds(since: startedAt)
            switch outcome {
            case .ok:
                self.logNoteOutcome(kind: "create", outcome: "ok", elapsedMs: elapsed)
                self.dropNotesCacheOnly()
                self.onNoteActionFinished?(nil)
            case .notFound:
                self.logNoteOutcome(kind: "create", outcome: "not_found", elapsedMs: elapsed)
                self.dropNotesCacheOnly()
                self.onNoteActionFinished?(PersonalAccessText.createNoteError(Int(errAENoSuchObject)))
            case .denied:
                self.logNoteOutcome(kind: "create", outcome: "denied", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.notesDeniedStatus(panes: PaneNames.current))
                self.onNotesDenied?("Create Apple Note")
            case .didNotStart, .notRunning:
                self.logNoteOutcome(kind: "create", outcome: "did_not_start", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.notesDidNotStart)
            case .failed(let code):
                self.logNoteOutcome(kind: "create", outcome: "error=\(code)", elapsedMs: elapsed)
                self.onNoteActionFinished?(PersonalAccessText.createNoteError(code))
            }
        }
    }

    /// Clears cached note data and cancels any in-flight read when hiding, quitting, or disabling.
    public func hideNotes() {
        notesState.isScopeOpen = false
        notesState.isCreateScopeOpen = false
        notesState.isReading = false
        notesState.activeReadID = nil
        notesState.needsReRead = false
        notesState.generation += 1
        notesSource?.cancelRead()
        notesState.cachedItems = nil
        notesState.hasRead = false
        notesState.defaultFolder = ""
        notesState.cachedTruncated = false
        notesState.idToToken.removeAll()
        notesState.tokenToID.removeAll()
        notesState.nextTokenID = 0
        clearNotesCoreFeed()
    }

    private func dropNotesCacheOnly() {
        notesState.cachedItems = nil
        notesState.hasRead = false
        notesState.cachedTruncated = false
        notesState.idToToken.removeAll()
        notesState.tokenToID.removeAll()
        notesState.nextTokenID = 0
        clearNotesCoreFeed()
    }

    private func startNotesRead(generation readGen: UInt64, source: any NotesSource) {
        if notesState.isReading {
            notesState.needsReRead = true
            onNotesEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
            return
        }
        notesState.isReading = true
        notesState.nextReadID += 1
        let readID = notesState.nextReadID
        notesState.activeReadID = readID
        onNotesEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
        let startedAt = uptimeNanoseconds()
        source.read(
            onFirstReply: { [weak self] in
                guard let self,
                    self.notesState.activeReadID == readID,
                    self.notesState.generation == readGen,
                    self.notesState.isScopeOpen
                else {
                    return
                }
                self.onNotesEmptyMessageChanged?(PersonalAccessText.readingNotes)
            },
            done: { [weak self] outcome in
                guard let self, self.notesState.activeReadID == readID else { return }
                self.handleNotesReadCompletion(
                    outcome: outcome, readGen: readGen, source: source,
                    elapsedMs: elapsedMilliseconds(since: startedAt))
            })
    }

    private func handleNotesReadCompletion(
        outcome: NotesReadOutcome, readGen: UInt64, source: any NotesSource, elapsedMs: Int
    ) {
        notesState.activeReadID = nil
        notesState.isReading = false
        guard notesState.generation == readGen else {
            retryNotesIfNeeded(source: source)
            return
        }
        switch outcome {
        case .loaded(let rawItems, let eventCount, let defaultFolder):
            let cap = CoreLimits.appNoteMaxCount
            let truncated = rawItems.count > cap
            let items = truncated ? Array(rawItems.prefix(cap)) : rawItems
            let line =
                "app_notes read notes=\(items.count) events=\(eventCount) source=\(source.sourceTag) ms=\(elapsedMs)"
            log.write(.info, line)
            probe?.write(line)
            notesState.hasRead = true
            notesState.defaultFolder = defaultFolder
            notesState.cachedItems = items
            notesState.cachedTruncated = truncated
            if notesState.isScopeOpen {
                feedNotes(items: items, truncated: truncated)
            }
            retryNotesIfNeeded(source: source)
        case .mismatched:
            finishFailedRead(
                logOutcome: "mismatch", message: PersonalAccessText.notesChanged, source: source, elapsedMs: elapsedMs)
        case .timedOutBeforeFirstReply:
            finishFailedRead(
                logOutcome: "timeout_first", message: PersonalAccessText.notesDidNotAnswerOpenAgain,
                source: source, elapsedMs: elapsedMs)
        case .timedOut:
            finishFailedRead(
                logOutcome: "timeout", message: PersonalAccessText.notesDidNotAnswer, source: source,
                elapsedMs: elapsedMs)
        case .denied:
            finishFailedRead(
                logOutcome: "denied", message: PersonalAccessText.notesDeniedStatus(panes: PaneNames.current),
                source: source, elapsedMs: elapsedMs)
            if notesState.isScopeOpen {
                onNotesDenied?("Search Apple Notes")
            }
        case .didNotStart, .notRunning:
            finishFailedRead(
                logOutcome: "did_not_start", message: PersonalAccessText.notesDidNotStart,
                source: source, elapsedMs: elapsedMs)
        case .failed(let code):
            finishFailedRead(
                logOutcome: "error=\(code)", message: PersonalAccessText.readNotesError(code),
                source: source, elapsedMs: elapsedMs)
        }
    }

    private func finishFailedRead(
        logOutcome: String, message: String, source: any NotesSource, elapsedMs: Int
    ) {
        log.write(.warn, "app_notes read \(logOutcome) source=\(source.sourceTag) ms=\(elapsedMs)")
        notesState.needsReRead = false
        if notesState.isScopeOpen {
            onNotesEmptyMessageChanged?(message)
        }
    }

    private func retryNotesIfNeeded(source: any NotesSource) {
        if notesState.needsReRead, notesState.isScopeOpen {
            notesState.needsReRead = false
            notesState.hasRead = false
            startNotesRead(generation: notesState.generation, source: source)
        } else {
            notesState.needsReRead = false
        }
    }

    private func feedNotes(items: [RawAppNote], truncated: Bool) {
        let (today, nowMinute) = LocalDay.currentDayAndMinute()
        let maxDist = Int32(CoreLimits.appNoteMaxDayDistance)
        let minDay = today - maxDist
        let maxDay = today + maxDist
        let safeDefaultFolder = ContactFormatterHelper.truncateUTF8(
            notesState.defaultFolder, maxBytes: CoreLimits.appNoteMaxListBytes)
        var records: [AppNoteRecord] = []
        records.reserveCapacity(items.count)
        for item in items {
            let token = tokenForAppNote(id: item.id)
            let safeTitle = ContactFormatterHelper.truncateUTF8(
                item.title, maxBytes: CoreLimits.appNoteMaxTextBytes)
            let safeFolder = ContactFormatterHelper.truncateUTF8(
                item.folder, maxBytes: CoreLimits.appNoteMaxListBytes)
            let clampedDay = item.modifiedLocalDay.map { min(max($0, minDay), maxDay) }
            records.append(
                AppNoteRecord(
                    token: token,
                    title: safeTitle,
                    folder: safeFolder,
                    modifiedLocalDay: clampedDay,
                    modifiedLocalMinute: item.modifiedLocalMinute,
                    isLocked: item.isLocked
                ))
        }
        try? core.setAppNotes(
            AppNoteFeed(
                todayLocalDay: today,
                nowLocalMinute: nowMinute,
                defaultFolder: safeDefaultFolder,
                records: records
            ))
        onNotesEmptyMessageChanged?(records.isEmpty ? PersonalAccessText.noNotesFound : nil)
        if truncated {
            onNotesTruncatedNotice?(PersonalAccessText.someNotesOmitted)
        }
    }

    private func feedDefaultFolderOnly() {
        let (today, nowMinute) = LocalDay.currentDayAndMinute()
        let safeDefaultFolder = ContactFormatterHelper.truncateUTF8(
            notesState.defaultFolder, maxBytes: CoreLimits.appNoteMaxListBytes)
        try? core.setAppNotes(
            AppNoteFeed(
                todayLocalDay: today,
                nowLocalMinute: nowMinute,
                defaultFolder: safeDefaultFolder,
                records: []
            ))
    }

    private func tokenForAppNote(id: String) -> String {
        if let existing = notesState.idToToken[id] {
            return existing
        }
        let token = "n.\(notesState.nextTokenID)"
        notesState.nextTokenID += 1
        notesState.idToToken[id] = token
        notesState.tokenToID[token] = id
        return token
    }

    private func clearNotesCoreFeed() {
        try? core.setAppNotes(.empty)
    }

    private func logNoteOutcome(kind: String, outcome: String, elapsedMs: Int) {
        let line = "app_note \(kind) \(outcome) ms=\(elapsedMs)"
        log.write(.info, line)
        probe?.write(line)
    }
}
