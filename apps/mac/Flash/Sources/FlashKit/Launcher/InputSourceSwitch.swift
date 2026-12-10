// The TIS constants are imported as mutable globals, which strict concurrency refuses to read. The
// framework writes them once and never changes them, so this file reads them without the check.
@preconcurrency import Carbon.HIToolbox
import Foundation

/// One enabled, select-capable keyboard input source on this Mac.
public struct KeyboardInputSource: Equatable, Identifiable, Sendable {
    public let id: String
    public let localizedName: String

    public init(id: String, localizedName: String) {
        self.id = id
        self.localizedName = localizedName
    }
}

/// Crash-recovery record written before switching the system-wide keyboard input source.
public struct InputSourceCrashState: Codable, Equatable, Sendable {
    public var previousID: String
    public var switchedID: String

    public init(previousID: String, switchedID: String) {
        self.previousID = previousID
        self.switchedID = switchedID
    }
}

/// Persistence seam for input-source crash recovery (`<cache>/input-source.json`).
public protocol InputSourceCrashStore: Sendable {
    func read() -> InputSourceCrashState?
    func write(_ state: InputSourceCrashState)
    func remove()
}

/// File-backed crash-recovery store whose writes and deletes run off the main thread on a serial
/// utility queue so show never blocks on disk I/O and hide's delete never races ahead of show's write.
public final class FileInputSourceCrashStore: InputSourceCrashStore, @unchecked Sendable {
    private let fileURL: URL
    private let queue = DispatchQueue(label: "flash.input-source-crash", qos: .utility)

    public init(cacheDirectory: URL) {
        self.fileURL = cacheDirectory.appending(path: "input-source.json")
    }

    public func read() -> InputSourceCrashState? {
        guard let data = try? Data(contentsOf: fileURL) else { return nil }
        return try? JSONDecoder().decode(InputSourceCrashState.self, from: data)
    }

    public func write(_ state: InputSourceCrashState) {
        let url = fileURL
        queue.async {
            guard let data = try? JSONEncoder().encode(state) else { return }
            try? FileManager.default.createDirectory(
                at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? data.write(to: url, options: .atomic)
        }
    }

    public func remove() {
        let url = fileURL
        queue.async {
            try? FileManager.default.removeItem(at: url)
        }
    }
}

/// Main-thread seam over Carbon HIToolbox TextInputSources (`TIS*` is not thread-safe).
@MainActor
public protocol InputSourceAPI: AnyObject {
    func currentSourceID() -> String?
    func enabledKeyboardSources() -> [KeyboardInputSource]
    /// Resolves and caches the enabled, select-capable source for `id`; empty clears the cache.
    @discardableResult
    func resolveTarget(id: String) -> Bool
    /// Selects the cached target source without querying TIS for the list again.
    func selectResolvedTarget() -> OSStatus
    /// Selects an enabled, select-capable source by id (used on restore and launch recovery).
    func selectSource(id: String) -> OSStatus
}

/// Live Carbon HIToolbox TextInputSources implementation.
@MainActor
public final class SystemInputSourceAPI: InputSourceAPI {
    private var cachedTarget: TISInputSource?

    public init() {}

    public func currentSourceID() -> String? {
        guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue() else { return nil }
        return Self.stringProperty(source, kTISPropertyInputSourceID)
    }

    public func enabledKeyboardSources() -> [KeyboardInputSource] {
        Self.listEnabledKeyboardSources()
    }

    /// Enabled, select-capable keyboard input sources on this Mac, for Settings > General > Launcher.
    public static func listEnabledKeyboardSources() -> [KeyboardInputSource] {
        let filter: [CFString: Any] = [
            kTISPropertyInputSourceCategory: kTISCategoryKeyboardInputSource as Any,
            kTISPropertyInputSourceIsEnabled: true,
        ]
        guard
            let list = TISCreateInputSourceList(filter as CFDictionary, false)?.takeRetainedValue() as? [TISInputSource]
        else {
            return []
        }
        var seen = Set<String>()
        var result: [KeyboardInputSource] = []
        for source in list {
            guard boolProperty(source, kTISPropertyInputSourceIsSelectCapable),
                let id = stringProperty(source, kTISPropertyInputSourceID),
                seen.insert(id).inserted
            else {
                continue
            }
            let name = stringProperty(source, kTISPropertyLocalizedName)
            let display = (name?.isEmpty == false ? name! : id)
            result.append(KeyboardInputSource(id: id, localizedName: display))
        }
        return result
    }

    @discardableResult
    public func resolveTarget(id: String) -> Bool {
        cachedTarget = nil
        guard !id.isEmpty else { return false }
        cachedTarget = Self.lookupSelectable(id: id)
        return cachedTarget != nil
    }

    public func selectResolvedTarget() -> OSStatus {
        guard let target = cachedTarget else { return OSStatus(paramErr) }
        return TISSelectInputSource(target)
    }

