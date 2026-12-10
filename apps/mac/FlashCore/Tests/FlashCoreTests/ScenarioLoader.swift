import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// The Swift scenario player: it reads tests/scenarios/*.json with the
// same strictness as the Rust player (unknown fields, wrong types and duplicate keys fail the
// load), plays normal steps through the FlashCore wrapper and raw steps through CFlash.

struct ScenarioFailure: Error, CustomStringConvertible {
    let description: String
    init(_ message: String) { description = message }
}

func fail(_ message: String) -> ScenarioFailure { ScenarioFailure(message) }

/// One scenario as a test argument: Sendable, named by the scenario.
struct ScenarioCase: Sendable, CustomTestStringConvertible {
    let name: String
    let file: String
    var testDescription: String { name }
}

enum Scenarios {
    static let directory: URL = {
        var dir = URL(filePath: #filePath).deletingLastPathComponent()
        while !FileManager.default.fileExists(atPath: dir.appending(path: "tests/scenarios").path) {
            dir = dir.deletingLastPathComponent()
        }
        return dir.appending(path: "tests/scenarios")
    }()

    static let areas = [
        "apps", "home", "actions", "ranking", "calculator", "commands", "shortcuts", "clipboard", "snippets", "files",
        "settings", "persistence", "concurrency", "shutdown", "cancellation", "misuse", "faults", "fallbacks",
        "plugins",
        "scripts", "processes", "audio", "timers", "text", "windows", "root", "devtools", "open_windows", "keys",
        "menu_items", "links", "lookups", "projects", "account", "contacts", "reminders", "app_notes", "emoji",
        "small_wins",
        "notes",
        "pack16_a",
    ]

    /// Every scenario without a fault step: the Swift player's cases.
    static func bridgeCases() -> [ScenarioCase] {
        var out: [ScenarioCase] = []
        for area in areas {
            guard let file = try? load(area) else { continue }
            for s in file.scenarios where !s.rustOnly {
                out.append(ScenarioCase(name: s.name, file: area))
            }
        }
        return out
    }

    static func load(_ area: String) throws -> LoadedFile {
        let url = directory.appending(path: "\(area).json")
        let data = try Data(contentsOf: url)
        return try Loader.load(data, file: "\(area).json")
    }

    static func scenario(_ c: ScenarioCase) throws -> LoadedScenario {
        let file = try load(c.file)
        guard let s = file.scenarios.first(where: { $0.name == c.name }) else {
            throw fail("\(c.name) is not in \(c.file).json")
        }
        return s
    }
}

struct LoadedFile {
    let scenarios: [LoadedScenario]
}

struct LoadedScenario {
    let name: String
    let tree: [String: Any]?
    let configToml: String?
    let steps: [[String: Any]]
    var rustOnly: Bool { steps.contains { ($0["op"] as? String) == "fault" } }
}

// MARK: - Loader

/// The JSON types the schema knows.
indirect enum FieldType {
    case string, text, int, bool, strings, texts, idref, decision, ranges, pairs, statusMap
    /// A home block's parts (an object) or a search block's `[results, files, fallbacks]`.
    case sections
    /// `[[item_key, hidden], …]`.
    case keyFlags
    /// `[[id, state, flags], …]`, the flags an array of names.
    case pluginRows
    /// `[[kind, pick, key, modifiers, flags], …]`.
    case actionRows
    /// Heterogeneous tuple arrays (process/audio/timer/window records).
    case anyArray
    case object([String: FieldType])
    case objects([String: FieldType])
    case steps, threads
}

enum Schema {
    static let hex: [String: FieldType] = ["hex": .string]
    static let app: [String: FieldType] = [
        "stable_id": .text, "name": .text, "alt_names": .texts, "launch": .text, "icon_key": .text,
        "modified_ms": .int, "reveal_path": .text,
    ]
    static let change: [String: FieldType] = ["kind": .string, "path": .text, "old_path": .text, "is_dir": .bool]
    static let match: [String: FieldType] = [
        "section": .string, "status": .string, "message_contains": .string, "details_contains": .string,
        "state": .string, "flags": .strings, "aliases": .int, "hotkeys": .int,
    ]
    static let row: [String: FieldType] = [
        "title": .string, "subtitle": .string, "kind": .string, "plugin": .int, "accessory": .string,
        "icon_key": .string, "matches": .ranges,
    ]
    static let block: [String: FieldType] = [
        "top": .string, "titles": .strings, "contains": .strings, "absent": .strings, "count": .int,
        "rows": .objects(row),
    ]
    static let expect: [String: FieldType] = [
        "status": .string, "status_any": .strings, "top": .string, "titles": .strings, "contains": .strings,
        "absent": .strings, "count": .int, "rows": .objects(row), "absent_kinds": .strings, "first": .object(block),
        "action": .object(["kind": .string, "arg": .string]), "arg_as": .string, "value": .string, "key": .string,
        "kind": .string, "default": .string, "names": .strings, "keywords": .strings,
        "snippets": .objects(["keyword": .string, "flags": .strings]), "alias_pairs": .pairs, "hotkey_pairs": .pairs,
        "text": .string, "formats": .strings, "has_image": .bool, "has_html": .bool, "has_rtf": .bool,
        "source_app": .string, "removed": .int, "id_min": .int, "skipped": .int, "state": .string, "entries": .int,
        "entries_min": .int, "flags": .strings, "cursor": .int, "skipped_total": .int, "skipped_min": .int,
        "state_any": .strings, "aliases": .int, "hotkeys": .int, "abi_version": .int, "build_version": .string,
        "last": .decision, "others": .string, "decision": .decision, "statuses": .strings, "all_ok": .bool,
        "ok_total": .object(["labels": .strings, "count": .int]), "allowed_statuses": .statusMap,
        "final_block_is_newest": .bool, "lines": .strings, "no_lines": .strings,
        "line_count": .objects(["prefix": .string, "count": .int]), "same_as": .string, "exists": .strings,
        "missing": .strings, "matching_files": .object(["dir": .string, "prefix": .string, "count": .int]),
        "rows_on_disk": .object(["table": .string, "count": .int]), "unchanged": .bool,
        "sections": .sections, "keys": .strings,
        "actions": .actionRows, "shortcuts": .ranges, "roots": .pairs, "fallback_entries": .keyFlags,
        "disabled_entries": .keyFlags, "sources": .anyArray, "texts": .strings,
        "plugins": .pluginRows,
        "timers": .anyArray,
        "screen": .int, "frame": .anyArray,
        "cursor_at": .int, "mode": .string,
        "scope": .string, "item_key": .string, "link": .string,
        "account_state": .string, "account_reason": .string, "account_flags": .strings, "host_calls": .int,
    ]
    static let step: [String: FieldType] = [
        "op": .string, "as": .string, "core": .string, "label": .string, "expect": .object(expect),
        "decimal_separator": .string, "fallbacks": .bool, "seed_web_searches": .bool,
        "app_actions": .bool, "file_actions": .bool, "clip_actions": .bool,
        "media_commands": .bool, "app_commands": .bool, "hidden_files_command": .bool, "dark_mode_command": .bool,
        "settings_panes": .bool,
        "processes": .bool, "audio_devices": .bool, "timers": .bool,
        "selected_text": .bool, "source": .string, "turkish": .bool, "not_editable": .bool,
        "windows": .bool, "window_layouts": .bool, "row_controls": .bool,
        "dev_tools": .bool, "color_picker": .bool, "open_windows": .bool, "tertiary_key": .bool,
        "snippet_templates": .bool, "menu_items": .bool, "link_entries": .bool, "lookups": .bool,
        "calc_history": .bool, "integrations": .bool, "contacts": .bool, "reminders": .bool,
        "app_notes": .bool, "app_note_create": .bool, "emoji": .bool, "small_wins": .bool, "notes": .bool,
        "pack16_a": .bool,
        "host_services": .bool,
        "today": .int, "now_minute": .int, "default_list": .text, "default_folder": .text,
        "integration_home": .string,
        "icon_key": .string,
        "url": .text, "status": .string, "result": .string, "term": .string, "from_name": .string, "to_name": .string,
        "random_key": .string, "rgba": .string,
        "at_ms": .int, "utc_offset_s": .int, "words": .string, "unrecorded": .bool,
        "time_zone": .string, "hour_cycle": .int,
        "screens": .anyArray, "window": .anyArray, "token": .int, "command": .string,
        "layout_id": .idref, "entry": .int, "anchor": .string, "width": .anyArray,
        "height": .anyArray, "offset_x": .anyArray, "offset_y": .anyArray,
        "others": .string, "draft_windows": .anyArray,
        "pinned": .bool, "clip_kinds": .strings, "fill_rows": .int,
        "timeout_ms": .int, "plus_ms": .int, "plus_days": .int, "path": .text,
        "text": .text, "hex": .string, "from": .string, "to": .string, "toml": .text, "section": .string,
        "apps": .objects(app), "fixture": .string, "added": .objects(app), "removed": .texts, "kind": .string,
        "html": .text, "rtf": .text, "png": .string, "paths": .texts, "paths_times": .int, "source_app": .text,
        "ch": .string, "changes": .objects(change), "cursor": .int, "priority": .string, "combo": .text,
        "scope": .string,
        "limit": .int, "offset": .int, "blocks": .int, "superseded": .bool, "query": .string, "block": .string,
        "row": .int, "title": .string, "pick": .string, "key": .text, "value": .text, "index": .int,
        "name": .text, "url_template": .text, "id": .idref, "item_key": .text, "alias": .text, "keyword": .text,
        "mode": .string, "before_plus_ms": .int, "items": .int, "match": .object(match), "events": .strings,
        "count": .int, "threads": .threads, "repeat": .int, "calls": .steps, "then_free": .bool, "case": .string,
        "sql": .string, "rows": .int, "suggestion_limit": .int, "whats_new": .bool, "position": .int, "edit": .string,
        "plugin": .string, "records": .anyArray,
    ]
    static let tree: [String: FieldType] = [
        "files": .strings, "dirs": .strings, "packages": .strings,
        "generate": .object(["dirs": .int, "files_per_dir": .int]),
    ]
    static let scenario: [String: FieldType] = [
        "name": .string, "doc": .string, "review": .bool, "tree": .object(tree), "config_toml": .string,
        "steps": .steps,
    ]

