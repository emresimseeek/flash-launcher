@preconcurrency import EventKit
import FlashCore
import Foundation

/// One open or session-completed reminder decoded from EventKit or a fixture file.
public struct RawReminder: Equatable, Sendable {
    public let id: String
    public let title: String
    public let listName: String
    public let dueLocalDay: Int32?
    public let dueLocalMinute: UInt16?
    public let creationDate: Date?

    public init(
        id: String,
        title: String,
        listName: String,
        dueLocalDay: Int32? = nil,
        dueLocalMinute: UInt16? = nil,
        creationDate: Date? = nil
    ) {
        self.id = id
        self.title = title
        self.listName = listName
        self.dueLocalDay = dueLocalDay
        self.dueLocalMinute = dueLocalMinute
        self.creationDate = creationDate
    }
}

/// Outcome of reading incomplete reminders across all lists.
public enum ReminderReadOutcome: Equatable, Sendable {
    case loaded(items: [RawReminder], listCount: Int, defaultList: String, truncated: Bool)
    case failed(errorCode: Int)
}

/// Outcome of querying only the default reminder list name.
public enum ReminderDefaultListOutcome: Equatable, Sendable {
    case loaded(name: String)
    case failed(errorCode: Int)
}

/// Outcome of completing, reopening, or adding one reminder.
public enum ReminderMutationOutcome: Equatable, Sendable {
    case ok
    case notFound
    case noDefaultList
    case failed(errorCode: Int)
}

/// Seam around `EKEventStore` so tests inject fakes and timing mode uses fixtures.
@MainActor
public protocol ReminderStore: AnyObject {
    var sourceTag: String { get }
    func authorizationStatus() -> PersonalAccess
    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void)
    func readOpen(done: @escaping @MainActor (ReminderReadOutcome) -> Void)
    func defaultListName(done: @escaping @MainActor (ReminderDefaultListOutcome) -> Void)
    func complete(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void)
    func reopen(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void)
    func add(title: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void)
    func cancelRead()
    func releaseStore()
    func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject?
    func removeChangeObserver(_ token: AnyObject)
}

/// Helper keeping undated ordering consistent across OS EventKit reads and fixtures.
public enum ReminderSourceHelper {
    /// Orders reminders with due dates before undated ones, sorting undated rows newest-first by `creationDate`.
    public static func orderForFeed(_ items: [RawReminder]) -> [RawReminder] {
        var dated: [RawReminder] = []
        var undated: [RawReminder] = []
        dated.reserveCapacity(items.count)
        for item in items {
            if item.dueLocalDay != nil {
                dated.append(item)
            } else {
                undated.append(item)
            }
        }
        undated.sort { lhs, rhs in
            switch (lhs.creationDate, rhs.creationDate) {
            case (let l?, let r?):
                return l > r
            case (_?, nil):
                return true
            case (nil, _?):
                return false
            case (nil, nil):
                return false
            }
        }
        dated.append(contentsOf: undated)
        return dated
    }

    /// Truncates `items` to `CoreLimits.reminderMaxCount` and normalizes empty list names safely.
    public static func capAndNormalize(
        _ items: [RawReminder],
        maxCount: Int = CoreLimits.reminderMaxCount
    ) -> (items: [RawReminder], listCount: Int, truncated: Bool) {
        let ordered = orderForFeed(items)
        let truncated = ordered.count > maxCount
        let kept = truncated ? Array(ordered.prefix(maxCount)) : ordered
        var seenLists: Set<String> = []
        let normalized = kept.map { item in
            let safeList =
                item.listName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? "Reminders"
                : ContactFormatterHelper.truncateUTF8(item.listName, maxBytes: CoreLimits.reminderMaxListBytes)
            seenLists.insert(safeList)
            let safeTitle = ContactFormatterHelper.truncateUTF8(
                item.title, maxBytes: CoreLimits.reminderMaxTitleBytes)
            return RawReminder(
                id: item.id,
                title: safeTitle,
                listName: safeList,
                dueLocalDay: item.dueLocalDay,
                dueLocalMinute: item.dueLocalMinute,
                creationDate: item.creationDate
            )
        }
        return (normalized, seenLists.count, truncated)
    }
}

