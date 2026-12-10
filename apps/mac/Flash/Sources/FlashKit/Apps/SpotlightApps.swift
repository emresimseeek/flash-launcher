import Foundation

/// The one Spotlight query the app runs, behind a seam so tests drive gathering and
/// the timeout.
@MainActor
public protocol ApplicationQuery: AnyObject {
    /// Starts gathering; `finished` gets the hit paths once gathering ends.
    func start(finished: @escaping @MainActor ([String]) -> Void) -> Bool
    func stop()
}

/// `NSMetadataQuery` for application bundles on every local volume and the home folder.
@MainActor
public final class MetadataApplicationQuery: ApplicationQuery {
    private let query = NSMetadataQuery()
    private var observer: NSObjectProtocol?

    public init() {}

    public func start(finished: @escaping @MainActor ([String]) -> Void) -> Bool {
        query.predicate = NSPredicate(fromMetadataQueryString: "kMDItemContentType == 'com.apple.application-bundle'")
        query.searchScopes = [NSMetadataQueryLocalComputerScope]
        observer = NotificationCenter.default.addObserver(
            forName: .NSMetadataQueryDidFinishGathering, object: query, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                // Stopped first, so no live updates follow: the root watchers and the wake rescan keep
                // the list current after this one gathering.
                self.query.stop()
                var paths: [String] = []
                for index in 0..<self.query.resultCount {
                    if let item = self.query.result(at: index) as? NSMetadataItem,
                        let path = item.value(forAttribute: NSMetadataItemPathKey) as? String
                    {
                        paths.append(path)
                    }
                }
                self.removeObserver()
                finished(paths)
            }
        }
        // "must be called from the receiver's operationQueue or on the main thread"
        return query.start()
    }

    public func stop() {
        query.stop()
        removeObserver()
    }

    private func removeObserver() {
        if let observer {
            NotificationCenter.default.removeObserver(observer)
        }
        observer = nil
    }
}

/// Runs the start-up Spotlight query once, with a 30 s limit, and hands the hits to the catalog,
/// which filters them by path before reading anything.
@MainActor
public final class SpotlightApps {
    private let query: ApplicationQuery
    private let scheduler: Scheduler
    private let log: LogSink
    private var timeout: (any ScheduledWork)?
    public private(set) var isRunning = false
    public static let limit: Duration = .seconds(30)

    public init(query: ApplicationQuery, scheduler: Scheduler, log: LogSink) {
        self.query = query
        self.scheduler = scheduler
        self.log = log
    }

    /// `done` gets the hits, or nil after a failed start or the timeout.
    public func run(done: @escaping @MainActor ([String]?) -> Void) {
        isRunning = true
        // Armed before the start: a query may finish inside `start`, and its finish must cancel this.
        timeout = scheduler.schedule(after: Self.limit) { [weak self] in
            guard let self, self.isRunning else { return }
            self.query.stop()
            self.finish()
            self.log.write(
                .error,
                "spotlight: the application query did not finish within \(Self.limit.components.seconds) s; stopped")
            done(nil)
        }
        let started = query.start { [weak self] paths in
            guard let self, self.isRunning else { return }
            self.finish()
            done(paths)
        }
        guard started else {
            finish()
            log.write(.error, "spotlight: the application query did not start")
            done(nil)
            return
        }
    }

    public func stop() {
        guard isRunning else { return }
        query.stop()
        finish()
    }

    private func finish() {
        isRunning = false
        timeout?.cancel()
        timeout = nil
    }
}
