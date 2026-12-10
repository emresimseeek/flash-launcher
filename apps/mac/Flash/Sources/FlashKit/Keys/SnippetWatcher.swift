import Foundation

/// What the menu, the Snippets page and the timing log say about expansion.
public enum SnippetStatus: Equatable, Sendable {
    case expanding
    case off
    case noSnippets
    case needsPermission
    case securePaused
    case watchersOff

    /// The timing-mode code; nil where the menu shows no status line.
    public var code: String {
        switch self {
        case .expanding, .noSnippets: return "none"
        case .off: return "expand_off"
        case .needsPermission: return "needs_permission"
        case .securePaused: return "secure_paused"
        case .watchersOff: return "watchers_off"
        }
    }
}

/// Decides when the key observer exists. It runs only while expansion is switched on, both
/// permission checks pass, at least one snippet can expand, System Settings is not in front, the
/// watchers are on and the session is active; otherwise there is no thread, no tap and no cost per
/// key. System Settings counts because that is where a grant is revoked, and a revoke while a tap
/// is active can hang input.
@MainActor
public final class SnippetWatcher {
    public static let systemSettingsID = "com.apple.systempreferences"

    private let lane: KeyLane
    private let access: PostEventAccess
    private let makeObserver: @MainActor () -> KeyObserver
    private let makePipeline: @MainActor () -> KeyPipeline
    private let log: LogSink

    public var isExpandOn = true
    public var hasExpandable = false
    public var isSystemSettingsFrontmost = false
    public var areWatchersOn = true
    public var isSessionActive = true

    public private(set) var observer: KeyObserver?
    private var pipeline: KeyPipeline?
    public private(set) var status: SnippetStatus = .noSnippets
    /// The last failure to start, for the error line and the timing log.
    public private(set) var startFailure: KeyObserverError?
    public var onStatus: (@MainActor (SnippetStatus) -> Void)?
    public var onStarted: (@MainActor (KeyObserver) -> Void)?
    private var reenabled = 0
    private var reenableLogThrottle = CountLogThrottle()

    public init(
        lane: KeyLane, access: PostEventAccess, makeObserver: @escaping @MainActor () -> KeyObserver,
        makePipeline: @escaping @MainActor () -> KeyPipeline, log: LogSink
    ) {
        self.lane = lane
        self.access = access
        self.makeObserver = makeObserver
        self.makePipeline = makePipeline
        self.log = log
    }

    /// Whether every condition for the observer holds, given the checks read now.
    public var shouldRun: Bool {
        isExpandOn && access.canListen && access.canPost && hasExpandable && !isSystemSettingsFrontmost
            && areWatchersOn && isSessionActive && startFailure == nil
    }

    /// Reads both checks into the lane (the injector reads them there) and starts or stops the
    /// observer to match.
    public func evaluate() {
        let canListen = access.canListen
        let canPost = access.canPost
        lane.canListenNow.store(canListen, ordering: .relaxed)
        lane.canPostNow.store(canPost, ordering: .relaxed)
        if !canListen || !canPost {
            // A grant that came back clears an old failure; the tap may now get its keys.
            startFailure = nil
        }
        if shouldRun {
            start()
        } else {
            stop()
        }
        updateStatus()
    }

    /// A grant was given again or a new snippet saved: an old start failure may be gone.
    public func retry() {
        startFailure = nil
        evaluate()
    }

    private func start() {
        guard observer == nil else { return }
        let observer = makeObserver()
        let pipeline = makePipeline()
        do {
            try observer.start(onEvent: { pipeline.handle($0) }, onStop: { pipeline.teardown() })
            self.observer = observer
            self.pipeline = pipeline
            onStarted?(observer)
        } catch {
            startFailure = error
            switch error {
            case .tapNotCreated:
                log.write(.error, "keys: the event tap was not created")
            case .noKeyAccess(let mask):
                log.write(.error, "keys: the event tap has no key access (mask 0x\(String(mask, radix: 16)))")
            }
        }
    }

    public func stop() {
        guard let observer else { return }
        observer.stop()
        self.observer = nil
        pipeline = nil
    }

    /// The key thread saw the tap disabled. Every re-enable checks the listen grant first.
    public func tapDisabled(byTimeout: Bool) {
        guard observer != nil else { return }
        guard access.canListen else {
            evaluate()
            return
        }
        observer?.reenable()
        lane.bumpOther()
        reenabled += 1
        lane.tapReenabled.wrappingAdd(1, ordering: .relaxed)
        if reenableLogThrottle.shouldLog(at: uptimeNanoseconds()) {
            log.write(
                .info, "keys: the tap was re-enabled \(reenabled) times (\(byTimeout ? "timeout" : "user input"))")
            reenabled = 0
        }
    }

    private func updateStatus() {
        let next: SnippetStatus
        if !areWatchersOn {
            next = .watchersOff
        } else if !isExpandOn {
            next = .off
        } else if !hasExpandable {
            next = .noSnippets
        } else if !access.canListen || !access.canPost || startFailure != nil {
            next = .needsPermission
        } else if lane.isSecureInputOn.load(ordering: .relaxed) {
            next = .securePaused
        } else {
            next = .expanding
        }
        guard next != status else { return }
        status = next
        onStatus?(next)
    }

    /// Secure input changed: only the status follows; the tap stays.
    public func refreshStatus() { updateStatus() }
}
