import Foundation

/// HTTP response returned by `UpdateTransport` for GitHub Releases metadata queries.
public struct UpdateHTTPResponse: Equatable, Sendable {
    public let statusCode: Int
    public let etag: String?
    public let data: Data

    public init(statusCode: Int, etag: String?, data: Data) {
        self.statusCode = statusCode
        self.etag = etag
        self.data = data
    }
}

/// Network seam for `UpdateService`, faked in offline logic tests.
public protocol UpdateTransport: Sendable {
    func get(url: URL, etag: String?, userAgent: String) async throws -> UpdateHTTPResponse
    func download(url: URL, to destination: URL, userAgent: String) async throws
}

/// Live `URLSession` transport (ephemeral, zero cookies/cache, strict HTTPS + GitHub host guard).
public struct URLSessionUpdateTransport: UpdateTransport {
    private let session: URLSession

    public init() {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 300
        config.waitsForConnectivity = false
        self.session = URLSession(configuration: config)
    }

    public func get(url: URL, etag: String?, userAgent: String) async throws -> UpdateHTTPResponse {
        guard UpdateURLGuard.isAllowed(url) else {
            throw URLError(.unsupportedURL)
        }
        var request = URLRequest(url: url)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        if let etag, !etag.isEmpty {
            request.setValue(etag, forHTTPHeaderField: "If-None-Match")
        }
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw URLError(.badServerResponse)
        }
        return UpdateHTTPResponse(
            statusCode: http.statusCode,
            etag: http.value(forHTTPHeaderField: "ETag"),
            data: data)
    }

    public func download(url: URL, to destination: URL, userAgent: String) async throws {
        guard UpdateURLGuard.isAllowed(url) else {
            throw URLError(.unsupportedURL)
        }
        var request = URLRequest(url: url)
        request.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        let (tempURL, response) = try await session.download(for: request)
        guard let http = response as? HTTPURLResponse, (200...299).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        if FileManager.default.fileExists(atPath: destination.path(percentEncoded: false)) {
            try FileManager.default.removeItem(at: destination)
        }
        try FileManager.default.moveItem(at: tempURL, to: destination)
    }
}

/// Channel-aware, zero-dependency native auto-updater.
/// - Polls GitHub Releases every 6 hours with `If-None-Match` (ETag) so unchanged checks cost 0 bytes.
/// - Verifies SHA-256, `codesign --verify --deep --strict`, Team ID, Bundle ID, `FlashReleaseChannel`, and Gatekeeper.
/// - Surfaces a quiet `"Update Available"` row at the top of the empty Home list and `"Install Update & Restart"` in Menu Bar; never interrupts.
/// - Replaces the bundle atomically on explicit user confirmation and cleanly relaunches.
@MainActor
public final class UpdateService {
    public static let pollInterval: Duration = .seconds(21_600)
    public static let pollTolerance: Duration = .seconds(600)
    public static let initialDelay: Duration = .seconds(15)

    public static let etagStorePrefix = "updater.etag."
    public static let installedDigestStorePrefix = "updater.digest."

    /// Channel embedded in the currently installed app bundle (`Info.plist` `FlashReleaseChannel`).
    public let installedChannel: AppReleaseChannel
    /// User-selected update track (`Stable` or `Nightly`), persisted in `store`.
    public private(set) var selectedTrack: AppReleaseChannel
    /// Active feed channel currently followed by the updater.
    public var channel: AppReleaseChannel { selectedTrack }
    /// True when the selected update track differs from the installed build's channel.
    public var isChannelSwitch: Bool { selectedTrack != installedChannel }

    public let currentVersion: String
    public let currentCommit: String?
    public let expectedTeamID: String
    public private(set) var state: UpdateState = .idle {
        didSet {
            if state != oldValue {
                onStateChange?(state)
            }
        }
    }

    public var onStateChange: (@MainActor (UpdateState) -> Void)?
    public var onTrackChange: (@MainActor (AppReleaseChannel) -> Void)?
    public var onManualCheckFinished: (@MainActor (UpdateState) -> Void)?
    public var onBeforeInstall: (@MainActor (ReadyUpdate) -> BeforeInstallResult)?
    public var onRelaunch: (@MainActor (URL) -> Void)?

    private let store: KeyValueStore
    private let transport: any UpdateTransport
    private let verifier: any UpdateVerifying
    private let installer: any UpdateInstalling
    private let timers: RepeatingTimers
    private let bundleURL: URL

    private var pollWork: (any ScheduledWork)?
    private var activeTask: Task<Void, Never>?
    private var trackGeneration: UInt64 = 0