    /// op → (fields, expect keys), the same table as the Rust player's `format::OPS`.
    static let ops: [String: ([String], [String])] = [
        "start": (
            [
                "decimal_separator", "fallbacks", "seed_web_searches", "app_actions", "file_actions",
                "clip_actions", "media_commands", "app_commands", "hidden_files_command", "dark_mode_command",
                "settings_panes",
                "processes", "audio_devices", "timers", "selected_text", "windows", "window_layouts",
                "row_controls", "dev_tools", "color_picker", "open_windows", "tertiary_key", "snippet_templates",
                "menu_items", "link_entries", "lookups", "calc_history", "integrations", "contacts", "reminders",
                "app_notes", "app_note_create", "emoji", "small_wins", "notes", "pack16_a",
                "host_services", "integration_home",
                "random_key",
            ], []
        ),
        "host_secret_put": (["key", "value"], []),
        "account_get": ([], ["account_state", "account_reason", "account_flags", "missing"]),
        "account_sign_in": ([], []),
        "account_sign_out": ([], ["host_calls"]),
        "restart": ([], []),
        "free": ([], []),
        "flush": (["timeout_ms"], ["status_any"]), "set_clock": (["plus_ms", "plus_days", "at_ms"], []),
        "abi": ([], ["abi_version", "build_version"]), "write_file": (["path", "text", "hex"], []),
        "mkdir": (["path"], []), "remove_path": (["path"], []), "rename_path": (["from", "to"], []),
        "write_config": (["toml"], []), "config_settle": (["toml", "section"], []),
        "config_file": ([], ["lines", "no_lines", "line_count", "same_as"]),
        "apps_sync": (["apps", "fixture"], []), "apps_changed": (["added", "removed"], []),
        "copy": (["kind", "text", "html", "rtf", "png", "paths", "paths_times", "source_app"], []),
        "keys": (["text"], ["last", "others"]), "key": (["kind", "ch"], ["decision"]),
        "files_changed": (["changes", "cursor"], ["skipped"]), "index_scan": ([], []),
        "files_set_blocked": (["paths"], []), "index_set_priority": (["priority"], []),
        "hotkey_fired": (["combo"], ["action"]),
        "search": (
            ["text", "scope", "limit", "offset", "blocks", "superseded", "plugin", "clip_kinds"],
            ["top", "titles", "contains", "absent", "count", "rows", "absent_kinds", "first", "sections"]
        ),
        "activate": (["query", "block", "row", "title", "pick"], ["action", "arg_as"]),
        "setting_get": (["key"], ["value"]), "setting_set": (["key", "value"], []),
        "setting_describe": (["index"], ["key", "kind", "default"]),
        "quicklink_add": (["name", "url_template"], ["id_min"]),
        "quicklink_update": (["id", "name", "url_template"], []), "quicklink_remove": (["id"], []),
        "quicklink_list": ([], ["names"]), "alias_add": (["item_key", "alias"], []),
        "alias_remove": (["alias"], []), "alias_list": ([], ["alias_pairs", "count"]),
        "hotkey_set": (["item_key", "combo"], []), "hotkey_remove": (["item_key"], []),
        "hotkey_list": ([], ["hotkey_pairs"]), "snippet_add": (["name", "keyword", "text"], ["id_min"]),
        "snippet_update": (["id", "name", "keyword", "text"], []), "snippet_remove": (["id"], []),
        "snippet_list": ([], ["keywords", "snippets", "count"]),
        "clip_get": (["id"], ["kind", "text", "formats", "has_image", "has_html", "has_rtf", "source_app"]),
        "clip_delete": (["id"], []), "clip_set_pinned": (["id", "pinned"], []),
        "text_input_set": (["text", "source", "turkish", "not_editable"], []),
        "text_input_clear": ([], []),
        "locale_set": (["time_zone", "hour_cycle"], []),
        "calc_history_delete": (["item_key"], []),
        "calc_history_clear": ([], ["removed"]),
        "clip_clear": (["mode", "before_plus_ms"], ["removed"]),
        "ranking_clear": ([], []), "shortcuts_dangling": ([], ["aliases", "hotkeys"]),
        "index_status": (
            [], ["state", "state_any", "entries", "entries_min", "flags", "cursor", "skipped_total", "skipped_min"]
        ),
        "clip_mirror_cap": (["items"], []), "wait_event": (["kind", "match", "timeout_ms"], []),
        "expect_order": (["events"], []), "mark": ([], []), "expect_no_event": (["kind", "match"], []),
        "expect_events": (["kind", "count", "match"], []),
        "parallel": (["threads", "repeat"], ["all_ok", "ok_total", "allowed_statuses", "final_block_is_newest"]),
        "on_next_event": (["kind", "calls", "then_free"], []), "wait_hook": ([], ["statuses"]),
        "misuse": (["case"], []),
        "fault": (
            ["kind", "sql", "path", "from", "to", "mode", "rows", "text"],
            ["exists", "missing", "matching_files", "rows_on_disk", "unchanged"]
        ),
        "home": (["suggestion_limit", "whats_new", "fill_rows"], ["sections", "titles", "count"]),
        "row_item_key": (["query", "block", "row", "title"], ["key"]),
        "pin_set": (["item_key", "position"], []), "pin_remove": (["item_key"], []), "pin_list": ([], ["keys"]),
        "row_actions": (["query", "block", "row", "title"], ["actions"]), "command_list": ([], ["keys", "count"]),
        "row_action_shortcuts": ([], ["shortcuts"]),
        "index_roots": ([], ["roots"]), "fallback_list": ([], ["fallback_entries"]),
        "fallback_edit": (["item_key", "edit", "position"], []),
        "plugin_install": (["fixture"], []), "plugin_install_box": (["fixture"], []),
        "scripts_install": (["fixture"], []), "plugin_list": ([], ["plugins"]),
        "window_place": (
            ["screens", "window", "token", "command", "layout_id", "entry"], ["screen", "frame", "flags"]
        ),
        "color_picked": (["rgba"], ["action"]),
        "window_command_list": ([], ["keys", "count"]),
        "window_command_add": (["name", "anchor", "width", "height", "offset_x", "offset_y", "as"], []),
        "window_command_update": (["id", "name", "anchor", "width", "height", "offset_x", "offset_y"], []),
        "window_command_remove": (["id"], []),
        "window_layout_save": (["layout_id", "name", "others", "screens", "draft_windows", "as"], ["count"]),
        "window_layout_list": ([], ["names", "count"]),
        "window_layout_remove": (["id"], []),
        "plugin_set_enabled": (["key", "value"], []), "plugin_remove": (["key"], []),
        "suggestion_hide": (["item_key"], []), "suggestion_unhide_all": ([], []),
        "item_disable": (["item_key"], []), "item_enable": (["item_key"], []),
        "disabled_list": ([], ["disabled_entries"]), "root_sources": ([], ["sources"]),
        "query_history": ([], ["texts"]),
        "link_parse": (["url"], ["kind", "scope", "text", "item_key"]),
        "link_item_block": (["item_key", "text"], ["titles", "count", "rows"]),
        "link_for": (["item_key"], ["link"]),
        "ranking_forget": (["item_key"], []),
        "poll_search_until_cancelled": ([], []),
        "processes_set": (["records"], []),
        "open_windows_set": (["records"], []),
        "contacts_set": (["records"], []),
        "reminders_set": (["today", "now_minute", "default_list", "records"], []),
        "app_notes_set": (["today", "now_minute", "default_folder", "records"], []),
        "menu_items_set": (["icon_key", "records"], []),
        "lookup_answer": (["kind", "status", "source", "result", "term", "from_name", "to_name"], []),
        "lookup_clear": ([], []),
        "audio_devices_set": (["records"], []),
        "timer_list": ([], ["timers"]),
        "timer_edit": (["id", "edit"], []),
        "snippet_render": (["text", "utc_offset_s", "words", "unrecorded"], ["text", "cursor_at", "mode"]),
    ]
    static let parallelOps: Set<String> = [
        "search", "keys", "key", "copy", "setting_get", "setting_set", "shortcuts_dangling", "index_status",
        "flush", "snippet_add", "alias_add", "apps_sync", "apps_changed", "files_changed", "index_scan", "activate",
    ]
    static let hookOps: Set<String> = [
        "search", "activate", "setting_get", "setting_set", "flush", "key", "shortcuts_dangling", "index_status",
        "index_scan", "clip_get", "poll_search_until_cancelled",
    ]
}

enum Loader {
    static func isBool(_ v: Any) -> Bool {
        CFGetTypeID(v as CFTypeRef) == CFBooleanGetTypeID()
    }