/// Live EventKit store creating at most one `EKEventStore` per panel show on a serial utility queue.
@MainActor
public final class MacReminderStore: ReminderStore {
    public nonisolated static let queueLabel = "flash.personal.reminders"

    private final class StoreState: @unchecked Sendable {
        var store: EKEventStore?
        var activeFetch: (id: UInt64, token: AnyObject)?
        var nextFetchID: UInt64 = 0
    }

    public let sourceTag = "os"
    private let queue = DispatchQueue(label: MacReminderStore.queueLabel, qos: .utility)
    private let state = StoreState()

    public init() {}

    public func authorizationStatus() -> PersonalAccess {
        Self.mapAuthorizationStatus(EKEventStore.authorizationStatus(for: .reminder))
    }

    /// Maps EventKit's authorization status, allowing only `.fullAccess` (`EKAuthorizationStatus.authorized`
    /// is aliased to `.fullAccess` in `EKTypes.h`, while `.writeOnly` is refused).
    public nonisolated static func mapAuthorizationStatus(_ status: EKAuthorizationStatus) -> PersonalAccess {
        switch status {
        case .fullAccess:
            return .authorized
        case .writeOnly, .denied:
            return .denied
        case .notDetermined:
            return .notDetermined
        case .restricted:
            return .restricted
        @unknown default:
            return .couldNotCheck
        }
    }

    public func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
        let state = self.state
        queue.async {
            let store = Self.ensureStore(in: state)
            store.requestFullAccessToReminders { _, _ in
                let mapped = Self.mapAuthorizationStatus(EKEventStore.authorizationStatus(for: .reminder))
                Task { @MainActor in done(mapped) }
            }
        }
    }

    public func readOpen(done: @escaping @MainActor (ReminderReadOutcome) -> Void) {
        let state = self.state
        let queue = self.queue
        queue.async {
            let store = Self.ensureStore(in: state)
            if let priorFetch = state.activeFetch {
                store.cancelFetchRequest(priorFetch.token)
                state.activeFetch = nil
            }
            state.nextFetchID &+= 1
            let fetchID = state.nextFetchID
            let defaultList = ContactFormatterHelper.truncateUTF8(
                store.defaultCalendarForNewReminders()?.title ?? "",
                maxBytes: CoreLimits.reminderMaxListBytes
            )
            let predicate = store.predicateForIncompleteReminders(
                withDueDateStarting: nil, ending: nil, calendars: nil
            )
            let token = store.fetchReminders(matching: predicate) { fetched in
                let outcome: ReminderReadOutcome = autoreleasepool {
                    guard let fetched else {
                        return .failed(errorCode: 0)
                    }
                    let tz = TimeZone.current
                    let extracted = fetched.map { item in
                        let (day, minute) = LocalDay.dueDayAndMinute(from: item.dueDateComponents, timeZone: tz)
                        return RawReminder(
                            id: item.calendarItemIdentifier,
                            title: item.title ?? "",
                            listName: item.calendar?.title ?? "",
                            dueLocalDay: day,
                            dueLocalMinute: minute,
                            creationDate: item.creationDate
                        )
                    }
                    let capped = ReminderSourceHelper.capAndNormalize(extracted)
                    return .loaded(
                        items: capped.items,
                        listCount: capped.listCount,
                        defaultList: defaultList,
                        truncated: capped.truncated
                    )
                }
                withExtendedLifetime(store) {}
                queue.async {
                    if state.activeFetch?.id == fetchID {
                        state.activeFetch = nil
                    }
                    Task { @MainActor in done(outcome) }
                }
            }
            state.activeFetch = (id: fetchID, token: token as AnyObject)
        }
    }

    public func defaultListName(done: @escaping @MainActor (ReminderDefaultListOutcome) -> Void) {
        let state = self.state
        queue.async {
            let store = Self.ensureStore(in: state)
            let name = ContactFormatterHelper.truncateUTF8(
                store.defaultCalendarForNewReminders()?.title ?? "",
                maxBytes: CoreLimits.reminderMaxListBytes
            )
            Task { @MainActor in done(.loaded(name: name)) }
        }
    }

    public func complete(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        mutateCompletion(id: id, completed: true, done: done)
    }

    public func reopen(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        mutateCompletion(id: id, completed: false, done: done)
    }

    private func mutateCompletion(
        id: String,
        completed: Bool,
        done: @escaping @MainActor (ReminderMutationOutcome) -> Void
    ) {
        let state = self.state
        queue.async {
            let outcome: ReminderMutationOutcome = autoreleasepool {
                let store = Self.ensureStore(in: state)
                guard let reminder = store.calendarItem(withIdentifier: id) as? EKReminder else {
                    return .notFound
                }
                reminder.isCompleted = completed
                do {
                    try store.save(reminder, commit: true)
                    return .ok
                } catch {
                    return .failed(errorCode: (error as NSError).code)
                }
            }
            Task { @MainActor in done(outcome) }
        }
    }

    public func add(title: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        let state = self.state
        queue.async {
            let outcome: ReminderMutationOutcome = autoreleasepool {
                let store = Self.ensureStore(in: state)
                guard let defaultCalendar = store.defaultCalendarForNewReminders() else {
                    return .noDefaultList
                }
                let reminder = EKReminder(eventStore: store)
                reminder.title = title
                reminder.calendar = defaultCalendar
                do {
                    try store.save(reminder, commit: true)
                    return .ok
                } catch {
                    return .failed(errorCode: (error as NSError).code)
                }
            }
            Task { @MainActor in done(outcome) }
        }
    }

    public func cancelRead() {
        let state = self.state
        queue.async {
            if let active = state.activeFetch, let store = state.store {
                store.cancelFetchRequest(active.token)
            }
            state.activeFetch = nil
        }
    }

    public func releaseStore() {
        let state = self.state
        queue.async {
            if let active = state.activeFetch, let store = state.store {
                store.cancelFetchRequest(active.token)
            }
            state.activeFetch = nil
            state.store = nil
        }
    }

    public func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? {
        NotificationCenter.default.addObserver(
            forName: .EKEventStoreChanged, object: nil, queue: .main
        ) { _ in
            Task { @MainActor in handler() }
        }
    }

    public func removeChangeObserver(_ token: AnyObject) {
        NotificationCenter.default.removeObserver(token)
    }

    private nonisolated static func ensureStore(in state: StoreState) -> EKEventStore {
        if let existing = state.store {
            return existing
        }
        let created = EKEventStore()
        state.store = created
        return created
    }
}

