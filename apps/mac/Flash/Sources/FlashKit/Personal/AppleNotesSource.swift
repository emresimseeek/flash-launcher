import AppKit
import Carbon
import CoreServices
import FlashCore
import Foundation

/// Four-char Apple Event and `Notes.sdef` constants used to query, show, and create Apple Notes.
public enum NotesScripting {
    public static let bundleID = "com.apple.Notes"
    public static let noteClass: FourCharCode = fourCharCode("note")
    public static let idProp: FourCharCode = fourCharCode("ID  ")
    public static let nameProp: FourCharCode = fourCharCode("pnam")
    public static let modDateProp: FourCharCode = fourCharCode("asmo")
    public static let lockedProp: FourCharCode = fourCharCode("pwpr")
    public static let containerProp: FourCharCode = fourCharCode("cntr")
    public static let bodyProp: FourCharCode = fourCharCode("body")
    public static let defaultAccountProp: FourCharCode = fourCharCode("dfac")
    public static let defaultFolderProp: FourCharCode = fourCharCode("dfol")
    public static let showSuite: AEEventClass = AEEventClass(fourCharCode("note"))
    public static let showEventID: AEEventID = AEEventID(fourCharCode("show"))
}

/// One note metadata entry decoded from Apple Notes or `--personal-fixture notes.json`.
public struct RawAppNote: Equatable, Sendable {
    public let id: String
    public let title: String
    public let folder: String
    public let modifiedLocalDay: Int32?
    public let modifiedLocalMinute: UInt16?
    public let isLocked: Bool

    public init(
        id: String,
        title: String,
        folder: String,
        modifiedLocalDay: Int32? = nil,
        modifiedLocalMinute: UInt16? = nil,
        isLocked: Bool = false
    ) {
        self.id = id
        self.title = title
        self.folder = folder
        self.modifiedLocalDay = modifiedLocalDay
        self.modifiedLocalMinute = modifiedLocalMinute
        self.isLocked = isLocked
    }

    public init(
        id: String,
        title: String,
        folder: String,
        modifiedAt: Date?,
        isLocked: Bool,
        timeZone: TimeZone = .current
    ) {
        self.id = id
        self.title = title
        self.folder = folder
        if let modifiedAt {
            let converted = LocalDay.currentDayAndMinute(now: modifiedAt, timeZone: timeZone)
            self.modifiedLocalDay = converted.day
            self.modifiedLocalMinute = UInt16(converted.minute)
        } else {
            self.modifiedLocalDay = nil
            self.modifiedLocalMinute = nil
        }
        self.isLocked = isLocked
    }
}

/// Outcome of reading all note metadata and default folder from a `NotesSource`.
public enum NotesReadOutcome: Equatable, Sendable {
    case loaded(items: [RawAppNote], eventCount: Int, defaultFolder: String)
    case mismatched
    case timedOutBeforeFirstReply
    case timedOut
    case denied
    case didNotStart
    case notRunning
    case failed(errorCode: Int)
}

/// Outcome of reading only the default folder name for Create Apple Note.
public enum NotesDefaultFolderOutcome: Equatable, Sendable {
    case loaded(folder: String)
    case timedOut
    case denied
    case didNotStart
    case notRunning
    case failed(errorCode: Int)
}

/// Outcome of opening or creating an Apple Note.
public enum NotesActionOutcome: Equatable, Sendable {
    case ok
    case notFound
    case denied
    case didNotStart
    case notRunning
    case failed(errorCode: Int)
}

/// OS seam for reading, revealing, and creating Apple Notes without hardcoding Apple Events in callers.
@MainActor
public protocol NotesSource: AnyObject {
    var sourceTag: String { get }
    func read(
        onFirstReply: @escaping @MainActor () -> Void,
        done: @escaping @MainActor (NotesReadOutcome) -> Void
    )
    func defaultFolderName(done: @escaping @MainActor (NotesDefaultFolderOutcome) -> Void)
    func show(id: String, done: @escaping @MainActor (NotesActionOutcome) -> Void)
    func create(text: String, done: @escaping @MainActor (NotesActionOutcome) -> Void)
    func cancelRead()
}

