import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// The Swift scenario player: it reads tests/scenarios/*.json with the
// same strictness as the Rust player (unknown fields, wrong types and duplicate keys fail the
// load), plays normal steps through the FlashCore wrapper and raw steps through CFlash.

final class ScenarioHostServices: CoreHostServices {
    private let state = Mutex<(secrets: [String: Data], calls: Int)>(([:], 0))

    func put(key: String, value: Data) {
        state.withLock { $0.secrets[key] = value }
    }

    var callCount: Int {
        state.withLock { $0.calls }
    }

    func readSecret(key: String) throws(HostError) -> Data? {
        state.withLock { st in
            st.calls += 1
            return st.secrets[key]
        }
    }

    func writeSecret(key: String, value: Data) throws(HostError) {
        state.withLock { st in
            st.calls += 1
            st.secrets[key] = value
        }
    }

    func deleteSecret(key: String) throws(HostError) {
        state.withLock { st in
            st.calls += 1
            st.secrets.removeValue(forKey: key)
        }
    }

    func readProxySettings() throws(HostError) -> String {
        state.withLock { st in
            st.calls += 1
            return ""
        }
    }
}

/// Plays one scenario; `@MainActor` because the wrapper delivers its events there.
@MainActor
final class ScenarioPlayer {
    let scenario: LoadedScenario
    let scratch: Scratch
    let root: URL
    let data: [URL]
    var cores: [Core?] = [nil, nil]
    var raw: [OpaquePointer?] = [nil, nil]
    let rawMode: Bool
    var recorders: [RawRecorder] = []
    var events: [[Ev]] = [[], []]
    var blocks: [[Block]] = [[], []]
    var nextSeq: [UInt64] = [0, 0]
    var marks = [0, 0]
    var bound: [String: Bound] = [:]
    var separator: [String?] = [nil, nil]
    /// The `FlashConfig.flags` and `flags2` each core was started with, which `restart` keeps.
    var coreFlags: [UInt64] = [0, 0]
    var coreFlags2: [UInt64] = [0, 0]
    var randomKeys: [[UInt8]] = [[], []]
    var hostServicesOn: [Bool] = [false, false]
    let hostServices: [ScenarioHostServices] = [ScenarioHostServices(), ScenarioHostServices()]
    var afterFree: [Int?] = [nil, nil]
    var unchecked: (Int, UInt64)?
    // After a `parallel` step: no block of a query below this one may arrive any more.
    var floor: (Int, UInt64)?
    let now0 = Int64(Date().timeIntervalSince1970 * 1000)
    var clock: Int64 = 0
    var problems: [String] = []
    private var waiters: [CheckedContinuation<Void, Never>] = []
    let weak = WeakPlayer()

    init(_ scenario: LoadedScenario) {
        self.scenario = scenario
        scratch = Scratch("scenario-" + scenario.name.replacingOccurrences(of: ".", with: "-"))
        root = scratch.url.appending(path: "root")
        data = [scratch.url.appending(path: "data"), scratch.url.appending(path: "data_b")]
        rawMode =
            scenario.steps.contains { ($0["op"] as? String) == "on_next_event" }
            || ["shutdown.free_during_scan", "shutdown.no_event_after_free"].contains(scenario.name)
        weak.player = self
        let w = weak
        recorders = (0..<2).map { _ in
            RawRecorder(wake: {
                DispatchQueue.main.async { MainActor.assumeIsolated { w.player?.signal() } }
            })
        }
    }

    func signal() {
        let w = waiters
        waiters = []
        for c in w { c.resume() }
    }

