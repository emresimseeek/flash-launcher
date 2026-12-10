import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

private let defaultFlushTimeoutMs = 5_000
private let msPerDay: Int64 = 86_400_000
private let defaultWaitSeconds: Double = 10

extension ScenarioPlayer {
    func run(_ step: [String: Any], rep: Int?) async throws {
        let l = try label(step)
        let e = step["expect"] as? [String: Any] ?? [:]
        let op = step["op"] as! String
        if try await runLifecycleOrDisk(op: op, step: step, expect: e, label: l, rep: rep) { return }
        if try runInputOrSettings(op: op, step: step, expect: e, label: l, rep: rep) { return }
        if try runListsOrShortcuts(op: op, step: step, expect: e, label: l, rep: rep) { return }
        if try await runClipsOrEvents(op: op, step: step, expect: e, label: l, rep: rep) { return }
        if try runSys(op, step, e, l) { return }
        throw fail("unknown op \(op)")
    }

    private func runLifecycleOrDisk(
        op: String, step: [String: Any], expect e: [String: Any], label l: Int, rep: Int?
    ) async throws -> Bool {
        switch op {
        case "start":
            if cores[l] != nil || raw[l] != nil { throw fail("start: already running") }
            let flags =
                (step["fallbacks"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_FALLBACKS) : 0)
                | (step["seed_web_searches"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES) : 0)
                | (step["app_actions"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_APP_ACTIONS) : 0)
                | (step["file_actions"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_FILE_ACTIONS) : 0)
                | (step["clip_actions"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_CLIP_ACTIONS) : 0)
                | (step["media_commands"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_MEDIA_COMMANDS) : 0)
                | (step["app_commands"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_APP_COMMANDS) : 0)
                | (step["hidden_files_command"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_HIDDEN_FILES_COMMAND) : 0)
                | (step["dark_mode_command"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_DARK_MODE_COMMAND) : 0)
                | (step["settings_panes"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_SETTINGS_PANES) : 0)
                | (step["processes"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_PROCESSES) : 0)
                | (step["audio_devices"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_AUDIO_DEVICES) : 0)
                | (step["timers"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_TIMERS) : 0)
                | (step["selected_text"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_SELECTED_TEXT) : 0)
                | (step["windows"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_WINDOWS) : 0)
                | (step["window_layouts"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_WINDOW_LAYOUTS) : 0)
                | (step["row_controls"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_ROW_CONTROLS) : 0)
                | (step["dev_tools"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_DEV_TOOLS) : 0)
                | (step["color_picker"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_COLOR_PICKER) : 0)
                | (step["open_windows"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_OPEN_WINDOWS) : 0)
                | (step["tertiary_key"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_TERTIARY_KEY) : 0)
                | (step["snippet_templates"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_SNIPPET_TEMPLATES) : 0)
                | (step["menu_items"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_MENU_ITEMS) : 0)
                | (step["link_entries"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_LINK_ENTRIES) : 0)
                | (step["lookups"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_LOOKUPS) : 0)
                | (step["calc_history"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_CALC_HISTORY) : 0)
                | (step["integrations"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_INTEGRATIONS) : 0)
                | (step["contacts"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG_CONTACTS) : 0)
            let flags2 =
                (step["reminders"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_REMINDERS) : 0)
                | (step["app_notes"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_APP_NOTES) : 0)
                | (step["app_note_create"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_APP_NOTE_CREATE) : 0)
                | (step["emoji"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_EMOJI) : 0)
                | (step["small_wins"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_SMALL_WINS) : 0)
                | (step["notes"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_NOTES) : 0)
                | (step["pack16_a"] as? Bool == true ? UInt64(FLASH_CONFIG_FLAG2_PACK16_A) : 0)
            let key = try parseRandomKey(step["random_key"] as? String)
            let st = try start(
                l, step["decimal_separator"] as? String, flags: flags, flags2: flags2, randomKey: key,
                hostServices: step["host_services"] as? Bool == true)
            try checkStatus(step, st)
            if st == "ok", let rawHome = step["integration_home"] as? String {
                let expanded = try expand(rawHome)
                try? FileManager.default.createDirectory(atPath: expanded, withIntermediateDirectories: true)
                try core(l).testSetIntegrationHome(expanded)
            }
        case "color_picked":
            guard let hex = step["rgba"] as? String, hex.count == 8, let rgba = UInt32(hex, radix: 16) else {
                throw fail("color_picked needs 8-hex-digit rgba")
            }
            var action = FlashAction.none
            let st = call { action = try core(l).colorPicked(rgba: rgba) }
            try checkStatus(step, st)
            if st == "ok" { try checkAction(e, action) }
        case "host_secret_put":
            let k = String(decoding: try bytes(step["key"], rep: rep), as: UTF8.self)
            let v = Data(try bytes(step["value"], rep: rep))
            hostServices[l].put(key: k, value: v)
        case "account_get":
            var rec: AccountRecord?
            let st = call { rec = try core(l).account() }
            try checkStatus(step, st)
            if st == "ok", let rec {
                if let want = e["account_state"] as? String {
                    try eq("account_state", accountStateName(rec.state), want)
                }
                if let want = e["account_reason"] as? String {
                    try eq("account_reason", accountReasonName(rec.reason), want)
                }
                if let want = e["account_flags"] as? [String] {
                    try eq("account_flags", accountFlagNames(rec.flags), want)
                }
                if let missing = e["missing"] as? [String] {
                    for p in missing {
                        let url = try path(p)
                        if FileManager.default.fileExists(atPath: url.path) {
                            throw fail("expected \(url.path) to be missing")
                        }
                    }
                }
            }
        case "account_sign_in":
            let st = call { try core(l).signIn() }
            try checkStatus(step, st)
        case "account_sign_out":
            let before = hostServices[l].callCount
            let st = call { try core(l).signOut() }
            try checkStatus(step, st)
            if let want = e["host_calls"] as? Int {
                try eq("host_calls", hostServices[l].callCount - before, want)
            }
        case "restart":
            try eq("restart flush", try flush(l, defaultFlushTimeoutMs), "ok")
            try free(l)
            try eq(
                "restart start",
                try start(
                    l, separator[l], flags: coreFlags[l], flags2: coreFlags2[l], randomKey: randomKeys[l],
                    hostServices: hostServicesOn[l]),
                "ok")
            bound = bound.filter { if case .query = $0.value { return false } else { return true } }
        case "free": try free(l)
        case "flush": try checkStatus(step, try flush(l, step["timeout_ms"] as? Int ?? defaultFlushTimeoutMs))
        case "set_clock": try runSetClock(step, l)
        case "abi":
            if let v = e["abi_version"] as? Int { try eq("abi_version", Int(try Flash.abiVersion()), v) }
            if let v = e["build_version"] as? String { try eqs("build_version", try Flash.buildVersion(), v) }
        case "write_file":
            let p = try path(step["path"] as? String ?? "")
            let b = step["hex"] != nil ? try bytes(["hex": step["hex"]!]) : try bytes(step["text"])
            try writeFile(p.path, b)
        case "mkdir": try mkdirs(try path(step["path"] as? String ?? "").path)
        case "remove_path": removeTree(try path(step["path"] as? String ?? "").path)
        case "rename_path":
            let from = try path(step["from"] as? String ?? "").path
            let to = try path(step["to"] as? String ?? "").path
            try mkdirs((to as NSString).deletingLastPathComponent)
            guard from.withCString({ f in to.withCString { rename(f, $0) } }) == 0 else { throw fail("rename failed") }
        case "write_config": try writeConfig(try str(step["toml"], rep: rep))
        case "config_settle":
            try writeConfig(try str(step["toml"], rep: rep))
            _ = try await waitEvent(
                l, "settings_changed", ["section": step["section"] as Any], timeout: defaultWaitSeconds)
        case "config_file": try runConfigFile(step, e, l)
        default: return false
        }
        return true
    }