/// Live Apple Notes reader and mutator communicating over `AppleEventChannel`'s `.notes` lane.
@MainActor
public final class MacAppleNotesSource: NotesSource {
    /// Bounds the seven-event read (and any single mismatch retry) once Notes starts answering; each
    /// single Apple event already ends at `MacAppleEventPlatform.appleEventTimeoutSeconds` (30 s),
    /// so without this bound a sluggish library read could stay pending for minutes.
    public static let notesReadDeadline: Duration = .seconds(15)
    public let sourceTag = "os"

    private let channel: AppleEventChannel
    private let scheduler: Scheduler
    private let openApplication: @MainActor (URL) -> Void
    private let notesURLProvider: @MainActor () -> URL?
    private var activeFlight: NotesReadFlight?

    public init(
        channel: AppleEventChannel,
        scheduler: Scheduler,
        openApplication: (@MainActor (URL) -> Void)? = nil,
        notesURLProvider: (@MainActor () -> URL?)? = nil
    ) {
        self.channel = channel
        self.scheduler = scheduler
        self.openApplication = openApplication ?? Self.defaultOpenApplication
        self.notesURLProvider =
            notesURLProvider ?? {
                NSWorkspace.shared.urlForApplication(withBundleIdentifier: NotesScripting.bundleID)
            }
    }

    public static func defaultOpenApplication(_ url: URL) {
        let configuration = NSWorkspace.OpenConfiguration()
        // Always activate Notes after sending `show`, because `noteshow` alone does not document
        // bringing a backgrounded Notes window forward.
        configuration.activates = true
        NSWorkspace.shared.openApplication(at: url, configuration: configuration)
    }

    /// Builds the seven `core/getd` requests sent in order for each read attempt.
    public static func readRequests() -> [AppleEventRequest] {
        [
            getRequest(
                steps: [.everyElement(NotesScripting.noteClass), .property(NotesScripting.idProp)],
                expectedReply: .listOf(.text)),
            getRequest(
                steps: [.everyElement(NotesScripting.noteClass), .property(NotesScripting.nameProp)],
                expectedReply: .listOf(.text)),
            getRequest(
                steps: [.everyElement(NotesScripting.noteClass), .property(NotesScripting.modDateProp)],
                expectedReply: .listOf(.date)),
            getRequest(
                steps: [.everyElement(NotesScripting.noteClass), .property(NotesScripting.lockedProp)],
                expectedReply: .listOf(.boolean)),
            getRequest(
                steps: [
                    .everyElement(NotesScripting.noteClass),
                    .property(NotesScripting.containerProp),
                    .property(NotesScripting.nameProp),
                ],
                expectedReply: .listOf(.text)),
            getRequest(
                steps: [.everyElement(NotesScripting.noteClass), .property(NotesScripting.idProp)],
                expectedReply: .listOf(.text)),
            defaultFolderRequest(),
        ]
    }

    /// Builds the single `core/getd` request for `name of default folder of default account`.
    public static func defaultFolderRequest() -> AppleEventRequest {
        getRequest(
            steps: [
                .property(NotesScripting.defaultAccountProp),
                .property(NotesScripting.defaultFolderProp),
                .property(NotesScripting.nameProp),
            ],
            expectedReply: .text)
    }

