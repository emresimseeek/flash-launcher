import FlashCore
import Foundation

@testable import FlashKit

/// Recorded plugin calls on `FakeCore`, kept in its own mutex.
struct PluginCalls {
    var searches: [(plugin: String, text: String)] = []
    var installed: [InstalledPlugin] = []
    var installs: [(folder: URL, onMainThread: Bool)] = []
    var scriptInstalls: [(folder: URL, onMainThread: Bool)] = []
    var installError: FlashError?
    var removes: [String] = []
    var toggled: [(id: String, enabled: Bool)] = []
}

extension FakeCore {
    func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64 {
        pluginCalls.withLock { $0.searches.append((plugin, text)) }
        return state.withLock { state in
            state.nextQueryNo += 1
            return state.nextQueryNo
        }
    }

    func plugins() throws(FlashError) -> [InstalledPlugin] {
        pluginCalls.withLock { $0.installed }
    }

    func installPlugin(folder: URL) throws(FlashError) {
        let onMain = Thread.isMainThread
        let error = pluginCalls.withLock { calls -> FlashError? in
            calls.installs.append((folder, onMain))
            return calls.installError
        }
        if let error { throw error }
    }

    func installBoxPlugin(folder: URL) throws(FlashError) {
        try installPlugin(folder: folder)
    }

    func installScripts(folder: URL) throws(FlashError) {
        let onMain = Thread.isMainThread
        let error = pluginCalls.withLock { calls -> FlashError? in
            calls.scriptInstalls.append((folder, onMain))
            return calls.installError
        }
        if let error { throw error }
    }

    func removePlugin(_ id: String) throws(FlashError) {
        pluginCalls.withLock { $0.removes.append(id) }
    }

    func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError) {
        pluginCalls.withLock { $0.toggled.append((id, isEnabled)) }
    }
}