    static func isInt(_ v: Any) -> Bool {
        guard !isBool(v), let n = v as? NSNumber else { return false }
        return !CFNumberIsFloatType(n)
    }

    /// Duplicate keys, which JSONSerialization silently resolves: a string- and
    /// nesting-aware scan over the raw bytes.
    static func checkDuplicates(_ data: Data, file: String) throws {
        let b = [UInt8](data)
        var stack: [Set<String>?] = []
        var i = 0
        var expectKey = false
        while i < b.count {
            let c = b[i]
            if c == UInt8(ascii: "\"") {
                var j = i + 1
                var raw: [UInt8] = []
                while j < b.count && b[j] != UInt8(ascii: "\"") {
                    if b[j] == UInt8(ascii: "\\") {
                        raw.append(b[j])
                        j += 1
                    }
                    raw.append(b[j])
                    j += 1
                }
                if expectKey, var keys = stack.last ?? nil {
                    let key = String(decoding: raw, as: UTF8.self)
                    if keys.contains(key) {
                        throw fail("\(file): duplicate key \(key)")
                    }
                    keys.insert(key)
                    stack[stack.count - 1] = keys
                    expectKey = false
                }
                i = j + 1
                continue
            }
            switch c {
            case UInt8(ascii: "{"):
                stack.append(Set<String>())
                expectKey = true
            case UInt8(ascii: "["):
                stack.append(nil)
            case UInt8(ascii: "}"), UInt8(ascii: "]"):
                stack.removeLast()
            case UInt8(ascii: ","):
                expectKey = (stack.last ?? nil) != nil
            default:
                break
            }
            i += 1
        }
    }