    /// Builds the `note`/`show` request revealing the note specifier in Notes' UI.
    public static func showRequest(specifier: SpecifierPath) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: NotesScripting.showSuite,
            eventID: NotesScripting.showEventID,
            target: .bundle(NotesScripting.bundleID),
            waitsForReply: true,
            directObject: .specifier(specifier),
            expectedReply: .none,
            queue: .notes)
    }

    /// Builds the `core`/`crel` request creating an HTML note at `default folder of default account`.
    public static func createRequest(text: String) -> AppleEventRequest {
        let html = NotesBody.html(for: text)
        return AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAECreateElement),
            target: .bundle(NotesScripting.bundleID),
            waitsForReply: true,
            parameters: [
                AEKeyword(keyAEObjectClass): .typeCode(NotesScripting.noteClass),
                AEKeyword(keyAEInsertHere): .specifier(
                    SpecifierPath(steps: [
                        .property(NotesScripting.defaultAccountProp),
                        .property(NotesScripting.defaultFolderProp),
                    ])),
                AEKeyword(keyAEPropData): .record([
                    NotesScripting.bodyProp: .text(html)
                ]),
            ],
            expectedReply: .specifier,
            queue: .notes)
    }

    private static func getRequest(
        steps: [SpecifierStep], expectedReply: AppleEventExpectedReply
    ) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(NotesScripting.bundleID),
            waitsForReply: true,
            directObject: .specifier(SpecifierPath(steps: steps)),
            expectedReply: expectedReply,
            queue: .notes)
    }

    public func read(
        onFirstReply: @escaping @MainActor () -> Void,
        done: @escaping @MainActor (NotesReadOutcome) -> Void
    ) {
        cancelRead()
        let flight = NotesReadFlight(
            channel: channel,
            scheduler: scheduler,
            requests: Self.readRequests(),
            onFirstReply: onFirstReply
        )
        activeFlight = flight
        flight.start { [weak self, weak flight] outcome in
            if let flight, self?.activeFlight === flight {
                self?.activeFlight = nil
            }
            done(outcome)
        }
    }

    public func cancelRead() {
        activeFlight?.cancel()
        activeFlight = nil
    }

    public func defaultFolderName(done: @escaping @MainActor (NotesDefaultFolderOutcome) -> Void) {
        let policy = Self.startPolicy()
        channel.send(
            Self.defaultFolderRequest(),
            startsWithoutWindow: policy.starts,
            hides: policy.hides,
            addsToRecentItems: policy.addsToRecentItems
        ) { outcome in
            switch outcome {
            case .sent(let reply):
                done(.loaded(folder: reply.text ?? ""))
            case .denied:
                done(.denied)
            case .didNotStart:
                done(.didNotStart)
            case .notRunning:
                done(.notRunning)
            case .failed(let code):
                done(code == Int32(errAETimeout) ? .timedOut : .failed(errorCode: Int(code)))
            }
        }
    }

    public func show(id: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        let policy = Self.startPolicy()
        let req = Self.showRequest(specifier: SpecifierPath(steps: [.element(NotesScripting.noteClass, id: id)]))
        channel.send(
            req,
            startsWithoutWindow: policy.starts,
            hides: policy.hides,
            addsToRecentItems: policy.addsToRecentItems
        ) { [weak self] outcome in
            guard let self else { return }
            self.finishShowOutcome(outcome, done: done)
        }
    }

    public func create(text: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        let policy = Self.startPolicy()
        channel.send(
            Self.createRequest(text: text),
            startsWithoutWindow: policy.starts,
            hides: policy.hides,
            addsToRecentItems: policy.addsToRecentItems
        ) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent(let reply):
                guard let specifier = reply.specifier else {
                    done(.failed(errorCode: Int(errAECoercionFail)))
                    return
                }
                self.channel.send(Self.showRequest(specifier: specifier), startsWithoutWindow: false) {
                    [weak self] showOutcome in
                    guard let self else { return }
                    self.finishShowOutcome(showOutcome, done: done)
                }
            case .denied:
                done(.denied)
            case .didNotStart:
                done(.didNotStart)
            case .notRunning:
                done(.notRunning)
            case .failed(let code):
                done(.failed(errorCode: Int(code)))
            }
        }
    }

    private func finishShowOutcome(
        _ outcome: SendOutcome, done: @escaping @MainActor (NotesActionOutcome) -> Void
    ) {
        switch outcome {
        case .sent:
            if let url = notesURLProvider() {
                openApplication(url)
            }
            done(.ok)
        case .denied:
            done(.denied)
        case .didNotStart:
            done(.didNotStart)
        case .notRunning:
            done(.notRunning)
        case .failed(let code):
            done(code == Int32(errAENoSuchObject) ? .notFound : .failed(errorCode: Int(code)))
        }
    }

    private static func startPolicy() -> (starts: Bool, hides: Bool, addsToRecentItems: Bool) {
        guard let target = AutomationTarget.byID(AutomationTarget.notesID) else {
            return (true, true, false)
        }
        return (target.canStartHidden, target.hidesWhenStarted, target.addsToRecentItemsOnStart)
    }
}