    /// Waits for `ready` to give a value; wakes on every event and once at the deadline.
    func wait<T>(_ seconds: Double, _ what: String, _ ready: () -> T?) async throws -> T {
        let deadline = Date().addingTimeInterval(seconds)
        while true {
            if let v = ready() { return v }
            let left = deadline.timeIntervalSinceNow
            if left <= 0 { throw fail("timed out waiting for \(what)") }
            let w = weak
            let timer = Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(Int(left * 1000) + 1))
                w.player?.signal()
            }
            await withCheckedContinuation { waiters.append($0) }
            timer.cancel()
        }
    }

    // MARK: values

    var vars: [String: String] {
        ["data": data[0].path, "data_b": data[1].path, "root": root.path, "sep": "/"]
    }

    func expand(_ text: String, rep: Int? = nil) throws -> String {
        var out = ""
        var rest = Substring(text)
        while let at = rest.firstIndex(of: "$") {
            out += rest[..<at]
            var tail = rest[rest.index(after: at)...]
            if tail.first == "{" {
                tail = tail.dropFirst()
                guard let end = tail.firstIndex(of: "}") else { throw fail("unclosed placeholder in \(text)") }
                let name = String(tail[..<end])
                if name == "rep", let rep {
                    out += String(rep)
                } else if let v = vars[name] {
                    out += v
                } else {
                    throw fail("unknown placeholder ${\(name)}")
                }
                rest = tail[tail.index(after: end)...]
            } else {
                let name = tail.prefix { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }
                if name.isEmpty {
                    out += "$"
                    rest = tail
                    continue
                }
                switch bound[String(name)] {
                case .text(let t): out += t
                case .int(let i): out += String(i)
                default: throw fail("unknown bound name $\(name)")
                }
                rest = tail.dropFirst(name.count)
            }
        }
        out += rest
        return out
    }

    func bytes(_ v: Any?, rep: Int? = nil) throws -> [UInt8] {
        if let s = v as? String { return Array(try expand(s, rep: rep).utf8) }
        if let o = v as? [String: Any], let h = o["hex"] as? String {
            var out: [UInt8] = []
            var i = h.startIndex
            while i < h.endIndex {
                let j = h.index(i, offsetBy: 2)
                guard let b = UInt8(h[i..<j], radix: 16) else { throw fail("bad hex \(h)") }
                out.append(b)
                i = j
            }
            return out
        }
        if let o = v as? [String: Any], let r = o["repeat"] as? String, let n = o["times"] as? Int {
            return Array(String(repeating: try expand(r, rep: rep), count: n).utf8)
        }
        if v == nil { return [] }
        throw fail("not a text: \(String(describing: v))")
    }

    func isHex(_ v: Any?) -> Bool { (v as? [String: Any])?["hex"] != nil }

    func str(_ v: Any?, rep: Int? = nil) throws -> String {
        let b = try bytes(v, rep: rep)
        guard let s = String(validating: b, as: UTF8.self) else { throw fail("text is not UTF-8") }
        return s
    }

    func path(_ p: String) throws -> URL {
        let e = try expand(p)
        return e.hasPrefix("/") ? URL(filePath: e) : root.appending(path: e)
    }

    // POSIX only, on the exact bytes: no FileManager path APIs for scenario names.
    func mkdirs(_ path: String) throws {
        var current = ""
        for part in path.split(separator: "/", omittingEmptySubsequences: true) {
            current += "/" + part
            _ = current.withCString { mkdir($0, 0o755) }
        }
    }

    func writeFile(_ path: String, _ bytes: [UInt8]) throws {
        try mkdirs((path as NSString).deletingLastPathComponent)
        let tmp = path + ".scenario-tmp"
        let fd = tmp.withCString { open($0, O_CREAT | O_TRUNC | O_WRONLY, 0o644) }
        guard fd >= 0 else { throw fail("cannot write \(path)") }
        _ = bytes.withUnsafeBufferPointer { write(fd, $0.baseAddress, $0.count) }
        close(fd)
        guard tmp.withCString({ t in path.withCString { rename(t, $0) } }) == 0 else {
            throw fail("cannot rename to \(path)")
        }
    }

    func removeTree(_ path: String) {
        var st = stat()
        guard lstat(path, &st) == 0 else { return }
        if st.st_mode & S_IFMT == S_IFDIR {
            if let entries = try? FileManager.default.contentsOfDirectory(atPath: path) {
                for e in entries { removeTree(path + "/" + e) }
            }
            _ = path.withCString { rmdir($0) }
        } else {
            _ = path.withCString { unlink($0) }
        }
    }

    func withRoots(_ toml: String) throws -> String {
        var text = try expand(toml)
        if !text.split(separator: "\n", omittingEmptySubsequences: false).contains(where: {
            $0.trimmingCharacters(in: .whitespaces).hasPrefix("[files]")
        }) {
            if !text.isEmpty && !text.hasSuffix("\n") { text += "\n" }
            text += "[files]\nroots = [\"\(root.path)\"]\n"
        }
        return text
    }

    func writeConfig(_ toml: String, label: Int = 0) throws {
        try writeFile(data[label].path + "/config.toml", Array(try withRoots(toml).utf8))
    }

    // MARK: play

    func play() async throws {
        defer { cleanup() }
        // A break left by an earlier scenario that failed first is not this one's.
        errContractProblems.withLock { $0.removeAll() }
        try layOut()
        let started = Date()
        for (i, step) in scenario.steps.enumerated() {
            if Date().timeIntervalSince(started) > 60 { throw fail("step \(i): past the 60 s cap") }
            do {
                try await run(step, rep: nil)
                let contract = errContractProblems.withLock { p in
                    defer { p.removeAll() }
                    return p.first
                }
                if let p = problems.first ?? recorders.flatMap({ r in r.state.withLock { $0.problems } }).first
                    ?? contract
                {
                    throw fail(p)
                }
            } catch {
                throw fail("step \(i) (\(step["op"] as? String ?? "?")): \(error)")
            }
        }
        try checkExtraBlock()
        for l in 0..<2 { try checkAfterFree(l) }
    }

    func cleanup() {
        cores = [nil, nil]
        for l in 0..<2 {
            if let h = raw[l] {
                flash_core_free(h)
                raw[l] = nil
            }
        }
    }

    func layOut() throws {
        for d in [root, data[0], data[1]] { try mkdirs(d.path) }
        if let tree = scenario.tree {
            for f in tree["files"] as? [String] ?? [] { try writeFile(root.path + "/" + f, []) }
            for d in tree["dirs"] as? [String] ?? [] { try mkdirs(root.path + "/" + d) }
            for p in tree["packages"] as? [String] ?? [] { try writeFile(root.path + "/" + p + "/Info.plist", []) }
            if let g = tree["generate"] as? [String: Any], let dirs = g["dirs"] as? Int,
                let per = g["files_per_dir"] as? Int
            {
                for d in 0..<dirs {
                    let dir = root.path + String(format: "/d%04d", d)
                    try mkdirs(dir)
                    for f in 0..<per {
                        let p = dir + String(format: "/f%05d.txt", f)
                        let fd = p.withCString { open($0, O_CREAT | O_WRONLY, 0o644) }
                        if fd >= 0 { close(fd) }
                    }
                }
            }
        }
        try writeConfig("", label: 1)
        try writeConfig(scenario.configToml ?? "")
    }

    func label(_ step: [String: Any]) throws -> Int {
        switch step["core"] as? String {
        case nil, "a": return 0
        case "b": return 1
        case let other: throw fail("unknown core label \(other ?? "")")
        }
    }

    func core(_ l: Int) throws -> Core {
        guard let c = cores[l] else { throw fail("core \(l == 0 ? "a" : "b") is not running") }
        return c
    }

    func handle(_ l: Int) throws -> OpaquePointer {
        if rawMode {
            guard let h = raw[l] else { throw fail("raw core is not running") }
            return h
        }
        return try core(l).handle
    }

    func wantStatus(_ step: [String: Any]) throws -> [String] {
        let e = step["expect"] as? [String: Any]
        if let any = e?["status_any"] as? [String] { return any }
        return [e?["status"] as? String ?? "ok"]
    }

    /// Runs a wrapper call and returns its status name.
    func call(_ body: () throws -> Void) -> String {
        do {
            try body()
            return "ok"
        } catch let e as FlashCore.FlashError {
            return statusNames[Int(e.kind.rawValue)]
        } catch {
            return "error: \(error)"
        }
    }

    func checkStatus(_ step: [String: Any], _ got: String) throws {
        let want = try wantStatus(step)
        if !want.contains(got) {
            throw fail("\(step["op"] as? String ?? "?"): status \(got), expected \(want.joined(separator: "|"))")
        }
    }

    func eq<T: Equatable>(_ what: String, _ got: T, _ want: T) throws {
        if got != want { throw fail("\(what): got \(got), expected \(want)") }
    }

    func eqs(_ what: String, _ got: String, _ want: String) throws {
        if !same(got, want) { throw fail("\(what): got \(got), expected \(want)") }
    }

    /// A shortcut back as the record's `[key, modifiers]` numbers.
    static func numbers(_ shortcut: Shortcut) -> [Int] {
        let action = RowAction(kind: .activate, shortcut: shortcut, title: "")
        return Array(numbers(action)[2...3])
    }

    /// A row action back as the record's numbers, so the scenario compares no per-OS words.
    static func numbers(_ action: RowAction) -> [Int] {
        let key: Int
        switch action.shortcut?.key {
        case nil: key = 0
        case .enter: key = Int(FLASH_SHORTCUT_KEY_ENTER.rawValue)
        case .backspace: key = Int(FLASH_SHORTCUT_KEY_BACKSPACE.rawValue)
        case .arrowUp: key = Int(FLASH_SHORTCUT_KEY_ARROW_UP.rawValue)
        case .arrowDown: key = Int(FLASH_SHORTCUT_KEY_ARROW_DOWN.rawValue)
        case .arrowLeft: key = Int(FLASH_SHORTCUT_KEY_ARROW_LEFT.rawValue)
        case .arrowRight: key = Int(FLASH_SHORTCUT_KEY_ARROW_RIGHT.rawValue)
        case .bracketLeft: key = Int(FLASH_SHORTCUT_KEY_BRACKET_LEFT.rawValue)
        case .bracketRight: key = Int(FLASH_SHORTCUT_KEY_BRACKET_RIGHT.rawValue)
        case .tab: key = Int(FLASH_SHORTCUT_KEY_TAB.rawValue)
        case .space: key = Int(FLASH_SHORTCUT_KEY_SPACE.rawValue)
        case .letter(let letter): key = Int(letter.asciiValue ?? 0)
        case .digit(let digit): key = Int(UInt8(ascii: "0")) + Int(digit)
        case .function(let n): key = Int(FLASH_SHORTCUT_KEY_F1) + Int(n) - 1
        }
        var mods = 0
        if action.shortcut?.hasPrimary == true { mods |= Int(FLASH_SHORTCUT_MOD_PRIMARY) }
        if action.shortcut?.hasShift == true { mods |= Int(FLASH_SHORTCUT_MOD_SHIFT) }
        if action.shortcut?.hasAlt == true { mods |= Int(FLASH_SHORTCUT_MOD_ALT) }
        if action.shortcut?.hasControl == true { mods |= Int(FLASH_SHORTCUT_MOD_CONTROL) }
        var flags = action.namesFrontApp ? Int(FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP) : 0
        if action.isDestructive { flags |= Int(FLASH_ROW_ACTION_FLAG_DESTRUCTIVE) }
        if action.whileRunning { flags |= Int(FLASH_ROW_ACTION_FLAG_WHILE_RUNNING) }
        return [Int(action.kind.rawValue), Int(action.pick.rawValue), key, mods, flags]
    }

    func bind(_ step: [String: Any], _ value: Bound) {
        if let name = step["as"] as? String { bound[name] = value }
    }

    func id(_ v: Any?) throws -> Int64 {
        if let n = v as? Int { return Int64(n) }
        if let s = v as? String {
            if case .int(let i) = bound[String(s.drop { $0 == "$" })] { return i }
        }
        throw fail("not an id: \(String(describing: v))")
    }

    // MARK: events

    func allEvents(_ l: Int) -> [Ev] {
        rawMode ? recorders[l].state.withLock { $0.events } : events[l]
    }

    func claim(_ l: Int, _ i: Int) {
        if rawMode {
            recorders[l].state.withLock { $0.events[i].claimed = true }
        } else {
            events[l][i].claimed = true
        }
    }

    func matches(_ ev: Ev, _ kind: String, _ m: [String: Any]?) throws -> Bool {
        guard ev.kind == kind else { return false }
        guard let m else { return true }
        if let s = m["section"] as? String, !same(ev.section, s) { return false }
        if let s = m["status"] as? String, statusName(ev.status) != s { return false }
        if let s = m["message_contains"] as? String, !ev.message.contains(try expand(s)) { return false }
        if let s = m["details_contains"] as? String, !ev.details.contains(try expand(s)) { return false }
        if let s = m["state"] as? String, ev.state != s { return false }
        if let f = m["flags"] as? [String], ev.flags != Set(f) { return false }
        if let a = m["aliases"] as? Int, ev.aliases != UInt32(a) { return false }
        if let h = m["hotkeys"] as? Int, ev.hotkeys != UInt32(h) { return false }
        return true
    }

    func waitEvent(_ l: Int, _ kind: String, _ m: [String: Any]?, timeout: Double) async throws -> Int {
        guard eventNames.contains(kind) else { throw fail("unknown event kind \(kind)") }
        let from = marks[l]
        let at: Int = try await wait(timeout, "\(kind) event \(String(describing: m))") {
            let all = allEvents(l)
            for i in from..<all.count where !all[i].claimed {
                if (try? matches(all[i], kind, m)) == true { return i }
            }
            return nil
        }
        claim(l, at)
        return at
    }

    func unclaimed(_ l: Int, _ kind: String, _ m: [String: Any]?) throws -> Int {
        let all = allEvents(l)
        return try all[marks[l]...].filter { try !$0.claimed && matches($0, kind, m) }.count
    }

    // MARK: blocks

    func queuedBlocks(_ l: Int) -> [Block] {
        rawMode ? recorders[l].state.withLock { $0.blocks } : blocks[l]
    }

    func removeBlocks(_ l: Int, _ keep: (Block) -> Bool) {
        if rawMode {
            recorders[l].state.withLock { $0.blocks.removeAll { !keep($0) } }
        } else {
            blocks[l].removeAll { !keep($0) }
        }
    }

    /// Removes every block `keep` refuses and returns the first older block that arrived after
    /// `firstSeq`, in one step, so no block lands unseen between the check and the drop.
    func checkThenRemove(_ l: Int, _ q: UInt64, _ firstSeq: UInt64, keep: (Block) -> Bool) -> Block? {
        if rawMode {
            return recorders[l].state.withLock { st in
                let late = lateOlderBlock(st.blocks, q, firstSeq)
                st.blocks.removeAll { !keep($0) }
                return late
            }
        }
        let late = lateOlderBlock(blocks[l], q, firstSeq)
        blocks[l].removeAll { !keep($0) }
        return late
    }

    /// Waits for `n` blocks of `q`, each with a higher block number, then checks and drops the
    /// older queries' blocks.
    func takeBlocks(_ l: Int, _ q: UInt64, _ n: Int) async throws -> [Block] {
        var out: [Block] = []
        while out.count < n {
            let b: Block = try await wait(10, "block \(out.count + 1) of \(n) for query \(q)") {
                queuedBlocks(l).first { b in b.queryNo == q && !out.contains { o in o.blockNo == b.blockNo } }
            }
            removeBlocks(l) { !($0.queryNo == q && $0.blockNo == b.blockNo) }
            if let last = out.last, last.blockNo >= b.blockNo { throw fail("block_no did not increase") }
            out.append(b)
        }
        if let late = checkThenRemove(l, q, out[0].seq, keep: { $0.queryNo >= q }) {
            throw fail("a block of the superseded query \(late.queryNo) arrived after query \(q)'s")
        }
        return out
    }

    func checkExtraBlock() throws {
        if let (l, q) = floor {
            floor = nil
            if let old = queuedBlocks(l).first(where: { $0.queryNo < q }) {
                throw fail("a block of query \(old.queryNo) arrived after the newest query \(q)'s")
            }
        }
        guard let (l, q) = unchecked else { return }
        unchecked = nil
        let queued = queuedBlocks(l)
        if queued.contains(where: { $0.queryNo == q }) { throw fail("unexpected block for query \(q)") }
        if let old = queued.first(where: { $0.queryNo < q }) {
            throw fail("a block of the superseded query \(old.queryNo) arrived after query \(q)'s")
        }
    }

    func rawSearch(_ h: OpaquePointer, _ text: [UInt8], scope: UInt32 = 0, limit: UInt32 = 0, offset: UInt32 = 0)
        -> (String, UInt64)
    {
        // 0xAA bytes, so a failed call that leaves the out unwritten is caught.
        var q: UInt64 = 0xAAAA_AAAA_AAAA_AAAA
        var err: UnsafeMutablePointer<CFlash.FlashError>?
        let st = text.withUnsafeBufferPointer { b in
            var req = FlashSearchRequest(
                struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
                text: FlashStr(ptr: b.baseAddress, len: b.count), scope: scope, limit: limit, offset: offset,
                plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
            return flash_search(h, &req, &q, &err)
        }
        errDone("flash_search", st, err)
        if st != FLASH_STATUS_OK.rawValue && q != 0 {
            errContractProblems.withLock { $0.append("flash_search: failed but *out_query_no is \(q), not 0") }
        }
        return (statusName(st), q)
    }

    func searchNo(
        _ l: Int, _ text: String, scope: UInt32, limit: UInt32 = 0, offset: UInt32 = 0, plugin: String = "",
        clipKinds: ClipKinds = []
    ) throws -> (String, UInt64) {
        if rawMode { return rawSearch(try handle(l), Array(text.utf8), scope: scope, limit: limit, offset: offset) }
        var q: UInt64 = 0
        let st = call {
            q = try core(l).search(
                text, scope: SearchScope(rawValue: scope)!, limit: limit, offset: offset, plugin: plugin,
                clipKinds: clipKinds)
        }
        return (st, q)
    }

    func barrier(_ l: Int) async throws {
        try eq("barrier flush", flush(l, 5000), "ok")
        try checkExtraBlock()
        let (st, q) = try searchNo(l, "zq", scope: 0)
        try eq("barrier search", st, "ok")
        _ = try await takeBlocks(l, q, 1)
        unchecked = (l, q)
    }

    func flush(_ l: Int, _ ms: Int) throws -> String {
        if rawMode {
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = flash_core_flush(try handle(l), UInt32(ms), &err)
            errDone("flash_core_flush", st, err)
            return statusName(st)
        }
        let c = try core(l)
        return call { try c.flush(timeout: .milliseconds(ms)) }
    }

    func checkAfterFree(_ l: Int) throws {
        if let n = afterFree[l], recorders[l].callbacks.load(ordering: .sequentiallyConsistent) != n {
            throw fail("callbacks arrived after flash_core_free returned")
        }
    }

    func guardRoots(_ l: Int) throws {
        var v = ""
        let st = getSetting(l, "files.roots", into: &v)
        guard st == "ok" else { return }
        for r in v.split(separator: "\"").enumerated() where r.offset % 2 == 1 {
            if !r.element.hasPrefix(scratch.url.path) {
                throw fail("the files roots leave the scratch dir: \(v)")
            }
        }
    }

    func getSetting(_ l: Int, _ key: String, into v: inout String) -> String {
        if rawMode {
            guard let h = try? handle(l) else { return "error" }
            var out = FlashStr(ptr: nil, len: 0)
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = strArg(Array(key.utf8)) { flash_setting_get(h, $0, $1, &out, &err) }
            errDone("flash_setting_get", st, err)
            v = string(out)
            flash_string_free(out)
            return statusName(st)
        }
        guard let c = cores[l] else { return "error" }
        var got = ""
        let st = call { got = try c.setting(key) }
        v = got
        return st
    }
}