    public init(
        channel: AppReleaseChannel = .current,
        selectedTrack: AppReleaseChannel? = nil,
        currentVersion: String = AppReleaseChannel.appVersion(),
        currentCommit: String? = AppReleaseChannel.buildCommit(),
        expectedTeamID: String = AppReleaseChannel.expectedTeamID,
        bundleURL: URL = Bundle.main.bundleURL,
        store: KeyValueStore,
        timers: RepeatingTimers,
        transport: any UpdateTransport = URLSessionUpdateTransport(),
        verifier: any UpdateVerifying = SystemUpdateVerifier(),
        installer: any UpdateInstalling = SystemUpdateInstaller()
    ) {
        self.installedChannel = channel
        self.selectedTrack = selectedTrack ?? AppReleaseChannel.selectedTrack(store: store, installed: channel)
        self.currentVersion = currentVersion
        self.currentCommit = currentCommit
        self.expectedTeamID = expectedTeamID
        self.bundleURL = bundleURL
        self.store = store
        self.timers = timers
        self.transport = transport
        self.verifier = verifier
        self.installer = installer
    }

    public var isScheduled: Bool { pollWork != nil }

    private func etagKey(for track: AppReleaseChannel) -> String { Self.etagStorePrefix + track.rawValue }
    private func digestKey(for track: AppReleaseChannel) -> String { Self.installedDigestStorePrefix + track.rawValue }
    private func userAgent(for track: AppReleaseChannel) -> String { "Flash/\(currentVersion) (\(track.rawValue))" }

    /// Persists the chosen update track and optionally starts an immediate check against the new track.
    public func setSelectedTrack(
        _ track: AppReleaseChannel,
        triggerCheck: Bool = true,
        reportManualCompletion: Bool = false
    ) {
        AppReleaseChannel.setSelectedTrack(track, store: store)
        guard selectedTrack != track else { return }
        selectedTrack = track
        trackGeneration &+= 1
        activeTask?.cancel()
        activeTask = nil
        if case .ready(let existing) = state {
            try? FileManager.default.removeItem(at: existing.workingDirURL)
            state = .idle
        } else if state != .installing {
            state = .idle
        }
        onTrackChange?(track)
        if triggerCheck, state != .installing {
            checkNow(userInitiated: true, reportManualCompletion: reportManualCompletion)
        }
    }