/// Manages one seven-event read (with at most one retry on note-id mismatch) and its 15 s
/// post-first-reply deadline.
@MainActor
private final class NotesReadFlight {
    private let channel: AppleEventChannel
    private let scheduler: Scheduler
    private let requests: [AppleEventRequest]
    private let onFirstReply: @MainActor () -> Void
    private var done: (@MainActor (NotesReadOutcome) -> Void)?

    private var attempt = 1
    private var isCancelled = false
    private var isFinished = false
    private var hasReceivedFirstReply = false
    private var deadlineTimer: (any ScheduledWork)?

    private var ids1: [String] = []
    private var names: [String] = []
    private var dates: [Date?] = []
    private var locked: [Bool] = []
    private var folders: [String] = []
    private var ids2: [String] = []
    private var defaultFolder = ""

    init(
        channel: AppleEventChannel,
        scheduler: Scheduler,
        requests: [AppleEventRequest],
        onFirstReply: @escaping @MainActor () -> Void
    ) {
        self.channel = channel
        self.scheduler = scheduler
        self.requests = requests
        self.onFirstReply = onFirstReply
    }

    func start(done: @escaping @MainActor (NotesReadOutcome) -> Void) {
        self.done = done
        runStep(index: 0, isInitialSend: true)
    }

    func cancel() {
        isCancelled = true
        deadlineTimer?.cancel()
        deadlineTimer = nil
        done = nil
    }

    private func runStep(index: Int, isInitialSend: Bool) {
        guard !isCancelled && !isFinished else { return }
        if index >= requests.count {
            evaluateAttempt()
            return
        }
        let target = AutomationTarget.byID(AutomationTarget.notesID)
        let starts = isInitialSend && (target?.canStartHidden ?? true)
        let hides = target?.hidesWhenStarted ?? true
        let recent = target?.addsToRecentItemsOnStart ?? false
        channel.send(
            requests[index],
            startsWithoutWindow: starts,
            hides: hides,
            addsToRecentItems: recent
        ) { [weak self] outcome in
            guard let self, !self.isCancelled, !self.isFinished else { return }
            self.handleStepOutcome(index: index, isInitialSend: isInitialSend, outcome: outcome)
        }
    }

    private func handleStepOutcome(index: Int, isInitialSend: Bool, outcome: SendOutcome) {
        switch outcome {
        case .denied:
            finish(.denied)
        case .didNotStart:
            finish(.didNotStart)
        case .notRunning:
            finish(.notRunning)
        case .failed(let code):
            if code == Int32(errAETimeout) {
                finish(!hasReceivedFirstReply && isInitialSend ? .timedOutBeforeFirstReply : .timedOut)
            } else {
                finish(.failed(errorCode: Int(code)))
            }
        case .sent(let reply):
            guard storeReply(index: index, reply: reply) else {
                finish(.failed(errorCode: Int(errAECoercionFail)))
                return
            }
            if !hasReceivedFirstReply {
                hasReceivedFirstReply = true
                deadlineTimer = scheduler.schedule(after: MacAppleNotesSource.notesReadDeadline) {
                    [weak self] in
                    guard let self, !self.isCancelled, !self.isFinished else { return }
                    self.finish(.timedOut)
                }
                onFirstReply()
            }
            runStep(index: index + 1, isInitialSend: false)
        }
    }