    public func selectSource(id: String) -> OSStatus {
        guard let source = Self.lookupSelectable(id: id) else { return OSStatus(paramErr) }
        return TISSelectInputSource(source)
    }

    private static func lookupSelectable(id: String) -> TISInputSource? {
        let filter: [CFString: Any] = [
            kTISPropertyInputSourceID: id as CFString,
            kTISPropertyInputSourceIsEnabled: true,
        ]
        // includeAllInstalled is false to avoid the memory cost of caching disabled sources.
        guard
            let list = TISCreateInputSourceList(filter as CFDictionary, false)?.takeRetainedValue() as? [TISInputSource]
        else {
            return nil
        }
        return list.first { boolProperty($0, kTISPropertyInputSourceIsSelectCapable) }
    }

    private static func stringProperty(_ source: TISInputSource, _ key: CFString) -> String? {
        guard let raw = TISGetInputSourceProperty(source, key) else { return nil }
        return Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() as String
    }

    private static func boolProperty(_ source: TISInputSource, _ key: CFString) -> Bool {
        guard let raw = TISGetInputSourceProperty(source, key) else { return false }
        return CFBooleanGetValue(Unmanaged<CFBoolean>.fromOpaque(raw).takeUnretainedValue())
    }
}

/// Switches the macOS keyboard input source while the launcher panel is shown and restores the
/// user's previous source on hide, quit, or relaunch after a crash.
@MainActor
public final class InputSourceSwitch: NSObject {
    private let api: InputSourceAPI
    private let crashStore: InputSourceCrashStore?
    private let log: LogSink
    private let center: DistributedNotificationCenter?
    private var targetID = ""
    private var isTargetResolved = false
    private var activeSwitch: (previousID: String, switchedID: String)?
    private var isObservingEnabledSources = false

    public init(
        api: InputSourceAPI,
        crashStore: InputSourceCrashStore?,
        log: LogSink,
        center: DistributedNotificationCenter? = .default()
    ) {
        self.api = api
        self.crashStore = crashStore
        self.log = log
        self.center = center
        super.init()
    }

    /// Restores a layout left switched by an earlier crashed Flash process.
    public func restoreFromCrashIfNeeded() {
        guard let state = crashStore?.read() else { return }
        if api.currentSourceID() == state.switchedID {
            let status = api.selectSource(id: state.previousID)
            if status != noErr {
                log.write(.warn, "input source crash restore failed: OSStatus \(status)")
            }
        }
        crashStore?.remove()
    }

    /// Updates the configured target id; resolves it once now and re-resolves when enabled sources change.
    public func setTarget(_ id: String) {
        targetID = id
        if id.isEmpty {
            isTargetResolved = false
            api.resolveTarget(id: "")
            stopObservingEnabledSources()
        } else {
            startObservingEnabledSources()
            isTargetResolved = api.resolveTarget(id: id)
        }
    }

    /// Switches to the configured target source if it differs from the current source.
    public func willShow() {
        guard !targetID.isEmpty, isTargetResolved else { return }
        guard let current = api.currentSourceID(), current != targetID else { return }
        crashStore?.write(InputSourceCrashState(previousID: current, switchedID: targetID))
        let status = api.selectResolvedTarget()
        if status == noErr {
            activeSwitch = (previousID: current, switchedID: targetID)
        } else {
            crashStore?.remove()
            log.write(.warn, "input source select failed: OSStatus \(status)")
        }
    }

    /// Restores the remembered source if the user did not switch away while the panel was open.
    public func willHide() {
        guard let active = activeSwitch else { return }
        activeSwitch = nil
        if api.currentSourceID() == active.switchedID {
            let status = api.selectSource(id: active.previousID)
            if status != noErr {
                log.write(.warn, "input source restore failed: OSStatus \(status)")
            }
        }
        crashStore?.remove()
    }

    /// Restores any active switch and removes the distributed notification observer on shutdown.
    public func stop() {
        willHide()
        stopObservingEnabledSources()
    }

    private func startObservingEnabledSources() {
        guard !isObservingEnabledSources, let center else { return }
        isObservingEnabledSources = true
        center.addObserver(
            self,
            selector: #selector(enabledSourcesChanged(_:)),
            name: Notification.Name(kTISNotifyEnabledKeyboardInputSourcesChanged as String),
            object: nil,
            suspensionBehavior: .deliverImmediately
        )
    }

    private func stopObservingEnabledSources() {
        guard isObservingEnabledSources else { return }
        isObservingEnabledSources = false
        center?.removeObserver(self)
    }

    @objc private func enabledSourcesChanged(_ notification: Notification) {
        MainActor.assumeIsolated {
            guard !targetID.isEmpty else { return }
            isTargetResolved = api.resolveTarget(id: targetID)
        }
    }
}