// MARK: - Steps

extension ScenarioPlayer {
    func start(
        _ l: Int, _ sep: String?, flags: UInt64, flags2: UInt64 = 0, randomKey: [UInt8] = [],
        hostServices: Bool = false
    ) throws -> String {
        try checkAfterFree(l)
        afterFree[l] = nil
        separator[l] = sep
        coreFlags[l] = flags
        coreFlags2[l] = flags2
        randomKeys[l] = randomKey
        hostServicesOn[l] = hostServices
        if rawMode {
            let native: UInt32 =
                switch sep {
                case ",": UInt32(UInt8(ascii: ","))
                case ".": UInt32(UInt8(ascii: "."))
                default: 0
                }
            var created: OpaquePointer?
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let ctx = Unmanaged.passUnretained(recorders[l]).toOpaque()
            var dir = data[l].path
            let st = dir.withUTF8 { d in
                var cfg = FlashConfig()
                cfg.struct_size = UInt32(MemoryLayout<FlashConfig>.size)
                cfg.data_dir = FlashStr(ptr: d.baseAddress, len: d.count)
                cfg.callback = rawCallback
                cfg.ctx = ctx
                cfg.decimal_separator = native
                cfg.flags = flags
                cfg.flags2 = flags2
                cfg.box_helper = FlashStr(ptr: nil, len: 0)
                if randomKey.count == 32 {
                    withUnsafeMutableBytes(of: &cfg.random_key) { dst in
                        randomKey.withUnsafeBytes { src in dst.copyMemory(from: src) }
                    }
                }
                return flash_core_new(&cfg, &created, &err)
            }
            errDone("flash_core_new", st, err)
            if let created {
                raw[l] = created
                recorders[l].state.withLock { $0.core = UInt(bitPattern: created) }
            }
            return statusName(st)
        }
        let w = weak
        let label = l
        return call {
            cores[l] = try Core(
                dataDirectory: data[l], decimalSeparator: sep == "," ? .comma : .dot,
                features: Core.Features(flags: flags, flags2: flags2),
                randomKey: randomKey,
                hostServices: hostServices ? self.hostServices[l] : nil,
                onEvent: { event in w.player?.record(label, event) })
        }
    }