    private func parseRandomKey(_ hex: String?) throws -> [UInt8] {
        guard let hex, !hex.isEmpty else { return [] }
        guard hex.count == 64 else { throw fail("random_key must be 64 hex chars") }
        var out: [UInt8] = []
        out.reserveCapacity(32)
        var idx = hex.startIndex
        for _ in 0..<32 {
            let next = hex.index(idx, offsetBy: 2)
            guard let byte = UInt8(hex[idx..<next], radix: 16) else {
                throw fail("invalid hex in random_key")
            }
            out.append(byte)
            idx = next
        }
        return out
    }

    private func runSetClock(_ step: [String: Any], _ l: Int) throws {
        let targetMs: Int64
        if let atMs = step["at_ms"] as? Int {
            targetMs = Int64(atMs)
        } else {
            let offset = Int64(step["plus_ms"] as? Int ?? 0) + Int64(step["plus_days"] as? Int ?? 0) * msPerDay
            if offset < clock { throw fail("set_clock offsets must never decrease") }
            clock = offset
            targetMs = now0 + offset
        }
        if rawMode {
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let s = flash_test_set_clock(try handle(l), targetMs, &err)
            errDone("flash_test_set_clock", s, err)
            try checkStatus(step, statusName(s))
        } else {
            let c = try core(l)
            try checkStatus(step, call { try c.testSetClock(unixMs: targetMs) })
        }
    }

