import CFlash
import Foundation

@testable import FlashCore

/// The state names the scenarios use for `plugin_list`.
private let pluginStateNames: [PluginState: String] = [
    .ready: "ready", .off: "off", .crashed: "crashed", .changed: "changed", .invalid: "invalid",
    .noNode: "no_node", .oldNode: "old_node", .needsNewerFlash: "needs_newer_flash",
    .noBuildForOS: "no_build_for_os", .duplicate: "duplicate", .loading: "loading",
    .preparing: "preparing", .noBox: "no_box", .needsSetup: "needs_setup", .otherOS: "other_os",
]

// The installed-plugin ops. No scenario starts a plugin process, so they run without Node.
extension ScenarioPlayer {
    func pluginOp(_ step: [String: Any], _ l: Int, rep: Int?) throws {
        let c = try core(l)
        switch step["op"] as? String ?? "" {
        case "plugin_install":
            guard let name = step["fixture"] as? String else { throw fail("plugin_install needs fixture") }
            let folder = Scenarios.directory.appending(path: "plugins").appending(path: name)
            try checkStatus(step, call { try c.installPlugin(folder: folder) })
        case "plugin_install_box":
            guard let name = step["fixture"] as? String else { throw fail("plugin_install_box needs fixture") }
            let folder = Scenarios.directory.appending(path: "plugins").appending(path: name)
            try checkStatus(step, call { try c.installBoxPlugin(folder: folder) })
        case "scripts_install":
            guard let name = step["fixture"] as? String else { throw fail("scripts_install needs fixture") }
            let folder = Scenarios.directory.appending(path: "scripts").appending(path: name)
            try checkStatus(step, call { try c.installScripts(folder: folder) })
        case "plugin_remove":
            let id = try str(step["key"], rep: rep)
            try checkStatus(step, call { try c.removePlugin(id) })
        case "plugin_set_enabled":
            let id = try str(step["key"], rep: rep)
            try checkStatus(step, try setPluginEnabled(c, id, try str(step["value"], rep: rep)))
        default:
            var list: [InstalledPlugin] = []
            try checkStatus(step, call { list = try c.plugins() })
            guard let want = (step["expect"] as? [String: Any])?["plugins"] as? [[Any]] else { return }
            let got = list.map { p in
                [p.id, pluginStateNames[p.state] ?? "unknown"] + (p.isRunning ? ["running"] : [])
                    + (p.isScripts ? ["scripts"] : []) + (p.isBox ? ["box"] : [])
                    + (p.isGit ? ["git"] : [])
            }
            let wanted = want.map { row in
                [row[0] as? String ?? "", row[1] as? String ?? ""] + (row[2] as? [String] ?? [])
            }
            try eq("plugins", got, wanted)
        }
    }

    /// 0 and 1 go through the wrapper; any other number only the raw export can carry.
    private func setPluginEnabled(_ c: Core, _ id: String, _ value: String) throws -> String {
        switch value {
        case "0": return call { try c.setPluginEnabled(id, false) }
        case "1": return call { try c.setPluginEnabled(id, true) }
        default:
            guard let enabled = UInt32(value) else { throw fail("plugin_set_enabled value is a number") }
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let s = Array(id.utf8).withUnsafeBufferPointer {
                flash_plugin_set_enabled(c.handle, $0.baseAddress, $0.count, enabled, &err)
            }
            errDone("flash_plugin_set_enabled", s, err)
            return statusName(s)
        }
    }
}