/// JSON item decoded from `--personal-fixture reminders.json` in timing mode.
private struct FixtureReminderItem: Decodable {
    let id: String
    let title: String
    let listName: String
    let dueLocalDay: Int32?
    let dueDayOffset: Int?
    let dueMinute: UInt16?
    let completed: Bool?
}

private struct FixtureRemindersFile: Decodable {
    let defaultList: String
    let items: [FixtureReminderItem]
}

/// Timing-mode reminders store reading `--personal-fixture reminders.json` without EventKit calls.
@MainActor
public final class FixtureReminderStore: ReminderStore {
    public let sourceTag = "fixture"
    private let fixtureDirectory: URL?
    private let accessOverride: PersonalAccessOverride?
    private let probe: TimingProbe?
    private var requestedInMemory: PersonalAccess?
    private var loaded: (defaultList: String, items: [FixtureReminderState])?
    private let queue = DispatchQueue(label: "flash.personal.reminders.fixture", qos: .utility)

    private struct FixtureReminderState {
        let id: String
        let title: String
        let listName: String
        let dueLocalDay: Int32?
        let dueLocalMinute: UInt16?
        var completed: Bool
    }

    public init(
        fixtureDirectory: URL?,
        accessOverride: PersonalAccessOverride?,
        probe: TimingProbe? = nil
    ) {
        self.fixtureDirectory = fixtureDirectory
        self.accessOverride = accessOverride
        self.probe = probe
    }

    public func authorizationStatus() -> PersonalAccess {
        if let requestedInMemory {
            return requestedInMemory
        }
        switch accessOverride {
        case .allowed, .none: return .authorized
        case .notAsked: return .notDetermined
        case .denied: return .denied
        }
    }

