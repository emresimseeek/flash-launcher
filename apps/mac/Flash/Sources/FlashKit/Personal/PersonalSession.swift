import FlashCore
import Foundation

/// Per-show cache, observer, and generation guard for personal Apple data scopes (`Scope::Contacts`,
/// `Scope::Reminders`, `Scope::ReminderAdd`, `Scope::AppNotes`, and `Scope::AppNoteCreate`).
@MainActor
public final class PersonalSession {
    let core: CoreClient
    private let contactSource: any ContactSource
    let reminderStore: (any ReminderStore)?
    let notesSource: (any NotesSource)?
    let log: LogSink
    let probe: TimingProbe?

    public var onEmptyMessageChanged: (@MainActor (String?) -> Void)?
    public var onTruncatedNotice: (@MainActor (String) -> Void)?
    public var onContactsDenied: (@MainActor () -> Void)?

    public var onRemindersEmptyMessageChanged: (@MainActor (String?) -> Void)?
    public var onRemindersTruncatedNotice: (@MainActor (String) -> Void)?
    public var onRemindersDenied: (@MainActor (String) -> Void)?
    public var onReminderGone: (@MainActor (String) -> Void)?
    public var onReminderMutationFinished: (@MainActor (_ statusText: String?) -> Void)?

    public var onNotesEmptyMessageChanged: (@MainActor (String?) -> Void)?
    public var onNotesTruncatedNotice: (@MainActor (String) -> Void)?
    public var onNotesDenied: (@MainActor (String) -> Void)?
    public var onNoteActionFinished: (@MainActor (_ statusText: String?) -> Void)?

    private var generation: UInt64 = 0
    private var isScopeOpen = false
    private var isReading = false
    private var needsReRead = false
    private var cache: [ContactRecord]?
    private var cacheTruncated = false
    private var changeObserver: AnyObject?
    var remindersState = RemindersState()
    var notesState = NotesState()

    public init(
        core: CoreClient,
        contactSource: any ContactSource,
        reminderStore: (any ReminderStore)? = nil,
        notesSource: (any NotesSource)? = nil,
        log: LogSink,
        probe: TimingProbe? = nil
    ) {
        self.core = core
        self.contactSource = contactSource
        self.reminderStore = reminderStore
        self.notesSource = notesSource
        self.log = log
        self.probe = probe
    }

    public func enterContactsScope() {
        isScopeOpen = true
        installObserverIfNeeded()
        let startedAt = uptimeNanoseconds()
        let auth = contactSource.authorizationStatus()
        logAccess(state: auth, elapsedMs: elapsedMilliseconds(since: startedAt))

        switch auth {
        case .authorized:
            feedCacheOrStartRead(generation: generation)
        case .notDetermined:
            onEmptyMessageChanged?(PersonalAccessText.waitingForMacOS)
            let requestGen = generation
            let promptStarted = uptimeNanoseconds()
            contactSource.requestAccess { [weak self] grantedState in
                guard let self, self.generation == requestGen, self.isScopeOpen else { return }
                self.logAccess(state: grantedState, elapsedMs: elapsedMilliseconds(since: promptStarted))
                switch grantedState {
                case .authorized:
                    self.feedCacheOrStartRead(generation: requestGen)
                case .denied, .restricted:
                    self.onEmptyMessageChanged?(PersonalAccessText.contactsDeniedStatus)
                    self.onContactsDenied?()
                case .notDetermined, .couldNotCheck:
                    self.onEmptyMessageChanged?(PersonalAccessText.readContactsError(0))
                }
            }
        case .denied, .restricted:
            onEmptyMessageChanged?(PersonalAccessText.contactsDeniedStatus)
            onContactsDenied?()
        case .couldNotCheck:
            onEmptyMessageChanged?(PersonalAccessText.readContactsError(0))
        }
    }

    /// Empties the core's RAM list when leaving `.contacts` while keeping the per-show cache.
    public func leaveContactsScope() {
        isScopeOpen = false
        needsReRead = false
        generation += 1
        removeObserver()
        clearCoreFeed()
    }