    private func storeReply(index: Int, reply: AppleEventReply) -> Bool {
        switch index {
        case 0:
            guard let list = extractStrings(reply.list, allowMissing: false) else { return false }
            ids1 = list
            return true
        case 1:
            guard let list = extractStrings(reply.list, allowMissing: true) else { return false }
            names = list
            return true
        case 2:
            guard let list = extractDates(reply.list) else { return false }
            dates = list
            return true
        case 3:
            guard let list = extractBools(reply.list) else { return false }
            locked = list
            return true
        case 4:
            guard let list = extractStrings(reply.list, allowMissing: true) else { return false }
            folders = list
            return true
        case 5:
            guard let list = extractStrings(reply.list, allowMissing: false) else { return false }
            ids2 = list
            return true
        case 6:
            defaultFolder = reply.text ?? ""
            return true
        default:
            return false
        }
    }

    private func evaluateAttempt() {
        let count = ids1.count
        let lengthsMatch =
            names.count == count
            && dates.count == count
            && locked.count == count
            && folders.count == count
        if lengthsMatch && ids1 == ids2 {
            var items: [RawAppNote] = []
            items.reserveCapacity(count)
            for i in 0..<count {
                items.append(
                    RawAppNote(
                        id: ids1[i],
                        title: names[i],
                        folder: folders[i],
                        modifiedAt: dates[i],
                        isLocked: locked[i]
                    ))
            }
            finish(.loaded(items: items, eventCount: 7 * attempt, defaultFolder: defaultFolder))
            return
        }
        if attempt == 1 {
            attempt = 2
            ids1 = []
            names = []
            dates = []
            locked = []
            folders = []
            ids2 = []
            defaultFolder = ""
            runStep(index: 0, isInitialSend: false)
        } else {
            finish(.mismatched)
        }
    }

    private func finish(_ outcome: NotesReadOutcome) {
        guard !isFinished else { return }
        isFinished = true
        deadlineTimer?.cancel()
        deadlineTimer = nil
        let callback = done
        done = nil
        callback?(outcome)
    }

    private func extractStrings(_ values: [AppleEventReplyValue]?, allowMissing: Bool) -> [String]? {
        guard let values else { return nil }
        var out: [String] = []
        out.reserveCapacity(values.count)
        for val in values {
            switch val {
            case .text(let str):
                out.append(str)
            case .missing where allowMissing:
                out.append("")
            default:
                return nil
            }
        }
        return out
    }

    private func extractDates(_ values: [AppleEventReplyValue]?) -> [Date?]? {
        guard let values else { return nil }
        var out: [Date?] = []
        out.reserveCapacity(values.count)
        for val in values {
            switch val {
            case .date(let date):
                out.append(date)
            case .missing:
                out.append(nil)
            default:
                return nil
            }
        }
        return out
    }

    private func extractBools(_ values: [AppleEventReplyValue]?) -> [Bool]? {
        guard let values else { return nil }
        var out: [Bool] = []
        out.reserveCapacity(values.count)
        for val in values {
            switch val {
            case .boolean(let flag):
                out.append(flag)
            case .missing:
                out.append(false)
            default:
                return nil
            }
        }
        return out
    }
}

private struct FixtureNoteItem: Decodable {
    let id: String
    let title: String
    let folder: String
    let modifiedLocalDay: Int32?
    let modifiedDayOffset: Int?
    let modifiedMinute: UInt16?
    let locked: Bool?
}

private struct FixtureNotesFile: Decodable {
    let defaultFolder: String
    let items: [FixtureNoteItem]
}

/// Timing-mode notes store reading `--personal-fixture notes.json` without sending Apple Events.
@MainActor
public final class FixtureNotesSource: NotesSource {
    public let sourceTag = "fixture"
    private let fixtureDirectory: URL?
    private let automationOverride: AutomationOverride?
    private let probe: TimingProbe?
    private var loaded: (defaultFolder: String, items: [FixtureNoteState])?

    private struct FixtureNoteState {
        let id: String
        let title: String
        let folder: String
        let modifiedLocalDay: Int32?
        let modifiedLocalMinute: UInt16?
        let isLocked: Bool
    }

    public init(
        fixtureDirectory: URL?,
        automationOverride: AutomationOverride?,
        probe: TimingProbe? = nil
    ) {
        self.fixtureDirectory = fixtureDirectory
        self.automationOverride = automationOverride
        self.probe = probe
    }