    /// Starts the 6-hour background polling loop and schedules a quiet post-launch check.
    public func start() {
        guard pollWork == nil else { return }
        pollWork = timers.start(interval: Self.pollInterval, tolerance: Self.pollTolerance) { [weak self] in
            self?.checkNow(userInitiated: false)
        }
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: Self.initialDelay)
            guard let self, self.pollWork != nil else { return }
            self.checkNow(userInitiated: false)
        }
    }

    public func stop() {
        pollWork?.cancel()
        pollWork = nil
        activeTask?.cancel()
        activeTask = nil
    }

    /// Triggers an update check immediately (manual clicks bypass stored ETag so user sees fresh feedback).
    public func checkNow(userInitiated: Bool, reportManualCompletion: Bool = true) {
        if case .downloading = state { return }
        if case .installing = state { return }
        if case .ready(let existing) = state, existing.channel == selectedTrack {
            if userInitiated, reportManualCompletion {
                onManualCheckFinished?(state)
            }
            return
        }
        activeTask?.cancel()
        activeTask = Task { @MainActor [weak self] in
            await self?.performCheck(userInitiated: userInitiated, reportManualCompletion: reportManualCompletion)
        }
    }

    /// Runs one check+verify cycle directly (exposed for deterministic async unit tests).
    public func performCheck(userInitiated: Bool, reportManualCompletion: Bool = true) async {
        let targetTrack = selectedTrack
        let generation = trackGeneration
        let switchingTrack = targetTrack != installedChannel
        var cancelled = false
        defer {
            if userInitiated, reportManualCompletion, !cancelled, trackGeneration == generation {
                switch state {
                case .ready, .upToDate, .failed:
                    onManualCheckFinished?(state)
                case .idle, .checking, .downloading, .installing:
                    break
                }
            }
        }
        if userInitiated {
            state = .checking
        }
        let trackETagKey = etagKey(for: targetTrack)
        let storedETag = (userInitiated || switchingTrack) ? nil : store.string(forKey: trackETagKey)
        do {
            let response = try await transport.get(
                url: targetTrack.releaseEndpoint, etag: storedETag, userAgent: userAgent(for: targetTrack))
            guard !Task.isCancelled, trackGeneration == generation else {
                cancelled = true
                return
            }
            if response.statusCode == 304 {
                if userInitiated { state = .upToDate }
                return
            }
            guard (200...299).contains(response.statusCode) else {
                if userInitiated { state = .failed("Release server returned HTTP \(response.statusCode).") }
                return
            }
            let release: GitHubReleasePayload?
            switch targetTrack {
            case .stable:
                release = try JSONDecoder().decode(GitHubReleasePayload.self, from: response.data)
            case .nightly:
                let releases = try JSONDecoder().decode([GitHubReleasePayload].self, from: response.data)
                release = Self.selectNightlyRelease(from: releases)
            }
            if let etag = response.etag, !etag.isEmpty {
                store.set(etag, forKey: trackETagKey)
            }
            guard let release else {
                if userInitiated { state = .upToDate }
                return
            }
            try await handleRelease(
                release,
                targetTrack: targetTrack,
                isChannelSwitch: switchingTrack,
                generation: generation,
                userInitiated: userInitiated)
        } catch is CancellationError {
            cancelled = true
            return
        } catch {
            guard trackGeneration == generation else {
                cancelled = true
                return
            }
            if userInitiated {
                state = .failed("Could not check for updates.")
            }
        }
    }

    /// Atomically replaces the running `.app` with the staged verified update and triggers relaunch.
    public func installReadyUpdate() {
        guard let ready = state.readyUpdate else { return }
        if let onBeforeInstall {
            switch onBeforeInstall(ready) {
            case .proceed:
                break
            case .cancelled:
                return
            case .failed(let message):
                state = .failed(message)
                return
            }
        }
        state = .installing
        let currentURL = bundleURL
        let stagedURL = ready.stagedAppURL
        let workDir = ready.workingDirURL
        let digest = ready.sha256
        let readyDigestKey = digestKey(for: ready.channel)
        let installer = self.installer

        Task { @MainActor [weak self] in
            do {
                try await Task.detached(priority: .userInitiated) {
                    try installer.replaceBundle(currentBundleURL: currentURL, with: stagedURL)
                }.value
                try? FileManager.default.removeItem(at: workDir)
                self?.store.set(digest, forKey: readyDigestKey)
                self?.onRelaunch?(currentURL)
            } catch let verifyError as UpdateVerificationError {
                self?.state = .failed(verifyError.userMessage)
            } catch {
                self?.state = .failed("Could not install update.")
            }
        }
    }

    /// Selects the newest eligible nightly pre-release carrying macOS installer assets.
    /// Prefers the highest dated SemVer pre-release (e.g. `v0.3.3-nightly.20261215.42`) and
    /// falls back to a legacy `nightly` tag release when no SemVer pre-releases exist.
    static func selectNightlyRelease(from releases: [GitHubReleasePayload]) -> GitHubReleasePayload? {
        let eligible = releases.filter { release in
            guard !release.isDraft, release.prerelease || release.tagName == "nightly" else {
                return false
            }
            return release.assets.contains(where: { $0.name.hasSuffix("-macos-arm64.dmg") })
                && release.assets.contains(where: { $0.name == "SHA256SUMS.txt" })
        }
        var bestSemVer: (release: GitHubReleasePayload, version: ReleaseVersion)?
        for candidate in eligible {
            guard let parsed = ReleaseVersion(parsing: candidate.tagName), parsed.isPrerelease else {
                continue
            }
            if let current = bestSemVer {
                if parsed > current.version {
                    bestSemVer = (candidate, parsed)
                }
            } else {
                bestSemVer = (candidate, parsed)
            }
        }
        if let bestSemVer {
            return bestSemVer.release
        }
        return eligible.first(where: { $0.tagName == "nightly" }) ?? eligible.first
    }

    private func handleRelease(
        _ release: GitHubReleasePayload,
        targetTrack: AppReleaseChannel,
        isChannelSwitch: Bool,
        generation: UInt64,
        userInitiated: Bool
    ) async throws {
        guard !release.isDraft else {
            if userInitiated { state = .upToDate }
            return
        }
        // Strict channel gate before touching assets. On same-track checks only strictly newer
        // versions are offered; when switching tracks the target track's latest build is always
        // offered (even when moving Nightly -> Stable to a lower SemVer).
        let targetVersion: String
        switch targetTrack {
        case .stable:
            guard !release.prerelease, let remoteVer = SemVer(parsing: release.tagName) else {
                if userInitiated { state = .upToDate }
                return
            }
            if !isChannelSwitch {
                guard let localVer = SemVer(parsing: currentVersion), remoteVer > localVer else {
                    if userInitiated { state = .upToDate }
                    return
                }
            }
            targetVersion = remoteVer.text
        case .nightly:
            guard release.tagName == "nightly" || release.prerelease else {
                if userInitiated { state = .upToDate }
                return
            }
            if let remoteVer = ReleaseVersion(parsing: release.tagName) {
                if !isChannelSwitch, let localVer = ReleaseVersion(parsing: currentVersion), remoteVer <= localVer {
                    if userInitiated { state = .upToDate }
                    return
                }
                targetVersion = remoteVer.text
            } else {
                targetVersion = release.tagName
            }
        }

        guard let dmgAsset = release.assets.first(where: { $0.name.hasSuffix("-macos-arm64.dmg") }),
            let sumsAsset = release.assets.first(where: { $0.name == "SHA256SUMS.txt" }),
            UpdateURLGuard.isAllowed(dmgAsset.browserDownloadURL),
            UpdateURLGuard.isAllowed(sumsAsset.browserDownloadURL)
        else {
            if userInitiated { state = .upToDate }
            return
        }

        let ua = userAgent(for: targetTrack)
        let sumsResponse = try await transport.get(
            url: sumsAsset.browserDownloadURL, etag: nil, userAgent: ua)
        guard !Task.isCancelled, trackGeneration == generation else { return }
        guard (200...299).contains(sumsResponse.statusCode) else {
            if userInitiated { state = .failed("Could not download release checksums.") }
            return
        }
        let sums = ChecksumsParser.parse(String(decoding: sumsResponse.data, as: UTF8.self))
        guard let expectedHash = sums[dmgAsset.name] else {
            if userInitiated { state = .failed("Missing checksum for macOS installer.") }
            return
        }

        // For same-track legacy nightly (where CFBundleShortVersionString stays constant), skip
        // when already on this SHA-256 or when the target commit matches the embedded build commit.
        if !isChannelSwitch, targetTrack == .nightly {
            if store.string(forKey: digestKey(for: targetTrack)) == expectedHash {
                if userInitiated { state = .upToDate }
                return
            }
            if let localCommit = currentCommit,
                let remoteCommit = release.targetCommitish?.prefix(7),
                remoteCommit.count == 7,
                String(remoteCommit).caseInsensitiveCompare(localCommit) == .orderedSame
            {
                if userInitiated { state = .upToDate }
                return
            }
        }

        if let existing = state.readyUpdate, existing.sha256 == expectedHash, existing.channel == targetTrack {
            return
        }

        state = .downloading(version: targetVersion)

        let workDir = FileManager.default.temporaryDirectory
            .appending(path: "flash-update-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
        let dmgFile = workDir.appending(path: dmgAsset.name)

        do {
            try await transport.download(url: dmgAsset.browserDownloadURL, to: dmgFile, userAgent: ua)
            guard !Task.isCancelled, trackGeneration == generation else {
                try? FileManager.default.removeItem(at: workDir)
                return
            }
            let verifier = self.verifier
            let expectedTeamID = self.expectedTeamID
            let stagedApp = try await Task.detached(priority: .utility) {
                try verifier.verifyAndStage(
                    dmgURL: dmgFile,
                    expectedSHA256: expectedHash,
                    expectedChannel: targetTrack,
                    expectedTeamID: expectedTeamID,
                    workingDir: workDir)
            }.value
            guard !Task.isCancelled, trackGeneration == generation else {
                try? FileManager.default.removeItem(at: workDir)
                return
            }
            // Remove downloaded DMG once the verified `.app` is staged cleanly.
            try? FileManager.default.removeItem(at: dmgFile)
            let notes = (release.body ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let plistURL = stagedApp.appending(path: "Contents/Info.plist")
            let stagedDict = (try? Data(contentsOf: plistURL)).flatMap {
                try? PropertyListSerialization.propertyList(from: $0, format: nil) as? [String: Any]
            }
            let targetSchema =
                stagedDict.flatMap(AppReleaseChannel.schemaVersion(inInfoPlist:))
                ?? AppReleaseChannel.fallbackSchemaVersion(for: targetVersion)
            state = .ready(
                ReadyUpdate(
                    version: targetVersion,
                    tag: release.tagName,
                    channel: targetTrack,
                    sha256: expectedHash,
                    releaseNotes: notes,
                    stagedAppURL: stagedApp,
                    workingDirURL: workDir,
                    isChannelSwitch: isChannelSwitch,
                    targetSchemaVersion: targetSchema))
        } catch let verifyError as UpdateVerificationError {
            try? FileManager.default.removeItem(at: workDir)
            guard trackGeneration == generation else { return }
            if userInitiated { state = .failed(verifyError.userMessage) } else { state = .idle }
        } catch {
            try? FileManager.default.removeItem(at: workDir)
            guard trackGeneration == generation else { return }
            if userInitiated { state = .failed("Update download failed.") } else { state = .idle }
        }
    }
}