    static func check(_ value: Any, _ type: FieldType, _ path: String) throws {
        switch type {
        case .string:
            guard value is String, !isBool(value) else { throw fail("\(path): not a string") }
        case .int:
            guard isInt(value) else { throw fail("\(path): not an integer") }
        case .bool:
            guard isBool(value) else { throw fail("\(path): not a bool") }
        case .text:
            if value is String { return }
            guard let o = value as? [String: Any] else { throw fail("\(path): not a text") }
            if o.keys.sorted() == ["hex"] {
                try check(o["hex"] as Any, .string, "\(path).hex")
            } else if o.keys.sorted() == ["repeat", "times"] {
                try check(o["repeat"] as Any, .string, "\(path).repeat")
                try check(o["times"] as Any, .int, "\(path).times")
            } else {
                throw fail("\(path): unknown text form \(o.keys.sorted())")
            }
        case .strings:
            guard let a = value as? [Any] else { throw fail("\(path): not an array") }
            for (i, v) in a.enumerated() { try check(v, .string, "\(path)[\(i)]") }
        case .texts:
            guard let a = value as? [Any] else { throw fail("\(path): not an array") }
            for (i, v) in a.enumerated() { try check(v, .text, "\(path)[\(i)]") }
        case .idref:
            guard isInt(value) || value is String else { throw fail("\(path): not an id") }
        case .decision:
            if value is String { return }
            let kind = (value as? [String: Any])?["kind"] as? String
            let req =
                kind == "expand_template"
                ? ["kind", "erase", "text"]
                : ["kind", "erase", "cursor_back", "mode", "text"]
            try checkObject(
                value, ["kind": .string, "erase": .int, "cursor_back": .int, "mode": .string, "text": .string],
                path, required: req)
        case .ranges:
            guard let a = value as? [[Any]], a.allSatisfy({ $0.count == 2 && $0.allSatisfy(isInt) }) else {
                throw fail("\(path): not [[start, len], …]")
            }
        case .actionRows:
            if let o = value as? [String: Any] {
                try checkObject(
                    o, ["macos": .actionRows, "windows": .actionRows], path, required: ["macos", "windows"])
            } else if let a = value as? [[Any]], a.allSatisfy({ $0.count == 5 && $0.allSatisfy(isInt) }) {
                break
            } else {
                throw fail("\(path): not [[kind, pick, key, modifiers, flags], …]")
            }
        case .pairs:
            guard let a = value as? [[Any]], a.allSatisfy({ $0.count == 2 && $0.allSatisfy { $0 is String } })
            else { throw fail("\(path): not [[a, b], …]") }
        case .sections:
            if let a = value as? [Any] {
                guard a.count == 3 || a.count == 4, a.allSatisfy(isInt) else {
                    throw fail("\(path): not [results, files, fallbacks(, pinned)]")
                }
            } else {
                try checkObject(
                    value, ["flash_rows": .int, "pinned": .int, "suggested": .int, "commands": .int], path)
            }
        case .keyFlags:
            guard let a = value as? [[Any]], a.allSatisfy({ $0.count == 2 && $0[0] is String && isBool($0[1]) })
            else { throw fail("\(path): not [[item_key, hidden], …]") }
        case .pluginRows:
            guard let a = value as? [[Any]],
                a.allSatisfy({ $0.count == 3 && $0[0] is String && $0[1] is String && $0[2] is [String] })
            else { throw fail("\(path): not [[id, state, flags], …]") }
        case .anyArray:
            guard value is [Any] else { throw fail("\(path): not an array") }
        case .statusMap:
            guard let o = value as? [String: Any] else { throw fail("\(path): not an object") }
            for (k, v) in o { try check(v, .strings, "\(path).\(k)") }
        case .object(let schema):
            try checkObject(value, schema, path)
        case .objects(let schema):
            guard let a = value as? [Any] else { throw fail("\(path): not an array") }
            for (i, v) in a.enumerated() { try checkObject(v, schema, "\(path)[\(i)]") }
        case .steps:
            guard let a = value as? [Any] else { throw fail("\(path): not an array") }
            for (i, v) in a.enumerated() { try checkStep(v, "\(path)[\(i)]") }
        case .threads:
            guard let a = value as? [Any] else { throw fail("\(path): not an array") }
            for (t, thread) in a.enumerated() {
                guard let steps = thread as? [Any] else { throw fail("\(path)[\(t)]: not an array") }
                for (i, s) in steps.enumerated() {
                    try checkStep(s, "\(path)[\(t)][\(i)]")
                    if let op = (s as? [String: Any])?["op"] as? String, !Schema.parallelOps.contains(op) {
                        throw fail("\(path)[\(t)][\(i)]: \(op) not allowed in parallel")
                    }
                }
            }
        }
    }