    public func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
        let next: PersonalAccess =
            switch authorizationStatus() {
            case .notDetermined: .authorized
            case let current: current
            }
        requestedInMemory = next
        Task { @MainActor in done(next) }
    }

    public func readOpen(done: @escaping @MainActor (ReminderReadOutcome) -> Void) {
        let stateResult = ensureLoadedSync()
        switch stateResult {
        case .failure(let err):
            Task { @MainActor in done(.failed(errorCode: (err as NSError).code)) }
        case .success(let snapshot):
            let open = snapshot.items.filter { !$0.completed }.map { item in
                RawReminder(
                    id: item.id,
                    title: item.title,
                    listName: item.listName,
                    dueLocalDay: item.dueLocalDay,
                    dueLocalMinute: item.dueLocalMinute
                )
            }
            let capped = ReminderSourceHelper.capAndNormalize(open)
            Task { @MainActor in
                done(
                    .loaded(
                        items: capped.items,
                        listCount: capped.listCount,
                        defaultList: snapshot.defaultList,
                        truncated: capped.truncated
                    ))
            }
        }
    }

    public func defaultListName(done: @escaping @MainActor (ReminderDefaultListOutcome) -> Void) {
        switch ensureLoadedSync() {
        case .failure(let err):
            Task { @MainActor in done(.failed(errorCode: (err as NSError).code)) }
        case .success(let snapshot):
            Task { @MainActor in done(.loaded(name: snapshot.defaultList)) }
        }
    }

    public func complete(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        guard case .success(var snapshot) = ensureLoadedSync() else {
            Task { @MainActor in done(.failed(errorCode: 1)) }
            return
        }
        guard let idx = snapshot.items.firstIndex(where: { $0.id == id }) else {
            Task { @MainActor in done(.notFound) }
            return
        }
        snapshot.items[idx].completed = true
        loaded = snapshot
        probe?.write("reminder complete recorded")
        Task { @MainActor in done(.ok) }
    }

    public func reopen(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        guard case .success(var snapshot) = ensureLoadedSync() else {
            Task { @MainActor in done(.failed(errorCode: 1)) }
            return
        }
        guard let idx = snapshot.items.firstIndex(where: { $0.id == id }) else {
            Task { @MainActor in done(.notFound) }
            return
        }
        snapshot.items[idx].completed = false
        loaded = snapshot
        probe?.write("reminder reopen recorded")
        Task { @MainActor in done(.ok) }
    }

    public func add(title: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        guard case .success(var snapshot) = ensureLoadedSync() else {
            Task { @MainActor in done(.failed(errorCode: 1)) }
            return
        }
        guard !snapshot.defaultList.isEmpty else {
            Task { @MainActor in done(.noDefaultList) }
            return
        }
        let nextID = "fx.\(snapshot.items.count + 1)"
        snapshot.items.append(
            FixtureReminderState(
                id: nextID,
                title: title,
                listName: snapshot.defaultList,
                dueLocalDay: nil,
                dueLocalMinute: nil,
                completed: false
            ))
        loaded = snapshot
        probe?.write("reminder add recorded")
        Task { @MainActor in done(.ok) }
    }

    public func cancelRead() {}
    public func releaseStore() {}
    public func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? { nil }
    public func removeChangeObserver(_ token: AnyObject) {}

    private func ensureLoadedSync() -> Result<(defaultList: String, items: [FixtureReminderState]), any Error> {
        if let loaded { return .success(loaded) }
        guard let directory = fixtureDirectory else {
            let empty: (String, [FixtureReminderState]) = ("Reminders", [])
            loaded = empty
            return .success(empty)
        }
        let fileURL = directory.appending(path: "reminders.json", directoryHint: .notDirectory)
        guard FileManager.default.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            let empty: (String, [FixtureReminderState]) = ("Reminders", [])
            loaded = empty
            return .success(empty)
        }
        do {
            let data = try Data(contentsOf: fileURL)
            let decoded = try JSONDecoder().decode(FixtureRemindersFile.self, from: data)
            let today = LocalDay.currentDayAndMinute().day
            let items = decoded.items.map { raw in
                let dueDay = raw.dueLocalDay ?? raw.dueDayOffset.map { today + Int32($0) }
                return FixtureReminderState(
                    id: raw.id,
                    title: raw.title,
                    listName: raw.listName,
                    dueLocalDay: dueDay,
                    dueLocalMinute: raw.dueMinute,
                    completed: raw.completed ?? false
                )
            }
            let result = (decoded.defaultList, items)
            loaded = result
            return .success(result)
        } catch {
            return .failure(error)
        }
    }
}