    func record(_ l: Int, _ event: FlashEvent) {
        switch event {
        case .results(let block):
            do {
                var b = try copyRows(block)
                nextSeq[l] += 1
                b.seq = nextSeq[l]
                blocks[l].append(b)
            } catch { problems.append("\(error)") }
        case .resultsStale: events[l].append(Ev(kind: "results_stale"))
        case .settingsChanged(let section): events[l].append(Ev(kind: "settings_changed", section: section))
        case .backgroundError(let e):
            events[l].append(Ev(kind: "error", status: e.kind.rawValue, message: e.message, details: e.details))
        case .indexProgress(let s):
            var flags: Set<String> = []
            if s.isStale { flags.insert("stale") }
            if s.wasDiscarded { flags.insert("discarded") }
            if s.isTruncated { flags.insert("truncated") }
            if s.isUnreachable { flags.insert("unreachable") }
            events[l].append(Ev(kind: "index_progress", state: "\(s.state)", flags: flags))
        case .shortcutsDanglingChanged(let d):
            events[l].append(Ev(kind: "shortcuts_dangling_changed", aliases: d.aliases, hotkeys: d.hotkeys))
        case .accountChanged:
            events[l].append(Ev(kind: "account_changed"))
        case .syncChanged:
            events[l].append(Ev(kind: "sync_changed"))
        case .pluginAction, .pluginsChanged, .programDone, .secretReady, .vaultState, .pluginSecretsWanted,
            .storeChanged, .storeNotice, .pageState, .pluginImage, .pluginMenuChanged, .oauthChanged,
            .imageTextWanted, .calendarChanged, .notesChanged, .pluginHostCall, .pluginToast,
            .focusChanged, .dictationChanged, .aiChanged, .mcpChanged, .browserBridgeChanged, .studioChanged,
            .agentsChanged:
            // No scenario expects them; the Rust player drops them too.
            return
        }
        signal()
    }