    static func checkObject(
        _ value: Any, _ schema: [String: FieldType], _ path: String, required: [String] = [],
        shallow: Bool = false
    ) throws {
        guard let o = value as? [String: Any] else { throw fail("\(path): not an object") }
        for (k, v) in o {
            guard let t = schema[k] else { throw fail("\(path): unknown field \(k)") }
            if shallow && k == "scenarios" {
                guard v is [Any] else { throw fail("\(path).scenarios: not an array") }
                continue
            }
            try check(v, t, "\(path).\(k)")
        }
        for r in required where o[r] == nil { throw fail("\(path): missing \(r)") }
    }

    static func checkStep(_ value: Any, _ path: String) throws {
        try checkObject(value, Schema.step, path, required: ["op"])
        let s = value as! [String: Any]
        let op = s["op"] as! String
        guard let (fields, expects) = Schema.ops[op] else { throw fail("\(path): unknown op \(op)") }
        let common: Set<String> = ["op", "as", "core", "label", "expect"]
        for k in s.keys where !common.contains(k) && !fields.contains(k) {
            throw fail("\(path): op \(op) takes no field \(k)")
        }
        if let e = s["expect"] as? [String: Any] {
            for k in e.keys where k != "status" && !expects.contains(k) {
                throw fail("\(path): op \(op) takes no expect.\(k)")
            }
        }
        if let calls = s["calls"] as? [[String: Any]] {
            for (i, c) in calls.enumerated() where !Schema.hookOps.contains(c["op"] as? String ?? "") {
                throw fail("\(path).calls[\(i)]: not allowed in a hook")
            }
        }
        if op == "parallel", let threads = s["threads"] as? [[[String: Any]]] {
            let keyed = threads.filter { $0.contains { ["key", "keys"].contains($0["op"] as? String ?? "") } }
            if keyed.count > 1 { throw fail("\(path): key and keys may run on one thread only") }
        }
    }

