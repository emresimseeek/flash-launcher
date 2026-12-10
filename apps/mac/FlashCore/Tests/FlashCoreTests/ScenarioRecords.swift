import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// The Swift scenario player: it reads tests/scenarios/*.json with the
// same strictness as the Rust player (unknown fields, wrong types and duplicate keys fail the
// load), plays normal steps through the FlashCore wrapper and raw steps through CFlash.

struct Ev: Sendable {
    var kind: String
    var section = ""
    var status: UInt32 = 0
    var message = ""
    var details = ""
    var state = ""
    var flags: Set<String> = []
    var aliases: UInt32 = 0
    var hotkeys: UInt32 = 0
    var claimed = false
}

struct Row: Sendable {
    let title: String
    let subtitle: String
    let kind: UInt16
    let plugin: UInt16
    let accessory: String
    let iconKey: String
    let matches: [[Int]]
}

struct Block: Sendable {
    let queryNo: UInt64
    let blockNo: UInt64
    let rows: [Row]
    // Arrival order across every query of one core label, stamped when the block is queued, so
    // "never after the newer query's block" can be checked after blocks were taken out of order.
    var seq: UInt64 = 0
}

/// The first queued block of a query older than `q` that arrived after `firstSeq`, the arrival of
/// q's first block: an older query must never deliver after a newer one.
func lateOlderBlock(_ blocks: [Block], _ q: UInt64, _ firstSeq: UInt64) -> Block? {
    blocks.first { $0.queryNo < q && $0.seq > firstSeq }
}

let statusNames = [
    "ok", "invalid_argument", "not_found", "permission_denied", "database_busy", "database_corrupt", "io",
    "config_invalid", "cancelled", "timeout", "internal", "database_too_new",
]
let scopeNames = [
    "root", "clipboard", "files", "plugin", "processes", "audio_output", "audio_input", "timers", "text",
    "open_windows", "menu_items", "translate", "define", "calculator", "projects", "obsidian",
]
let recordNames = [
    "app", "file", "command", "clip", "snippet", "calc", "quicklink", "dir", "plugin", "plugin_item", "script",
    "settings_pane", "apple_shortcut", "process", "audio_device", "timer", "text_action", "color", "generator",
    "window", "menu_item", "lookup", "project", "note",
]

func scopeNumber(_ name: String) -> UInt32? {
    if name == "contacts" { return 41 }
    if name == "reminders" { return 42 }
    if name == "reminder_add" { return 43 }
    if name == "app_notes" { return 44 }
    if name == "app_note_create" { return 45 }
    if name == "emoji" { return 46 }
    if name == "downloads" { return 47 }
    if name == "recent_files" { return 48 }
    if name == "flash_notes" { return 49 }
    if name == "flash_tasks" { return 50 }
    if name == "folder_browse" { return 51 }
    if name == "large_files" { return 52 }
    if name == "git_repos" { return 53 }
    if name == "ssh_hosts" { return 54 }
    if name == "dev_tester" { return 55 }
    return scopeNames.firstIndex(of: name).map { UInt32($0) }
}

func recordKindName(_ kind: UInt16) -> String {
    if kind == 44 { return "contact" }
    if kind == 45 { return "reminder" }
    if kind == 46 { return "app_note" }
    if kind == 47 { return "emoji" }
    if kind == 48 { return "bang" }
    if kind == 49 { return "flash_note" }
    if kind == 50 { return "flash_task" }
    if kind == 51 { return "git_repo" }
    if kind == 52 { return "ssh_host" }
    if kind == 53 { return "dev_tester" }
    let idx = Int(kind)
    return idx < recordNames.count ? recordNames[idx] : "unknown_\(kind)"
}
let eventNames = [
    "results", "results_stale", "settings_changed", "error", "index_progress", "shortcuts_dangling_changed",
    "account_changed",
]

func statusName(_ s: UInt32) -> String { s < statusNames.count ? statusNames[Int(s)] : "unknown" }

func flagNames(_ f: UInt32) -> Set<String> {
    var out: Set<String> = []
    if f & UInt32(FLASH_INDEX_FLAG_STALE) != 0 { out.insert("stale") }
    if f & UInt32(FLASH_INDEX_FLAG_DISCARDED) != 0 { out.insert("discarded") }
    if f & UInt32(FLASH_INDEX_FLAG_TRUNCATED) != 0 { out.insert("truncated") }
    if f & UInt32(FLASH_INDEX_FLAG_UNREACHABLE) != 0 { out.insert("unreachable") }
    return out
}