    func free(_ l: Int) throws {
        if rawMode {
            guard let h = raw[l] else { throw fail("free: no core") }
            let started = Date()
            flash_core_free(h)
            raw[l] = nil
            if Date().timeIntervalSince(started) > 3 { throw fail("flash_core_free took too long") }
        } else {
            guard cores[l] != nil else { throw fail("free: no core") }
            // The player holds the only reference, so deinit frees the core here.
            cores[l] = nil
        }
        afterFree[l] = recorders[l].callbacks.load(ordering: .sequentiallyConsistent)
        unchecked = nil
        floor = nil
    }

    func apps(_ list: [[String: Any]], rep: Int?) throws -> [AppRecord] {
        try list.map {
            AppRecord(
                stableID: try str($0["stable_id"], rep: rep), name: try str($0["name"], rep: rep),
                altNames: try ($0["alt_names"] as? [Any] ?? []).map { try str($0, rep: rep) },
                launch: try str($0["launch"], rep: rep), iconKey: try str($0["icon_key"], rep: rep),
                modifiedMs: Int64($0["modified_ms"] as? Int ?? 0), revealPath: try str($0["reveal_path"], rep: rep))
        }
    }

    func fixture(_ name: String) throws -> [[String: Any]] {
        let data = try Data(contentsOf: Scenarios.directory.appending(path: "fixtures/\(name).json"))
        return try JSONSerialization.jsonObject(with: data) as? [[String: Any]] ?? []
    }

