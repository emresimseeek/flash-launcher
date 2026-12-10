import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Records what the session told the panel.
@MainActor
final class SessionRecorder: SearchSessionDelegate {
    private(set) var reloads = 0
    private(set) var moves: [(Int, String?)] = []
    private(set) var willOpen: [String] = []
    private(set) var opened: [(String, Bool)] = []
    private(set) var performed: [(FlashAction, ResultRow?)] = []
    private(set) var activationErrors: [String] = []

    func sessionDidReload(_ session: SearchSession) { reloads += 1 }
    func session(_ session: SearchSession, didMoveSelectionTo row: Int, title: String?) { moves.append((row, title)) }
    func session(_ session: SearchSession, willOpenAppAt path: String, stableID: String) { willOpen.append(path) }
    func session(_ session: SearchSession, didOpenAppAt path: String, error: (any Error)?) {
        opened.append((path, error != nil))
    }
    func session(_ session: SearchSession, perform action: FlashAction, row: ResultRow?) {
        performed.append((action, row))
    }
    func session(_ session: SearchSession, didFailActivation message: String) {
        activationErrors.append(message)
    }
}

/// Shared mutable reference box for closures in tests.
final class Box<T> {
    var value: T
    init(_ value: T) { self.value = value }
}

/// Shared `SearchSession` test fixture wired to `FakeCore`, `FakePerformer`, `ManualScheduler`
/// and `SessionRecorder`.
@MainActor
final class SessionFixture {
    let core = FakeCore()
    let performer = FakePerformer()
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let delegate = SessionRecorder()
    var recorder: SessionRecorder { delegate }
    let session: SearchSession

    init() {
        session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        session.delegate = delegate
    }

    func type(_ text: String) {
        session.textChanged(text)
    }
}

/// Holds the session the real core's events go to.
@MainActor
final class SessionBox {
    weak var session: SearchSession?
    var staleEvents = 0
}

/// The apps of `tests/scenarios/fixtures/apps-small.json`, the shared fixture.
func appsSmall() throws -> [AppRecord] {
    let url = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appending(path: "tests/scenarios/fixtures/apps-small.json")
    let data = try Data(contentsOf: url)
    let list = try #require(try JSONSerialization.jsonObject(with: data) as? [[String: Any]])
    return list.compactMap { item in
        guard let id = item["stable_id"] as? String, let name = item["name"] as? String,
            let launch = item["launch"] as? String
        else { return nil }
        return AppRecord(
            stableID: id, name: name, altNames: item["alt_names"] as? [String] ?? [], launch: launch, iconKey: id,
            revealPath: item["reveal_path"] as? String ?? "")
    }
}

/// A real core in a scratch folder whose result blocks go to `box.session`.
@MainActor
func realCore(_ scratch: Scratch, box: SessionBox, fallbacks: Bool = false) throws -> Core {
    try Core(dataDirectory: scratch.url.appending(path: "data"), decimalSeparator: .dot, fallbacks: fallbacks) {
        event in
        switch event {
        case .results(let block):
            box.session?.deliver(CoreRowBlock(block))
        case .resultsStale:
            box.staleEvents += 1
            box.session?.resultsStale(visible: true)
        default:
            break
        }
    }
}

/// Default upper bound for `startAndSettle`; long enough for parallel main-actor tests while
/// keeping a broken start from hanging the suite.
let defaultSettleBound: Duration = .seconds(120)
/// Turn cadence for `eventually`: 5 ms per turn (200 turns per second on an idle machine).
private let eventuallyPollInterval: Duration = .milliseconds(5)
private let eventuallyTurnsPerSecond = 200

/// Starts `delegate` and returns once its `onSettled` has fired. It waits for the event itself,
/// not a clock: the logic suite runs its tests side by side on the main actor, so a settle can
/// come seconds late without anything being wrong. The long bound only keeps a broken start from
/// hanging the suite. False when the bound ran out.
@MainActor
func startAndSettle(_ delegate: AppDelegate, bound: Duration = defaultSettleBound) async -> Bool {
    final class Once {
        var continuation: CheckedContinuation<Bool, Never>?
        func finish(_ settled: Bool) {
            continuation?.resume(returning: settled)
            continuation = nil
        }
    }
    let once = Once()
    let earlier = delegate.onSettled
    return await withCheckedContinuation { continuation in
        once.continuation = continuation
        delegate.onSettled = {
            earlier?()
            once.finish(true)
        }
        Task { @MainActor in
            try? await Task.sleep(for: bound)
            once.finish(false)
        }
        delegate.start()
    }
}

/// Waits on the main actor, letting the core's hops run, until `check` holds: about `seconds` on an
/// idle machine. The bound counts turns, not the clock (one 5 ms sleep per turn): the suite runs
/// side by side on the main actor, so a turn can come late, and every hop the check waits for
/// still gets the same number of turns to land in.
@MainActor
func eventually(_ seconds: Double = 5, _ check: @MainActor () -> Bool) async -> Bool {
    let turns = Int(seconds * Double(eventuallyTurnsPerSecond))
    for _ in 0..<turns {
        if check() { return true }
        try? await Task.sleep(for: eventuallyPollInterval)
    }
    return check()
}