func stateName(_ s: UInt32) -> String { ["loading", "empty", "scanning", "ready"][Int(min(s, 3))] }

/// Same strings by UTF-8 bytes, never by canonical equivalence.
func same(_ a: String, _ b: String) -> Bool { Array(a.utf8) == Array(b.utf8) }

func copyRows(_ block: ResultBlock) throws -> Block {
    guard block.layoutVersion == 2 else { throw fail("block layout_version \(block.layoutVersion)") }
    var rows: [Row] = []
    for i in 0..<block.count {
        let r = try block.record(at: i)
        let units = r.title.utf16.count
        var last = 0
        for (s, l) in r.matches {
            if Int(s) < last || Int(s) + Int(l) > units { throw fail("match range outside its title") }
            last = Int(s) + Int(l)
        }
        rows.append(
            Row(
                title: r.title, subtitle: r.subtitle, kind: r.kind, plugin: r.plugin, accessory: r.accessory,
                iconKey: r.iconKey, matches: r.matches.map { [Int($0.0), Int($0.1)] }))
    }
    return Block(queryNo: block.queryNo, blockNo: block.blockNo, rows: rows)
}

/// Copies a raw block in place and frees it (raw cores).
func copyRawBlock(_ header: UnsafeMutablePointer<FlashResultHeader>) throws -> Block {
    defer { flash_results_free(header) }
    let h = header.pointee
    guard h.layout_version == 2 else { throw fail("block layout_version \(h.layout_version)") }
    let base = UnsafeRawPointer(header)
    let bytes = UnsafeBufferPointer(start: base.assumingMemoryBound(to: UInt8.self), count: Int(h.total_len))
    let recSize = MemoryLayout<FlashResultRecord>.size
    guard 32 + recSize * Int(h.item_count) <= Int(h.text_offset) else { throw fail("records past the text area") }
    func text(_ r: FlashTextRef) throws -> [UInt8] {
        let start = Int(h.text_offset) + Int(r.offset)
        guard start + Int(r.len) <= bytes.count else { throw fail("text ref past total_len") }
        return Array(bytes[start..<(start + Int(r.len))])
    }
    var rows: [Row] = []
    for i in 0..<Int(h.item_count) {
        let r = base.loadUnaligned(fromByteOffset: 32 + i * recSize, as: FlashResultRecord.self)
        let m = try text(r.matches)
        var matches: [[Int]] = []
        var j = 0
        while j + 3 < m.count {
            matches.append([Int(m[j]) | Int(m[j + 1]) << 8, Int(m[j + 2]) | Int(m[j + 3]) << 8])
            j += 4
        }
        func s(_ r: FlashTextRef) throws -> String {
            guard let v = String(validating: try text(r), as: UTF8.self) else { throw fail("text not UTF-8") }
            return v
        }
        rows.append(
            Row(
                title: try s(r.title), subtitle: try s(r.subtitle), kind: r.kind, plugin: r.plugin,
                accessory: try s(r.accessory), iconKey: try s(r.icon_key), matches: matches))
    }
    return Block(queryNo: h.query_no, blockNo: h.block_no, rows: rows)
}

// MARK: - Raw cores: the player's own C callback, so a hook runs inside it

enum HookCall: Sendable {
    case search([UInt8])
    case activateRow0
    case settingGet([UInt8])
    case settingSet([UInt8], [UInt8])
    case flush(UInt32)
    case key(UInt32)
    case dangling, indexStatus, indexScan
    case clipGet([UInt8])
    case pollUntilCancelled
}

struct RawState: Sendable {
    var events: [Ev] = []
    var blocks: [Block] = []
    var nextSeq: UInt64 = 0
    var problems: [String] = []
    var hookKind: UInt32?
    var hookCalls: [HookCall] = []
    var hookStarted = false
    var hookStatuses: [String]?
    var core: UInt = 0
}

final class RawRecorder: Sendable {
    let state = Mutex(RawState())
    let callbacks = Atomic<Int>(0)
    let wake: @Sendable () -> Void

    init(wake: @escaping @Sendable () -> Void) { self.wake = wake }
}

/// Contract breaks of `*out_err` found on raw calls. Kept, never thrown, because hooks make
/// raw calls inside the C callback; the player fails the step that follows.
let errContractProblems = Mutex<[String]>([])