    func appList(_ step: [String: Any], rep: Int?) throws -> [AppRecord] {
        if let f = step["fixture"] as? String { return try apps(fixture(f), rep: rep) }
        return try apps(step["apps"] as? [[String: Any]] ?? [], rep: rep)
    }

    func rawAppsSync(_ h: OpaquePointer, _ list: [AppRecord]) -> String {
        // Only the raw-core scenarios use this: plain records without alt names.
        var strings: [[UInt8]] = []
        for a in list { strings += [Array(a.stableID.utf8), Array(a.name.utf8), Array(a.launch.utf8)] }
        return withArrayOfBuffers(strings) { ptrs in
            var recs: [FlashAppRecord] = []
            for i in 0..<list.count {
                recs.append(
                    FlashAppRecord(
                        stable_id: ptrs[i * 3], name: ptrs[i * 3 + 1], alt_names: nil, alt_count: 0,
                        launch: ptrs[i * 3 + 2], icon_key: FlashStr(ptr: nil, len: 0), modified_ms: 0))
            }
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = flash_apps_sync(h, recs, recs.count, MemoryLayout<FlashAppRecord>.size, &err)
            errDone("flash_apps_sync", st, err)
            return statusName(st)
        }
    }

    func key(_ kind: String?, _ ch: String?) throws -> KeyEvent {
        switch kind {
        case "char":
            guard let s = ch?.unicodeScalars.first else { throw fail("char key without ch") }
            return .character(s)
        case "backspace": return .backspace
        case "enter": return .enter
        case "other": return .other
        default: throw fail("unknown key kind \(kind ?? "")")
        }
    }