    /// Empties every personal core feed and drops all per-show caches and observers when hiding or quitting.
    public func hide() {
        hideContacts()
        hideReminders()
        hideNotes()
    }

    /// Empties the Contacts core feed and drops the Contacts per-show cache and observer.
    public func hideContacts() {
        isScopeOpen = false
        needsReRead = false
        generation += 1
        removeObserver()
        cache = nil
        cacheTruncated = false
        clearCoreFeed()
    }

    private func feedCacheOrStartRead(generation expectedGen: UInt64) {
        if let cached = cache {
            try? core.setContacts(cached)
            onEmptyMessageChanged?(cached.isEmpty ? PersonalAccessText.noContactsFound : nil)
            if cacheTruncated {
                onTruncatedNotice?(PersonalAccessText.someContactsOmitted)
            }
            return
        }
        startRead(generation: expectedGen)
    }

    private func startRead(generation readGen: UInt64) {
        if isReading {
            needsReRead = true
            onEmptyMessageChanged?(PersonalAccessText.readingContacts)
            return
        }
        isReading = true
        onEmptyMessageChanged?(PersonalAccessText.readingContacts)
        let startedAt = uptimeNanoseconds()
        contactSource.readContacts { [weak self] outcome in
            guard let self else { return }
            self.isReading = false
            let elapsed = elapsedMilliseconds(since: startedAt)
            guard self.generation == readGen else {
                self.retryIfNeeded()
                return
            }
            switch outcome {
            case .loaded(let records, let peopleCount, let truncated):
                let line =
                    "contacts read values=\(records.count) people=\(peopleCount) source=\(self.contactSource.sourceTag) ms=\(elapsed)"
                self.log.write(.info, line)
                self.probe?.write(line)
                self.cache = records
                self.cacheTruncated = truncated
                if self.isScopeOpen {
                    try? self.core.setContacts(records)
                    self.onEmptyMessageChanged?(records.isEmpty ? PersonalAccessText.noContactsFound : nil)
                    if truncated {
                        self.onTruncatedNotice?(PersonalAccessText.someContactsOmitted)
                    }
                }
                self.retryIfNeeded()
            case .failed(let code):
                let sourceTag = self.contactSource.sourceTag
                self.log.write(.warn, "contacts read error=\(code) source=\(sourceTag) ms=\(elapsed)")
                self.needsReRead = false
                if self.isScopeOpen {
                    self.onEmptyMessageChanged?(PersonalAccessText.readContactsError(code))
                }
            }
        }
    }

    private func retryIfNeeded() {
        if needsReRead, isScopeOpen {
            needsReRead = false
            cache = nil
            cacheTruncated = false
            startRead(generation: generation)
        } else {
            needsReRead = false
        }
    }

    private func handleStoreChanged() {
        guard isScopeOpen else { return }
        if isReading {
            needsReRead = true
            return
        }
        cache = nil
        cacheTruncated = false
        generation += 1
        startRead(generation: generation)
    }

    private func installObserverIfNeeded() {
        guard changeObserver == nil else { return }
        changeObserver = contactSource.addChangeObserver { [weak self] in
            self?.handleStoreChanged()
        }
    }

    private func removeObserver() {
        if let observer = changeObserver {
            contactSource.removeChangeObserver(observer)
            changeObserver = nil
        }
    }

    private func clearCoreFeed() {
        try? core.setContacts([])
    }

    func logAccess(kind: String = "contacts", state: PersonalAccess, elapsedMs: Int) {
        let line = "personal access kind=\(kind) state=\(state.logName) ms=\(elapsedMs)"
        log.write(.info, line)
        probe?.write(line)
    }
}

func elapsedMilliseconds(since startedAt: UInt64) -> Int {
    let now = uptimeNanoseconds()
    return Int(now >= startedAt ? (now - startedAt) / 1_000_000 : 0)
}