/// `*out_err` is non-NULL with a matching kind after a failed call and NULL after a
/// successful one. Frees the error.
func errDone(_ what: String, _ status: UInt32, _ err: UnsafeMutablePointer<CFlash.FlashError>?) {
    var problem: String?
    if status == FLASH_STATUS_OK.rawValue {
        if err != nil { problem = "\(what): ok but *out_err is not NULL" }
    } else if let err {
        if err.pointee.kind != status {
            problem = "\(what): error kind \(err.pointee.kind) does not match status \(statusName(status))"
        }
    } else {
        problem = "\(what): \(statusName(status)) without an error object"
    }
    if let problem { errContractProblems.withLock { $0.append(problem) } }
    flash_error_free(err)
}

func strArg(_ bytes: [UInt8], _ body: (UnsafePointer<UInt8>?, Int) -> UInt32) -> UInt32 {
    bytes.withUnsafeBufferPointer { body($0.baseAddress, $0.count) }
}

func runHook(_ core: OpaquePointer, _ calls: [HookCall], _ block: Block?) -> [String] {
    calls.map { call -> String in
        var err: UnsafeMutablePointer<CFlash.FlashError>?
        let status: UInt32
        switch call {
        case .search(let t):
            status = t.withUnsafeBufferPointer { b in
                var req = FlashSearchRequest(
                    struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
                    text: FlashStr(ptr: b.baseAddress, len: b.count), scope: 0, limit: 0, offset: 0,
                    plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                    filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
                var q: UInt64 = 0
                return flash_search(core, &req, &q, &err)
            }
        case .activateRow0:
            var action = CFlash.FlashAction()
            status = flash_activate(core, block?.queryNo ?? 0, block?.blockNo ?? 0, 0, 0, &action, &err)
            flash_string_free(action.arg)
        case .settingGet(let k):
            var out = FlashStr(ptr: nil, len: 0)
            status = strArg(k) { flash_setting_get(core, $0, $1, &out, &err) }
            flash_string_free(out)
        case .settingSet(let k, let v):
            status = strArg(k) { kp, kl in strArg(v) { flash_setting_set(core, kp, kl, $0, $1, &err) } }
        case .flush(let ms): status = flash_core_flush(core, ms, &err)
        case .key(let ch):
            var d = FlashKeyDecision()
            status = flash_key_typed(core, FLASH_KEY_KIND_CHAR.rawValue, ch, &d, &err)
        case .dangling:
            var a: UInt32 = 0
            var h: UInt32 = 0
            status = flash_shortcuts_dangling(core, &a, &h, &err)
        case .indexStatus:
            var s = FlashIndexStatus()
            status = flash_index_status(core, &s, UInt32(MemoryLayout<FlashIndexStatus>.size), &err)
        case .indexScan: status = flash_index_scan(core, &err)
        case .clipGet(let id):
            var list: UnsafeMutablePointer<FlashListHeader>?
            status = strArg(id) { flash_clip_get(core, $0, $1, &list, &err) }
            flash_list_free(list)
        case .pollUntilCancelled:
            let deadline = Date().addingTimeInterval(2)
            var last: UInt32 = FLASH_STATUS_TIMEOUT.rawValue
            while Date() < deadline {
                var e2: UnsafeMutablePointer<CFlash.FlashError>?
                let a: [UInt8] = [UInt8(ascii: "a")]
                let st = a.withUnsafeBufferPointer { b in
                    var req = FlashSearchRequest(
                        struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
                        text: FlashStr(ptr: b.baseAddress, len: b.count), scope: 0, limit: 0, offset: 0,
                        plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                        filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
                    var q: UInt64 = 0
                    return flash_search(core, &req, &q, &e2)
                }
                errDone("flash_search", st, e2)
                if st == FLASH_STATUS_CANCELLED.rawValue {
                    last = st
                    break
                }
            }
            status = last
        }
        // The poll's status is its own summary, with no error object behind it.
        if case .pollUntilCancelled = call { flash_error_free(err) } else { errDone("hook call", status, err) }
        return statusName(status)
    }
}

let rawCallback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void = {
    ctx, kind, payload in
    guard let ctx else { return }
    let rec = Unmanaged<RawRecorder>.fromOpaque(ctx).takeUnretainedValue()
    rec.callbacks.add(1, ordering: .sequentiallyConsistent)
    var ev: Ev?
    var block: Block?
    switch kind {
    case FLASH_EVENT_KIND_RESULTS.rawValue:
        guard let payload else { return }
        do {
            block = try copyRawBlock(
                UnsafeMutablePointer(mutating: payload.assumingMemoryBound(to: FlashResultHeader.self)))
        } catch {
            rec.state.withLock { $0.problems.append("\(error)") }
        }
    case FLASH_EVENT_KIND_RESULTS_STALE.rawValue: ev = Ev(kind: "results_stale")
    case FLASH_EVENT_KIND_SETTINGS_CHANGED.rawValue:
        ev = Ev(kind: "settings_changed", section: string(payload!.assumingMemoryBound(to: FlashStr.self).pointee))
    case FLASH_EVENT_KIND_ERROR.rawValue:
        let e = payload!.assumingMemoryBound(to: CFlash.FlashError.self).pointee
        ev = Ev(kind: "error", status: e.kind, message: string(e.message), details: string(e.details))
    case FLASH_EVENT_KIND_INDEX_PROGRESS.rawValue:
        let s = payload!.assumingMemoryBound(to: FlashIndexStatus.self).pointee
        ev = Ev(kind: "index_progress", state: stateName(s.state), flags: flagNames(s.flags))
    case FLASH_EVENT_KIND_SHORTCUTS_DANGLING_CHANGED.rawValue:
        let d = payload!.assumingMemoryBound(to: FlashShortcutsDangling.self).pointee
        ev = Ev(kind: "shortcuts_dangling_changed", aliases: d.aliases, hotkeys: d.hotkeys)
    case FLASH_EVENT_KIND_ACCOUNT_CHANGED.rawValue:
        ev = Ev(kind: "account_changed")
    default:
        // An unknown kind's payload has an unknown owner: neither read nor freed.
        return
    }
    let hook: (UInt, [HookCall])? = rec.state.withLock { st in
        guard st.hookKind == kind else { return nil }
        st.hookKind = nil
        st.hookStarted = true
        return (st.core, st.hookCalls)
    }
    if let (core, calls) = hook, let handle = OpaquePointer(bitPattern: core) {
        rec.wake()
        let statuses = runHook(handle, calls, block)
        rec.state.withLock { $0.hookStatuses = statuses }
    }
    rec.state.withLock { st in
        if var block {
            st.nextSeq += 1
            block.seq = st.nextSeq
            st.blocks.append(block)
        }
        if let ev { st.events.append(ev) }
    }
    rec.wake()
}

// MARK: - The player

final class WeakPlayer: @unchecked Sendable {
    weak var player: ScenarioPlayer?
}

func accountStateName(_ state: AccountState) -> String {
    switch state {
    case .signedOut: "signed_out"
    case .starting: "starting"
    case .awaitingApproval: "awaiting_approval"
    case .signedIn: "signed_in"
    case .signingOut: "signing_out"
    }
}

func accountReasonName(_ reason: AccountReason) -> String {
    switch reason {
    case .none: "none"
    case .offline: "offline"
    case .proxy: "proxy"
    case .proxyAutoUnsupported: "proxy_auto_unsupported"
    case .tls: "tls"
    case .declined: "declined"
    case .codeExpired: "code_expired"
    case .sessionEnded: "session_ended"
    case .secretStore: "secret_store"
    case .server: "server"
    case .rateLimited: "rate_limited"
    case .signOutUnreached: "sign_out_unreached"
    }
}

func accountFlagNames(_ flags: AccountFlags) -> [String] {
    let table: [(AccountFlags, String)] = [
        (.server, "server"),
        (.developmentServer, "development_server"),
        (.stale, "stale"),
        (.twoFactor, "two_factor"),
        (.deletionPending, "deletion_pending"),
        (.recoveryWaiting, "recovery_waiting"),
        (.recoveryDue, "recovery_due"),
        (.emailChangeOpen, "email_change_open"),
    ]
    return table.compactMap { flags.contains($0.0) ? $0.1 : nil }
}

enum Bound {
    case query(label: Int, queryNo: UInt64, blocks: [Block])
    case text(String)
    case int(Int64)
    case pos(Int)
}

func withArrayOfBuffers<R>(_ list: [[UInt8]], _ body: ([FlashStr]) -> R) -> R {
    var copies = list.map { b -> UnsafeMutableBufferPointer<UInt8> in
        let p = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: max(b.count, 1))
        _ = p.initialize(from: b)
        return p
    }
    defer { for p in copies { p.deallocate() } }
    let strs = zip(copies.indices, list).map { i, b in FlashStr(ptr: UnsafePointer(copies[i].baseAddress), len: b.count)
    }
    copies = copies.map { $0 }
    return body(strs)
}

let pngFixture: [UInt8] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x7e, 0x9b,
    0x55, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00,
    0x02, 0x00, 0x01, 0xe5, 0x27, 0xde, 0xfc, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
]