    func decisionMatches(_ want: Any?, _ got: KeyDecision) throws {
        if let w = want as? String {
            guard w == "none" else { throw fail("unknown decision \(w)") }
            if got != .none { throw fail("decision: got \(got), expected none") }
            return
        }
        guard let w = want as? [String: Any] else { return }
        let kind = w["kind"] as? String ?? ""
        let text = try expand(w["text"] as? String ?? "")
        if kind == "expand_template" {
            guard case .expandTemplate(let erase, let t) = got, erase == w["erase"] as? Int, same(t, text)
            else { throw fail("decision: got \(got), expected \(w)") }
            return
        }
        let mode: ExpandMode = (w["mode"] as? String) == "paste" ? .paste : .type
        guard case .expand(let erase, let t, let m) = got, erase == w["erase"] as? Int, same(t, text), m == mode,
            (w["cursor_back"] as? Int) == 0
        else { throw fail("decision: got \(got), expected \(w)") }
    }

    func checkBlock(_ b: Block, _ e: [String: Any]) throws {
        let titles = b.rows.map(\.title)
        if let t = e["top"] as? String {
            guard let first = titles.first, same(first, try expand(t)) else {
                throw fail("top: got \(titles.first ?? "nil"), expected \(t)")
            }
        }
        if let ts = e["titles"] as? [String] {
            let want = try ts.map { try expand($0) }
            guard titles.count >= want.count, zip(titles, want).allSatisfy({ same($0, $1) }) else {
                throw fail("titles: got \(titles), expected prefix \(want)")
            }
        }
        for c in e["contains"] as? [String] ?? [] where !titles.contains(where: { same($0, (try? expand(c)) ?? c) }) {
            throw fail("contains: \(c) not in \(titles)")
        }
        for a in e["absent"] as? [String] ?? [] where titles.contains(where: { same($0, (try? expand(a)) ?? a) }) {
            throw fail("absent: \(a) is in \(titles)")
        }
        if let n = e["count"] as? Int { try eq("count", titles.count, n) }
        for (i, w) in (e["rows"] as? [[String: Any]] ?? []).enumerated() {
            guard i < b.rows.count else { throw fail("rows: no row \(i) in \(titles)") }
            let r = b.rows[i]
            if let t = w["title"] as? String { try eqs("row \(i) title", r.title, try expand(t)) }
            if let t = w["subtitle"] as? String { try eqs("row \(i) subtitle", r.subtitle, try expand(t)) }
            if let k = w["kind"] as? String { try eq("row \(i) kind", recordKindName(r.kind), k) }
            if let p = w["plugin"] as? Int { try eq("row \(i) plugin", Int(r.plugin), p) }
            if let a = w["accessory"] as? String { try eqs("row \(i) accessory", r.accessory, a) }
            if let a = w["icon_key"] as? String { try eqs("row \(i) icon_key", r.iconKey, a) }
            if let m = w["matches"] as? [[Int]] { try eq("row \(i) matches", r.matches, m) }
        }
        for k in e["absent_kinds"] as? [String] ?? [] where b.rows.contains(where: { recordKindName($0.kind) == k }) {
            throw fail("absent_kinds: a \(k) row is there")
        }
    }