    public func read(
        onFirstReply: @escaping @MainActor () -> Void,
        done: @escaping @MainActor (NotesReadOutcome) -> Void
    ) {
        if automationOverride == .denied {
            Task { @MainActor in done(.denied) }
            return
        }
        switch ensureLoadedSync() {
        case .failure(let err):
            Task { @MainActor in done(.failed(errorCode: (err as NSError).code)) }
        case .success(let snapshot):
            let items = snapshot.items.map { item in
                RawAppNote(
                    id: item.id,
                    title: item.title,
                    folder: item.folder,
                    modifiedLocalDay: item.modifiedLocalDay,
                    modifiedLocalMinute: item.modifiedLocalMinute,
                    isLocked: item.isLocked
                )
            }
            Task { @MainActor in
                onFirstReply()
                done(.loaded(items: items, eventCount: 7, defaultFolder: snapshot.defaultFolder))
            }
        }
    }

    public func defaultFolderName(done: @escaping @MainActor (NotesDefaultFolderOutcome) -> Void) {
        if automationOverride == .denied {
            Task { @MainActor in done(.denied) }
            return
        }
        switch ensureLoadedSync() {
        case .failure(let err):
            Task { @MainActor in done(.failed(errorCode: (err as NSError).code)) }
        case .success(let snapshot):
            Task { @MainActor in done(.loaded(folder: snapshot.defaultFolder)) }
        }
    }

    public func show(id: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        if automationOverride == .denied {
            Task { @MainActor in done(.denied) }
            return
        }
        guard case .success(let snapshot) = ensureLoadedSync(),
            snapshot.items.contains(where: { $0.id == id })
        else {
            Task { @MainActor in done(.notFound) }
            return
        }
        probe?.write("app_note show recorded")
        Task { @MainActor in done(.ok) }
    }

    public func create(text: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        if automationOverride == .denied {
            Task { @MainActor in done(.denied) }
            return
        }
        guard case .success(var snapshot) = ensureLoadedSync() else {
            Task { @MainActor in done(.failed(errorCode: 1)) }
            return
        }
        let now = LocalDay.currentDayAndMinute()
        let nextID = "fx.note.\(snapshot.items.count + 1)"
        snapshot.items.append(
            FixtureNoteState(
                id: nextID,
                title: text,
                folder: snapshot.defaultFolder,
                modifiedLocalDay: now.day,
                modifiedLocalMinute: UInt16(now.minute),
                isLocked: false
            ))
        loaded = snapshot
        probe?.write("app_note create recorded")
        Task { @MainActor in done(.ok) }
    }

    public func cancelRead() {}

    private func ensureLoadedSync() -> Result<(defaultFolder: String, items: [FixtureNoteState]), any Error> {
        if let loaded { return .success(loaded) }
        guard let directory = fixtureDirectory else {
            let empty: (String, [FixtureNoteState]) = ("Notes", [])
            loaded = empty
            return .success(empty)
        }
        let fileURL = directory.appending(path: "notes.json", directoryHint: .notDirectory)
        guard FileManager.default.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            let empty: (String, [FixtureNoteState]) = ("Notes", [])
            loaded = empty
            return .success(empty)
        }
        do {
            let data = try Data(contentsOf: fileURL)
            let decoded = try JSONDecoder().decode(FixtureNotesFile.self, from: data)
            let today = LocalDay.currentDayAndMinute().day
            let items = decoded.items.map { raw in
                let day = raw.modifiedLocalDay ?? raw.modifiedDayOffset.map { today + Int32($0) }
                return FixtureNoteState(
                    id: raw.id,
                    title: raw.title,
                    folder: raw.folder,
                    modifiedLocalDay: day,
                    modifiedLocalMinute: raw.modifiedMinute,
                    isLocked: raw.locked ?? false
                )
            }
            let result = (decoded.defaultFolder, items)
            loaded = result
            return .success(result)
        } catch {
            return .failure(error)
        }
    }
}