    static func settleRule(_ s: LoadedScenario) throws {
        var dirty = false
        for (i, st) in s.steps.enumerated() {
            let op = st["op"] as? String ?? ""
            let path = st["path"] as? String ?? ""
            let from = st["from"] as? String ?? ""
            let to = st["to"] as? String ?? ""
            switch op {
            case "write_config": dirty = true
            case "write_file" where path.hasSuffix("config.toml"): dirty = true
            case "remove_path" where path.hasSuffix("config.toml"): dirty = true
            case "rename_path" where from.hasSuffix("config.toml") || to.hasSuffix("config.toml"): dirty = true
            case "wait_event", "config_settle": dirty = false
            case "expect_no_event", "expect_events":
                let kind = st["kind"] as? String ?? ""
                if dirty && ["settings_changed", "error", "shortcuts_dangling_changed"].contains(kind) {
                    throw fail(
                        "\(s.name): step \(i): a no-event check after a config.toml disk op needs a config_settle or wait_event first"
                    )
                }
            default: break
            }
        }
    }

    static func load(_ data: Data, file: String) throws -> LoadedFile {
        try checkDuplicates(data, file: file)
        let json = try JSONSerialization.jsonObject(with: data)
        try checkObject(
            json, ["format": .int, "area": .string, "scenarios": .threads], file,
            required: ["format", "area", "scenarios"], shallow: true)
        let o = json as! [String: Any]
        // Each scenario on its own, so an error names the scenario.
        for s in o["scenarios"] as? [Any] ?? [] {
            let name = (s as? [String: Any])?["name"] as? String ?? "\(file): a scenario"
            try checkObject(s, Schema.scenario, name)
        }
        guard (o["format"] as? Int) == 1 else { throw fail("\(file): format is not 1") }
        let list = o["scenarios"] as! [[String: Any]]
        var out: [LoadedScenario] = []
        for s in list {
            for r in ["name", "doc", "steps"] where s[r] == nil { throw fail("\(file): scenario without \(r)") }
            let name = s["name"] as! String
            let parts = name.split(separator: ".", omittingEmptySubsequences: false)
            let ok =
                parts.count >= 2
                && parts.allSatisfy { p in
                    !p.isEmpty
                        && p.unicodeScalars.allSatisfy {
                            ("a"..."z").contains($0) || ("0"..."9").contains($0) || $0 == "_"
                        }
                }
            if !ok { throw fail("\(file): scenario name \(name) is not dotted lower snake_case") }
            let loaded = LoadedScenario(
                name: name, tree: s["tree"] as? [String: Any],
                configToml: s["config_toml"] as? String, steps: s["steps"] as! [[String: Any]])
            try settleRule(loaded)
            out.append(loaded)
        }
        return LoadedFile(scenarios: out)
    }
}

// MARK: - Recorded events and blocks