    func checkAction(_ e: [String: Any], _ a: FlashCore.FlashAction) throws {
        let (kind, arg): (String, String) =
            switch a {
            case .none: ("none", "")
            case .openApp(let s): ("open_app", s)
            case .openFile(let s): ("open_file", s)
            case .openURL(let s): ("open_url", s)
            case .copyText(let s): ("copy_text", s)
            case .pasteText(let s): ("paste_text", s)
            case .system(let s): ("system", s)
            case .showList(let s): ("show_list", s)
            case .pasteClip(let s): ("paste_clip", s)
            case .pasteCalcResult(let s): ("paste_calc_result", s)
            case .revealFile(let s): ("reveal_file", s)
            case .flashCommand(let s): ("flash_command", s)
            case .copyClip(let s): ("copy_clip", s)
            case .searchList(let list, let text): ("search_list", "\(list)\n\(text)")
            case .openPlugin(let plugin, let text): ("open_plugin", "\(plugin)\n\(text)")
            case .setQuery(let s): ("set_query", s)
            case .pending: ("pending", "")
            case .showMessage(let s): ("show_message", s)
            case .copyImage(let kind, let path): ("copy_image", "\(kind)\n\(path)")
            case .copyFile(let path): ("copy_file", path)
            case .pasteClipPlain(let s): ("paste_clip_plain", s)
            case .runProgram(let s): ("run_program", s)
            case .quitProcess(let s): ("quit_process", s)
            case .forceQuitProcess(let s): ("force_quit_process", s)
            case .setAudioDevice(let direction, let uid): ("set_audio_device", "\(direction)\n\(uid)")
            case .timersChanged: ("timers_changed", "")
            case .window(let s): ("window", s)
            case .windowLayout(let s): ("window_layout", s)
            case .copyConcealed(let s): ("copy_concealed", s)
            case .pickColor: ("pick_color", "")
            case .pasteResult(let s): ("paste_result", s)
            case .focusWindow(let s): ("focus_window", s)
            case .pasteSnippet(let s): ("paste_snippet", s)
            case .copySnippet(let s): ("copy_snippet", s)
            case .pressMenuItem(let s): ("press_menu_item", s)
            case .showDefinition(let s): ("show_definition", s)
            case .openInApp(let mode, let app, let paths):
                ("open_in_app", ([mode.rawValue, app] + paths).joined(separator: "\n"))
            case .runWithOutput(let runKey, let command): ("run_with_output", "\(runKey)\n\(command)")
            case .openTerminal(let id, let kind, let folder, let profile, let command):
                ("open_terminal", "\(id)\n\(kind)\n\(folder)\n\(profile)\n\(command)")
            case .copySecret(let s): ("copy_secret", s)
            case .askMasterPassword(let s): ("ask_master_password", s)
            case .openWith(let app, let target): ("open_with", "\(app)\n\(target)")
            case .openQuicklink(let id, let inlineArg, let alternate):
                (
                    "open_quicklink",
                    inlineArg.isEmpty
                        ? "\(id)\(alternate ? ":alt" : "")"
                        : "\(id)\(alternate ? ":alt" : "")\n\(inlineArg)"
                )
            case .pasteClipAs(let id, let format): ("paste_clip_as", "\(id)\n\(format)")
            case .pasteClipUnrecorded(let id): ("paste_clip_unrecorded", id)
            case .showQrCode(let text): ("show_qr_code", text)
            case .setBluetoothConnection(let op, let address):
                ("set_bluetooth_connection", "\(op)\n\(address)")
            case .joinWifiNetwork(let ssid):
                ("join_wifi_network", ssid)
            case .storeTask(let arg):
                ("store_task", arg)
            case .openStoreSource(let id):
                ("open_store_source", id)
            case .publishPlugin:
                ("publish_plugin", "")
            case .showPage(let plugin, let pageNo):
                ("show_page", "\(plugin)\n\(pageNo)")
            case .hidePanel:
                ("hide_panel", "")
            case .saveFile(let sourcePath, let name):
                ("save_file", "\(sourcePath)\n\(name)")
            case .allowWifiNames:
                ("allow_wifi_names", "")
            case .openPluginSettings(let id):
                ("open_plugin_settings", id)
            case .openAppObjects(let list, let route):
                ("open_app_objects", "\(list)\n\(route)")
            case .createPlugin(let template, let name):
                ("create_plugin", "\(template)\n\(name)")
            case .togglePlayback(let token):
                ("toggle_playback", token)
            case .calendarTask(let arg):
                ("calendar_task", arg)
            case .openCalendarWindow(let arg):
                ("open_calendar_window", arg)
            case .openWebPanel(let url):
                ("open_web_panel", url)
            case .browserTab(let arg):
                ("browser_tab", arg)
            case .pasteImage(let imageKind, let path):
                ("paste_image", "\(imageKind)\n\(path)")
            case .latestScreenshot(let op):
                ("latest_screenshot", op)
            case .completeReminder(let token):
                ("complete_reminder", token)
            case .reopenReminder(let token):
                ("reopen_reminder", token)
            case .addReminder(let title):
                ("add_reminder", title)
            case .showAppNote(let token):
                ("show_app_note", token)
            case .createAppNote(let text):
                ("create_app_note", text)
            case .cleanKeyboard:
                ("clean_keyboard", "")
            case .openFlashNotesWindow(let target):
                ("open_flash_notes_window", target)
            case .quickAddFlashTask(let id):
                ("quick_add_flash_task", id)
            }
        if let name = e["arg_as"] as? String { bound[name] = .text(arg) }
        guard let w = e["action"] as? [String: Any] else { return }
        try eq("action kind", kind, w["kind"] as? String ?? "")
        if let want = w["arg"] as? String { try eqs("action arg", arg, try expand(want)) }
    }

}