    private func runConfigFile(_ step: [String: Any], _ e: [String: Any], _ l: Int) throws {
        let text = try String(contentsOfFile: data[l].path + "/config.toml", encoding: .utf8)
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false).map {
            $0.trimmingCharacters(in: .whitespaces)
        }
        for w in e["lines"] as? [String] ?? [] where !lines.contains(w) {
            throw fail("config.toml has no line \(w)")
        }
        for w in e["no_lines"] as? [String] ?? [] where lines.contains(w) {
            throw fail("config.toml still has \(w)")
        }
        for lc in e["line_count"] as? [[String: Any]] ?? [] {
            let prefix = lc["prefix"] as? String ?? ""
            try eq("lines starting \(prefix)", lines.filter { $0.hasPrefix(prefix) }.count, lc["count"] as? Int ?? 0)
        }
        if let name = e["same_as"] as? String {
            guard case .text(let t) = bound[name] else { throw fail("\(name) is not a bound text") }
            try eqs("config.toml bytes", text, t)
        }
        bind(step, .text(text))
    }

    private func runInputOrSettings(
        op: String, step: [String: Any], expect e: [String: Any], label l: Int, rep: Int?
    ) throws -> Bool {
        switch op {
        case "apps_sync":
            let list = try appList(step, rep: rep)
            if rawMode {
                try checkStatus(step, rawAppsSync(try handle(l), list))
            } else {
                let c = try core(l)
                try checkStatus(step, call { try c.appsSync(list) })
            }
        case "apps_changed":
            let added = try apps(step["added"] as? [[String: Any]] ?? [], rep: rep)
            let removed = try (step["removed"] as? [Any] ?? []).map { try str($0, rep: rep) }
            let c = try core(l)
            try checkStatus(step, call { try c.appsChanged(added: added, removed: removed) })
        case "copy": try copy(step, l, rep: rep)
        case "keys": try runKeys(step, e, l, rep: rep)
        case "key":
            let k = try key(step["kind"] as? String, step["ch"] as? String)
            let c = try core(l)
            var d = KeyDecision.none
            try checkStatus(step, call { d = try c.keyTyped(k) })
            if let w = e["decision"] { try decisionMatches(w, d) }
        case "files_changed": try filesChanged(step, l, rep: rep)
        case "index_scan":
            try guardRoots(l)
            if rawMode {
                var err: UnsafeMutablePointer<CFlash.FlashError>?
                let s = flash_index_scan(try handle(l), &err)
                errDone("flash_index_scan", s, err)
                try checkStatus(step, statusName(s))
            } else {
                let c = try core(l)
                try checkStatus(step, call { try c.scanFiles() })
            }
        case "files_set_blocked":
            let paths = try (step["paths"] as? [Any] ?? []).map { try str($0, rep: rep) }
            let c = try core(l)
            try checkStatus(step, call { try c.setBlockedPaths(paths) })
        case "index_set_priority":
            let priorities: [String: IndexPriority] = ["normal": .normal, "low": .low]
            guard let priority = priorities[step["priority"] as? String ?? ""] else {
                throw fail("unknown priority \(step["priority"] ?? "nil")")
            }
            let c = try core(l)
            try checkStatus(step, call { try c.setIndexPriority(priority) })
        case "hotkey_fired":
            let combo = try str(step["combo"], rep: rep)
            let c = try core(l)
            var a = FlashCore.FlashAction.none
            try checkStatus(step, call { a = try c.hotkeyFired(combo) })
            try checkAction(e, a)
        case "activate": try activate(step, l)
        case "setting_get":
            var v = ""
            try checkStatus(step, getSetting(l, try str(step["key"], rep: rep), into: &v))
            if let w = e["value"] as? String { try eqs("value", v, try expand(w)) }
            bind(step, .text(v))
        case "setting_set": try runSettingSet(step, l, rep: rep)
        case "setting_describe": try runSettingDescribe(step, e, l)
        case "ranking_clear":
            let c = try core(l)
            try checkStatus(step, call { try c.clearLearnedHistory() })
        default: return false
        }
        return true
    }

    private func runKeys(_ step: [String: Any], _ e: [String: Any], _ l: Int, rep: Int?) throws {
        let text = try str(step["text"], rep: rep)
        let c = try core(l)
        let scalars = Array(text.unicodeScalars)
        for (i, s) in scalars.enumerated() {
            var d = KeyDecision.none
            try checkStatus(step, call { d = try c.keyTyped(.character(s)) })
            if i + 1 == scalars.count {
                if let w = e["last"] { try decisionMatches(w, d) }
            } else if e["others"] != nil, d != .none {
                throw fail("key \(i) expanded")
            }
        }
    }

    private func runSettingSet(_ step: [String: Any], _ l: Int, rep: Int?) throws {
        let k = try bytes(step["key"], rep: rep)
        let v = try bytes(step["value"], rep: rep)
        if rawMode {
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = strArg(k) { kp, kl in strArg(v) { flash_setting_set(try! handle(l), kp, kl, $0, $1, &err) } }
            errDone("flash_setting_set", st, err)
            try checkStatus(step, statusName(st))
        } else {
            let c = try core(l)
            let ks = try str(step["key"], rep: rep)
            let vs = try str(step["value"], rep: rep)
            try checkStatus(step, call { try c.setSetting(ks, vs) })
        }
    }

    private func runSettingDescribe(_ step: [String: Any], _ e: [String: Any], _ l: Int) throws {
        let c = try core(l)
        var list: [SettingDescriptor] = []
        let listed = call { list = try c.settingDescriptors() }
        if listed != "ok" {
            try checkStatus(step, listed)
            return
        }
        let i = step["index"] as? Int ?? 0
        if i >= list.count {
            try checkStatus(step, "not_found")
            return
        }
        try checkStatus(step, "ok")
        let d = list[i]
        if let k = e["key"] as? String { try eqs("key", d.key, k) }
        if let k = e["kind"] as? String {
            let kinds = ["bool", "integer", "float", "string", "string_list", "string_map", "string_list_map"]
            try eq("kind", kinds[Int(d.kind.rawValue)], k)
        }
        if let def = e["default"] as? String { try eqs("default", d.defaultValue, def) }
    }

    private func targetRow(_ step: [String: Any], op: String) throws -> (UInt64, UInt64, UInt32) {
        let name = String((step["query"] as? String ?? "last").drop { $0 == "$" })
        guard case .query(_, let q, let blocks) = bound[name] else { throw fail("\(name) is not a bound query") }
        let which = step["block"] as? String ?? "final"
        guard let block = which == "first" ? blocks.first : blocks.last else {
            throw fail("\(op) needs a block that arrived")
        }
        var row = step["row"] as? Int ?? 0
        if let t = step["title"] as? String {
            guard let r = block.rows.firstIndex(where: { same($0.title, t) }) else {
                throw fail("no row titled \(t)")
            }
            row = r
        }
        return (q, block.blockNo, UInt32(row))
    }

    private func runListsOrShortcuts(
        op: String, step: [String: Any], expect e: [String: Any], label l: Int, rep: Int?
    ) throws -> Bool {
        switch op {
        case "home": try runHome(step, e, l)
        case "row_item_key":
            let (q, blockNo, row) = try targetRow(step, op: op)
            let c = try core(l)
            var key = ""
            try checkStatus(step, call { key = try c.rowItemKey(queryNo: q, blockNo: blockNo, row: row) })
            if let w = e["key"] as? String { try eqs("row item key", key, try expand(w)) }
            bind(step, .text(key))
        case "row_actions":
            let (q, blockNo, row) = try targetRow(step, op: op)
            let c = try core(l)
            var list: [RowAction] = []
            try checkStatus(step, call { list = try c.rowActions(queryNo: q, blockNo: blockNo, row: row) })
            if list.contains(where: { $0.title.isEmpty }) { throw fail("a row action has no title") }
            if let w = e["actions"] as? [[Int]] {
                try eq("row actions", list.map(Self.numbers), w)
            } else if let perOS = e["actions"] as? [String: Any], let w = perOS["macos"] as? [[Int]] {
                try eq("row actions", list.map(Self.numbers), w)
            }
        case "row_action_shortcuts":
            let c = try core(l)
            var list: [RowShortcut] = []
            try checkStatus(step, call { list = try c.rowActionShortcuts() })
            if list.contains(where: {
                $0.combo.isEmpty
                    || !($0.shortcut.hasPrimary || $0.shortcut.hasShift || $0.shortcut.hasAlt || $0.shortcut.hasControl)
            }) {
                throw fail("a row-action shortcut is bare or has no combo")
            }
            let got = list.map { Self.numbers($0.shortcut) }
            for want in e["shortcuts"] as? [[Int]] ?? [] where !got.contains(want) {
                throw fail("shortcut \(want) missing from \(got)")
            }
        case "fallback_list":
            let c = try core(l)
            var list: [FallbackEntry] = []
            try checkStatus(step, call { list = try c.fallbackList() })
            if let w = e["fallback_entries"] as? [[Any]] {
                try eq("fallback entries", list.map(\.itemKey), w.map { $0[0] as? String ?? "" })
                try eq("fallback hidden", list.map(\.hidden), w.map { $0[1] as? Bool ?? false })
            }
        case "command_list":
            let c = try core(l)
            var list: [CommandEntry] = []
            try checkStatus(step, call { list = try c.commandList() })
            if let n = e["count"] as? Int { try eq("command count", list.count, n) }
            if let w = e["keys"] as? [String] { try eq("command keys", list.map(\.itemKey), w) }
        case "index_roots": try runIndexRoots(step, e, l, rep: rep)
        case "fallback_edit":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            let position = (step["position"] as? Int).map { UInt32($0) } ?? .max
            let edits: [String: FallbackEdit] = ["move": .move(to: position), "remove": .remove, "add": .add]
            guard let edit = edits[step["edit"] as? String ?? ""] else {
                throw fail("unknown fallback edit \(step["edit"] ?? "nil")")
            }
            try checkStatus(step, call { try c.editFallback(k, edit) })
        case "pin_set":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            let position = (step["position"] as? Int).map { UInt32($0) } ?? .max
            try checkStatus(step, call { try c.setPin(k, at: position) })
        case "pin_remove":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.removePin(k) })
        case "pin_list":
            let c = try core(l)
            var list: [String] = []
            try checkStatus(step, call { list = try c.pins() })
            if let w = e["keys"] as? [String] { try eq("pins", list, try w.map { try expand($0) }) }
        case "suggestion_hide":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.hideSuggestion(k) })
        case "suggestion_unhide_all":
            let c = try core(l)
            try checkStatus(step, call { try c.unhideAllSuggestions() })
        case "item_disable":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.disableItem(k) })
        case "item_enable":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.enableItem(k) })
        case "disabled_list":
            let c = try core(l)
            var list: [DisabledItem] = []
            try checkStatus(step, call { list = try c.disabledItems() })
            if let w = e["disabled_entries"] as? [[Any]] {
                try eq("disabled keys", list.map(\.itemKey), w.map { $0[0] as? String ?? "" })
                try eq("disabled missing", list.map(\.isMissing), w.map { $0[1] as? Bool ?? false })
            }
        case "root_sources":
            let c = try core(l)
            var list: [RootSource] = []
            try checkStatus(step, call { list = try c.rootSources() })
            if let w = e["sources"] as? [[Any]] {
                try eq("source names", list.map(\.name), w.map { $0[0] as? String ?? "" })
                try eq("source titles", list.map(\.title), w.map { $0[1] as? String ?? "" })
                try eq("source off", list.map(\.isOff), w.map { $0[2] as? Bool ?? false })
            }
        case "query_history":
            let c = try core(l)
            var list: [String] = []
            try checkStatus(step, call { list = try c.queryHistory() })
            if let w = e["texts"] as? [String] {
                try eq("texts", list, w)
            }
        case "link_parse":
            let c = try core(l)
            let url = try str(step["url"], rep: rep)
            var parsed: FlashLink?
            try checkStatus(step, call { parsed = try c.parseLink(url) })
            if let parsed {
                if let w = e["kind"] as? String {
                    let kindStr = parsed.kind == .item ? "item" : "search"
                    try eqs("kind", kindStr, w)
                }
                if let w = e["scope"] as? String {
                    let scopeStr = parsed.scope == .files ? "files" : "root"
                    try eqs("scope", scopeStr, w)
                }
                if let w = e["text"] as? String { try eqs("text", parsed.text, try expand(w)) }
                if let w = e["item_key"] as? String { try eqs("item_key", parsed.itemKey, try expand(w)) }
            }
        case "link_item_block":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            let t = step["text"] != nil ? try str(step["text"], rep: rep) : ""
            var result: ResultBlock?
            try checkStatus(step, call { result = try c.linkItemBlock(itemKey: k, text: t) })
            if let result {
                let block = try copyRows(result)
                var parts: [String: Any] = [:]
                if let titles = e["titles"] { parts["titles"] = titles }
                if let count = e["count"] { parts["count"] = count }
                if let rows = e["rows"] { parts["rows"] = rows }
                try checkBlock(block, parts)
                bound["last"] = .query(label: l, queryNo: block.queryNo, blocks: [block])
                bind(step, .query(label: l, queryNo: block.queryNo, blocks: [block]))
            }
        case "link_for":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            var link = ""
            try checkStatus(step, call { link = try c.link(for: k) })
            if let w = e["link"] as? String { try eqs("link", link, try expand(w)) }
        case "ranking_forget":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.forgetRanking(k) })
        case "shortcuts_dangling":
            let c = try core(l)
            var d = DanglingShortcuts(aliases: 0, hotkeys: 0)
            try checkStatus(step, call { d = try c.danglingShortcuts() })
            if let w = e["aliases"] as? Int { try eq("aliases", Int(d.aliases), w) }
            if let w = e["hotkeys"] as? Int { try eq("hotkeys", Int(d.hotkeys), w) }
        default: return try runQuicklinksAliasesSnippets(op: op, step: step, expect: e, label: l, rep: rep)
        }
        return true
    }

    private func runHome(_ step: [String: Any], _ e: [String: Any], _ l: Int) throws {
        let c = try core(l)
        let request = HomeRequest(
            suggestionLimit: UInt32(step["suggestion_limit"] as? Int ?? 0),
            showsWhatsNew: step["whats_new"] as? Bool ?? false,
            fillRows: UInt32(step["fill_rows"] as? Int ?? 0))
        var got: (ResultBlock, HomeSections)?
        try checkStatus(step, call { got = try c.home(request) })
        guard let (result, sections) = got else { return }
        let block = try copyRows(result)
        if let s = e["sections"] as? [String: Any] {
            try eq(
                "home sections", [sections.flashRows, sections.pinned, sections.suggested],
                [s["flash_rows"] as? Int ?? -1, s["pinned"] as? Int ?? -1, s["suggested"] as? Int ?? -1])
            if let n = s["commands"] as? Int { try eq("home commands", sections.commands, n) }
        } else if e["sections"] != nil {
            throw fail("home sections are flash_rows, pinned, suggested")
        }
        var parts: [String: Any] = [:]
        if let t = e["titles"] { parts["titles"] = t }
        if let n = e["count"] { parts["count"] = n }
        try checkBlock(block, parts)
        bound["last"] = .query(label: l, queryNo: block.queryNo, blocks: [block])
        bind(step, .query(label: l, queryNo: block.queryNo, blocks: [block]))
    }

    private func runIndexRoots(_ step: [String: Any], _ e: [String: Any], _ l: Int, rep: Int?) throws {
        let c = try core(l)
        var list: [IndexRoot] = []
        try checkStatus(step, call { list = try c.indexRoots() })
        guard let w = e["roots"] as? [[String]] else { return }
        let names: [IndexRootState: String] = [
            .unread: "unread", .read: "read", .unreachable: "unreachable", .missing: "missing",
            .blocked: "blocked", .expired: "expired",
        ]
        let want = try w.map { [try expand($0[0], rep: rep), $0[1]] }
        for pair in want where !names.values.contains(pair[1]) {
            throw fail("unknown root state \(pair[1])")
        }
        try eq("index roots", list.map { [$0.path, names[$0.state] ?? "unread"] }, want)
    }

    private func runQuicklinksAliasesSnippets(
        op: String, step: [String: Any], expect e: [String: Any], label l: Int, rep: Int?
    ) throws -> Bool {
        switch op {
        case "quicklink_add":
            let c = try core(l)
            let name = try str(step["name"], rep: rep)
            let url = try str(step["url_template"], rep: rep)
            var id: Int64 = 0
            try checkStatus(step, call { id = try c.addQuicklink(name: name, urlTemplate: url) })
            if let min = e["id_min"] as? Int, id < min { throw fail("id \(id) below \(min)") }
            bind(step, .int(id))
        case "quicklink_update":
            let c = try core(l)
            let i = try id(step["id"])
            let name = try str(step["name"], rep: rep)
            let url = try str(step["url_template"], rep: rep)
            try checkStatus(step, call { try c.updateQuicklink(id: i, name: name, urlTemplate: url) })
        case "quicklink_remove":
            let c = try core(l)
            let i = try id(step["id"])
            try checkStatus(step, call { try c.removeQuicklink(id: i) })
        case "quicklink_list":
            let c = try core(l)
            var list: [Quicklink] = []
            try checkStatus(step, call { list = try c.quicklinks() })
            if let w = e["names"] as? [String] { try eq("quicklink names", list.map(\.name), w) }
        case "alias_add":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            let a = try str(step["alias"], rep: rep)
            try checkStatus(step, call { try c.addAlias(a, for: k) })
        case "alias_remove":
            let c = try core(l)
            let a = try str(step["alias"], rep: rep)
            try checkStatus(step, call { try c.removeAlias(a) })
        case "alias_list":
            let c = try core(l)
            var list: [(alias: String, itemKey: String)] = []
            try checkStatus(step, call { list = try c.aliases() })
            if let n = e["count"] as? Int { try eq("alias count", list.count, n) }
            if let w = e["alias_pairs"] as? [[String]] {
                try eq("alias pairs", list.map { [$0.alias, $0.itemKey] }, try w.map { try $0.map { try expand($0) } })
            }
        case "hotkey_set":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            let combo = try str(step["combo"], rep: rep)
            try checkStatus(step, call { try c.setHotkey(combo, for: k) })
        case "hotkey_remove":
            let c = try core(l)
            let k = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.removeHotkey(for: k) })
        case "hotkey_list":
            let c = try core(l)
            var list: [(combo: String, itemKey: String)] = []
            try checkStatus(step, call { list = try c.hotkeys() })
            if let w = e["hotkey_pairs"] as? [[String]] {
                try eq(
                    "hotkey pairs", list.map { [$0.combo, $0.itemKey] }, try w.map { try $0.map { try expand($0) } })
            }
        case "snippet_add": try runSnippetAdd(step, e, l, rep: rep)
        case "snippet_update":
            let c = try core(l)
            let i = try id(step["id"])
            let name = try str(step["name"], rep: rep)
            let kw = try str(step["keyword"], rep: rep)
            let text = try str(step["text"], rep: rep)
            try checkStatus(step, call { try c.updateSnippet(id: i, name: name, keyword: kw, text: text) })
        case "snippet_remove":
            let c = try core(l)
            let i = try id(step["id"])
            try checkStatus(step, call { try c.removeSnippet(id: i) })
        case "snippet_list":
            let c = try core(l)
            var list: [Snippet] = []
            try checkStatus(step, call { list = try c.snippets() })
            if let n = e["count"] as? Int { try eq("snippet count", list.count, n) }
            if let w = e["keywords"] as? [String] { try eq("snippet keywords", list.map(\.keyword), w) }
            if let w = e["snippets"] as? [[String: Any]] {
                try eq(
                    "snippets", list.map { "\($0.keyword) \($0.isDisabled)" },
                    w.map {
                        "\($0["keyword"] as? String ?? "") \(($0["flags"] as? [String] ?? []).contains("disabled"))"
                    })
            }
        default: return false
        }
        return true
    }

    private func runSnippetAdd(_ step: [String: Any], _ e: [String: Any], _ l: Int, rep: Int?) throws {
        let name = try str(step["name"], rep: rep)
        let kw = try str(step["keyword"], rep: rep)
        if isHex(step["text"]) {
            let text = try bytes(step["text"])
            try checkStatus(step, rawSnippetAdd(try handle(l), Array(name.utf8), Array(kw.utf8), text))
            return
        }
        let text = try str(step["text"], rep: rep)
        let c = try core(l)
        var id: Int64 = 0
        try checkStatus(step, call { id = try c.addSnippet(name: name, keyword: kw, text: text) })
        if let min = e["id_min"] as? Int, id < min { throw fail("id \(id) below \(min)") }
        bind(step, .int(id))
    }

    private func runClipsOrEvents(
        op: String, step: [String: Any], expect e: [String: Any], label l: Int, rep: Int?
    ) async throws -> Bool {
        switch op {
        case "search": try await search(step, l, rep: rep)
        case "clip_get": try runClipGet(step, e, l)
        case "clip_delete":
            let c = try core(l)
            let cid = try expand(step["id"] as? String ?? "")
            try checkStatus(step, call { try c.deleteClip(id: cid) })
        case "clip_set_pinned":
            let c = try core(l)
            let cid = try expand(step["id"] as? String ?? "")
            let pinned = step["pinned"] as? Bool ?? false
            try checkStatus(step, call { try c.setClipPinned(id: cid, pinned: pinned) })
        case "text_input_set":
            let c = try core(l)
            let text = step["text"] != nil ? try str(step["text"]) : ""
            let source: TextSource
            switch step["source"] as? String {
            case "selection": source = .selection
            case "clipboard_history": source = .clipboardHistory
            case let other: throw fail("unknown text source \(String(describing: other))")
            }
            var flags: TextInputFlags = []
            if step["turkish"] as? Bool == true { flags.insert(.turkish) }
            if step["not_editable"] as? Bool == true { flags.insert(.notEditable) }
            try checkStatus(step, call { try c.setTextInput(text, source: source, flags: flags) })
        case "text_input_clear":
            let c = try core(l)
            try checkStatus(step, call { try c.clearTextInput() })
        case "locale_set":
            let c = try core(l)
            let tz = step["time_zone"] as? String
            let rawCycle = UInt32(step["hour_cycle"] as? Int ?? 0)
            guard let cycle = HourCycle(rawValue: rawCycle) else {
                throw fail("unknown hour_cycle \(rawCycle)")
            }
            try checkStatus(step, call { try c.setLocale(timeZone: tz, hourCycle: cycle) })
        case "calc_history_delete":
            let c = try core(l)
            let key = try str(step["item_key"], rep: rep)
            try checkStatus(step, call { try c.deleteCalcHistoryEntry(itemKey: key) })
        case "calc_history_clear":
            let c = try core(l)
            var removed: UInt64 = 0
            try checkStatus(step, call { removed = try c.clearCalcHistory() })
            if let w = e["removed"] as? Int { try eq("removed", Int(removed), w) }
        case "clip_clear":
            let c = try core(l)
            let before = Date(timeIntervalSince1970: Double(now0 + Int64(step["before_plus_ms"] as? Int ?? 0)) / 1000)
            let mode: ClipClear
            switch step["mode"] as? String {
            case "all": mode = .all
            case "last_used_before": mode = .lastUsedBefore(before)
            case "unpinned": mode = .unpinned
            case "unpinned_before": mode = .unpinnedLastUsedBefore(before)
            default: throw fail("unknown clear mode")
            }
            var removed: UInt64 = 0
            try checkStatus(step, call { removed = try c.clearClips(mode) })
            if let w = e["removed"] as? Int { try eq("removed", Int(removed), w) }
        case "clip_mirror_cap":
            let c = try core(l)
            let n = UInt32(step["items"] as? Int ?? 0)
            try checkStatus(step, call { try c.testSetClipMirrorCap(n) })
        case "index_status": try indexStatus(step, l)
        case "wait_event":
            let at = try await waitEvent(
                l, step["kind"] as? String ?? "", step["match"] as? [String: Any],
                timeout: Double(step["timeout_ms"] as? Int ?? 10_000) / 1000)
            bind(step, .pos(at))
        case "expect_order":
            var last = -1
            for name in step["events"] as? [String] ?? [] {
                guard case .pos(let p) = bound[name] else { throw fail("\(name) is not a bound event") }
                if p <= last { throw fail("event \(name) came before the one bound earlier") }
                last = p
            }
        case "mark": marks[l] = allEvents(l).count
        case "expect_no_event", "expect_events":
            let kind = step["kind"] as? String ?? ""
            try await barrier(l)
            let n = try unclaimed(l, kind, step["match"] as? [String: Any])
            try eq(
                "unclaimed \(kind) events since the mark", n, op == "expect_no_event" ? 0 : step["count"] as? Int ?? 0)
        case "parallel": try await parallel(step, l)
        case "on_next_event": try await onNextEvent(step, l)
        case "wait_hook":
            let st: [String] = try await wait(defaultWaitSeconds, "the hook") {
                recorders[l].state.withLock { s in
                    defer { s.hookStatuses = nil }
                    return s.hookStatuses
                }
            }
            if let w = e["statuses"] as? [String] { try eq("hook statuses", st, w) }
        case "plugin_install", "plugin_install_box", "scripts_install", "plugin_list", "plugin_set_enabled",
            "plugin_remove":
            try pluginOp(step, l, rep: rep)
        case "window_place", "window_command_list", "window_command_add", "window_command_update",
            "window_command_remove", "window_layout_save", "window_layout_list", "window_layout_remove":
            try windowOp(step, l, rep: rep)
        case "misuse": try await Misuse.run(step["case"] as? String ?? "", player: self, label: l)
        default: return false
        }
        return true
    }

    private func runClipGet(_ step: [String: Any], _ e: [String: Any], _ l: Int) throws {
        let c = try core(l)
        let cid = try expand(step["id"] as? String ?? "")
        var clip: Clip?
        try checkStatus(step, call { clip = try c.clip(id: cid) })
        guard let clip else { return }
        if let k = e["kind"] as? String {
            try eq("clip kind", ["", "text", "image", "files"][Int(clip.kind.rawValue)], k)
        }
        if let t = e["text"] as? String { try eqs("clip text", clip.text, try expand(t)) }
        if let s = e["source_app"] as? String { try eqs("clip source_app", clip.sourceApp ?? "", s) }
        func has(_ p: String?) -> Bool {
            p.map { !$0.isEmpty && FileManager.default.fileExists(atPath: $0) } ?? false
        }
        if let w = e["has_image"] as? Bool { try eq("has_image", has(clip.imagePath), w) }
        if let w = e["has_html"] as? Bool { try eq("has_html", has(clip.htmlPath), w) }
        if let w = e["has_rtf"] as? Bool { try eq("has_rtf", has(clip.rtfPath), w) }
        if let f = e["formats"] as? [String] {
            var got: [String] = []
            if clip.htmlPath != nil { got.append("html") }
            if clip.rtfPath != nil { got.append("rtf") }
            try eq("formats", got, f)
        }
    }
}
