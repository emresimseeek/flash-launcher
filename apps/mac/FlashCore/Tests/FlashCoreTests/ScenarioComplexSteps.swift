import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// The Swift scenario player: it reads tests/scenarios/*.json with the
// same strictness as the Rust player (unknown fields, wrong types and duplicate keys fail the
// load), plays normal steps through the FlashCore wrapper and raw steps through CFlash.

extension ScenarioPlayer {
    func rawSnippetAdd(_ h: OpaquePointer, _ name: [UInt8], _ kw: [UInt8], _ text: [UInt8]) -> String {
        var id: Int64 = 0
        var err: UnsafeMutablePointer<CFlash.FlashError>?
        let st = strArg(name) { np, nl in
            strArg(kw) { kp, kl in strArg(text) { flash_snippet_add(h, np, nl, kp, kl, $0, $1, &id, &err) } }
        }
        errDone("flash_snippet_add", st, err)
        return statusName(st)
    }

    func copy(_ step: [String: Any], _ l: Int, rep: Int?) throws {
        let kind = step["kind"] as? String ?? ""
        let pathsOne = try (step["paths"] as? [Any] ?? []).map { try bytes($0, rep: rep) }
        let times = step["paths_times"] as? Int ?? 1
        let paths = Array(repeating: pathsOne, count: times).flatMap { $0 }
        let rawNeeded = isHex(step["text"]) || (step["paths"] as? [Any] ?? []).contains { isHex($0) }
        let source = try bytes(step["source_app"], rep: rep)
        if rawNeeded {
            let text = try bytes(step["text"], rep: rep)
            let h = try handle(l)
            let st = withArrayOfBuffers(paths) { strs in
                strArg(text) { tp, tl in
                    strArg(source) { sp, sl in
                        strs.withUnsafeBufferPointer { pp in
                            var item = FlashClipItem(
                                struct_size: UInt32(MemoryLayout<FlashClipItem>.size),
                                kind: kind == "files" ? 3 : 1, text: FlashStr(ptr: tp, len: tl),
                                html: FlashBytes(ptr: nil, len: 0), rtf: FlashBytes(ptr: nil, len: 0),
                                png: FlashBytes(ptr: nil, len: 0), paths: pp.baseAddress, path_count: pp.count,
                                source_app: FlashStr(ptr: sp, len: sl))
                            var err: UnsafeMutablePointer<CFlash.FlashError>?
                            let s = flash_clipboard_changed(h, &item, &err)
                            errDone("flash_clipboard_changed", s, err)
                            return s
                        }
                    }
                }
            }
            try checkStatus(step, statusName(st))
            return
        }
        let content: ClipContent
        switch kind {
        case "text":
            let html = step["html"] == nil ? nil : Data(try bytes(step["html"], rep: rep))
            let rtf = step["rtf"] == nil ? nil : Data(try bytes(step["rtf"], rep: rep))
            content = .text(try str(step["text"], rep: rep), html: html, rtf: rtf)
        case "image":
            let png = step["png"] as? String ?? ""
            content = .image(png: png == "fixture:1x1" ? Data(pngFixture) : Data(try bytes(["hex": png])))
        case "files":
            content = .files(
                try paths.map {
                    guard let s = String(validating: $0, as: UTF8.self) else { throw fail("path not UTF-8") }
                    return s
                })
        default: throw fail("unknown copy kind \(kind)")
        }
        let c = try core(l)
        let src = step["source_app"] == nil ? nil : String(decoding: source, as: UTF8.self)
        try checkStatus(step, call { try c.clipboardChanged(content, sourceApp: src) })
    }

    func filesChanged(_ step: [String: Any], _ l: Int, rep: Int?) throws {
        try guardRoots(l)
        let kinds: [String: FileChangeKind] = [
            "created": .created, "removed": .removed, "renamed": .renamed, "rescan_dir": .rescanDirectory,
            "rescan_all": .rescanAll,
        ]
        let list = step["changes"] as? [[String: Any]] ?? []
        if list.contains(where: { isHex($0["path"]) || isHex($0["old_path"]) }) {
            // A path that is not UTF-8 reaches the core only as event bytes, through the raw call.
            var text: [UInt8] = []
            var recs: [CFlash.FlashFileChange] = []
            for ch in list {
                let k =
                    ["created", "removed", "renamed", "rescan_dir", "rescan_all"].firstIndex(
                        of: ch["kind"] as? String ?? "") ?? 0
                func ref(_ v: Any?) throws -> FlashTextRef {
                    guard v != nil else { return FlashTextRef(offset: 0, len: 0) }
                    let b = try bytes(v, rep: rep)
                    defer { text += b }
                    return FlashTextRef(offset: UInt32(text.count), len: UInt32(b.count))
                }
                recs.append(
                    CFlash.FlashFileChange(
                        kind: UInt8(k + 1), is_dir: (ch["is_dir"] as? Bool ?? false) ? 1 : 0, reserved: 0,
                        path: try ref(ch["path"]), old_path: try ref(ch["old_path"])))
            }
            let h = try handle(l)
            var skipped: UInt32 = 0
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = text.withUnsafeBufferPointer { t in
                recs.withUnsafeBufferPointer { r in
                    var batch = FlashFileBatch(
                        struct_size: UInt32(MemoryLayout<FlashFileBatch>.size),
                        record_size: UInt32(MemoryLayout<CFlash.FlashFileChange>.stride), records: r.baseAddress,
                        count: r.count, text: t.baseAddress, text_len: t.count,
                        cursor: UInt64(step["cursor"] as? Int ?? 0))
                    return flash_files_changed(h, &batch, &skipped, &err)
                }
            }
            errDone("flash_files_changed", st, err)
            try checkStatus(step, statusName(st))
            if let w = (step["expect"] as? [String: Any])?["skipped"] as? Int { try eq("skipped", Int(skipped), w) }
            return
        }
        let changes = try list.map {
            FileChange(
                kind: kinds[$0["kind"] as? String ?? ""] ?? .created, isDirectory: $0["is_dir"] as? Bool ?? false,
                path: try str($0["path"], rep: rep), oldPath: try str($0["old_path"], rep: rep))
        }
        let c = try core(l)
        var skipped = 0
        try checkStatus(
            step, call { skipped = try c.filesChanged(changes, cursor: UInt64(step["cursor"] as? Int ?? 0)) })
        if let w = (step["expect"] as? [String: Any])?["skipped"] as? Int { try eq("skipped", skipped, w) }
    }

    func indexStatus(_ step: [String: Any], _ l: Int) throws {
        let e = step["expect"] as? [String: Any] ?? [:]
        var state = ""
        var entries: UInt64 = 0
        var cursor: UInt64 = 0
        var skipped: UInt64 = 0
        var flags: Set<String> = []
        if rawMode {
            var s = FlashIndexStatus()
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = flash_index_status(try handle(l), &s, UInt32(MemoryLayout<FlashIndexStatus>.size), &err)
            errDone("flash_index_status", st, err)
            try checkStatus(step, statusName(st))
            (state, entries, cursor, skipped, flags) = (
                stateName(s.state), s.entries, s.cursor, s.skipped, flagNames(s.flags)
            )
        } else {
            let c = try core(l)
            var s: IndexStatus?
            try checkStatus(step, call { s = try c.indexStatus() })
            guard let s else { return }
            (state, entries, cursor, skipped) = ("\(s.state)", s.entries, s.cursor, s.skipped)
            if s.isStale { flags.insert("stale") }
            if s.wasDiscarded { flags.insert("discarded") }
            if s.isTruncated { flags.insert("truncated") }
            if s.isUnreachable { flags.insert("unreachable") }
        }
        if let w = e["state"] as? String { try eq("state", state, w) }
        if let w = e["state_any"] as? [String], !w.contains(state) { throw fail("state \(state) not in \(w)") }
        if let w = e["entries"] as? Int { try eq("entries", Int(entries), w) }
        if let w = e["entries_min"] as? Int, Int(entries) < w { throw fail("entries \(entries) < \(w)") }
        if let w = e["flags"] as? [String] { try eq("flags", flags, Set(w)) }
        if let w = e["cursor"] as? Int { try eq("cursor", Int(cursor), w) }
        if let w = e["skipped_total"] as? Int { try eq("skipped", Int(skipped), w) }
        if let w = e["skipped_min"] as? Int, Int(skipped) < w { throw fail("skipped \(skipped) < \(w)") }
        bind(step, .int(Int64(skipped)))
    }

    func search(_ step: [String: Any], _ l: Int, rep: Int?) async throws {
        let text = try str(step["text"], rep: rep)
        let scope = scopeNumber(step["scope"] as? String ?? "root") ?? 0
        var clipKinds: ClipKinds = []
        for name in step["clip_kinds"] as? [String] ?? [] {
            switch name {
            case "text": clipKinds.insert(.text)
            case "image": clipKinds.insert(.image)
            case "files": clipKinds.insert(.files)
            default: throw fail("unknown clip kind \(name)")
            }
        }
        try checkExtraBlock()
        let (st, q) = try searchNo(
            l, text, scope: scope, limit: UInt32(step["limit"] as? Int ?? 0),
            offset: UInt32(step["offset"] as? Int ?? 0), plugin: step["plugin"] as? String ?? "",
            clipKinds: clipKinds)
        try checkStatus(step, st)
        guard st == "ok" else { return }
        if step["superseded"] as? Bool == true {
            bound["last"] = .query(label: l, queryNo: q, blocks: [])
            bind(step, .query(label: l, queryNo: q, blocks: []))
            return
        }
        guard let n = step["blocks"] as? Int else { throw fail("search needs blocks") }
        let got = try await takeBlocks(l, q, n)
        unchecked = (l, q)
        let e = step["expect"] as? [String: Any] ?? [:]
        try checkBlock(got.last!, e)
        if let f = e["first"] as? [String: Any] {
            do { try checkBlock(got[0], f) } catch { throw fail("first block: \(error)") }
        }
        if let w = e["sections"] {
            guard let want = w as? [Int] else {
                throw fail("search sections are [results, files, fallbacks(, pinned)]")
            }
            let c = try core(l)
            var parts = BlockSections(results: -1, files: -1, fallbacks: -1)
            let st = call { parts = try c.blockSections(queryNo: q, blockNo: got.last!.blockNo) }
            try eq("block sections status", st, "ok")
            if want.count == 4 {
                try eq("block sections", [parts.results, parts.files, parts.fallbacks, parts.pinned], want)
            } else {
                try eq("block sections", [parts.results, parts.files, parts.fallbacks], want)
            }
        }
        bound["last"] = .query(label: l, queryNo: q, blocks: got)
        bind(step, .query(label: l, queryNo: q, blocks: got))
    }

    func activate(_ step: [String: Any], _ l: Int) throws {
        let name = String((step["query"] as? String ?? "last").drop { $0 == "$" })
        guard case .query(_, let q, let blocks) = bound[name] else { throw fail("\(name) is not a bound query") }
        let which = step["block"] as? String ?? "final"
        var blockNo: UInt64 = 0
        var rows: [Row] = []
        switch which {
        case "final": (blockNo, rows) = (blocks.last?.blockNo ?? 0, blocks.last?.rows ?? [])
        case "first": (blockNo, rows) = (blocks.first?.blockNo ?? 0, blocks.first?.rows ?? [])
        case "zero": blockNo = 0
        case "past_last": blockNo = (blocks.last?.blockNo ?? 0) + 1
        default: throw fail("unknown block \(which)")
        }
        var row = step["row"] as? Int ?? 0
        if let t = step["title"] as? String {
            guard let r = rows.firstIndex(where: { same($0.title, t) }) else { throw fail("no row titled \(t)") }
            row = r
        }
        let pick: Pick
        switch step["pick"] as? String ?? "primary" {
        case "primary": pick = .primary
        case "alternate": pick = .alternate
        case "plain_text": pick = .plainText
        case "action3": pick = .action3
        case "action4": pick = .action4
        case "action5": pick = .action5
        case "action6": pick = .action6
        case "action7": pick = .action7
        case "action8": pick = .action8
        case let other: throw fail("unknown pick \(other)")
        }
        let c = try core(l)
        var a = FlashCore.FlashAction.none
        try checkStatus(step, call { a = try c.activate(queryNo: q, blockNo: blockNo, row: UInt32(row), pick: pick) })
        try checkAction(step["expect"] as? [String: Any] ?? [:], a)
    }

    func parallel(_ step: [String: Any], _ l: Int) async throws {
        try guardRoots(l)
        let c = try core(l)
        let threads = step["threads"] as? [[[String: Any]]] ?? []
        let repeats = step["repeat"] as? Int ?? 1
        // Every inner call resolved here, on the main actor, so the threads only call the wrapper.
        var plans: [[(String?, @Sendable () -> (String, UInt64?))]] = []
        for steps in threads {
            var plan: [(String?, @Sendable () -> (String, UInt64?))] = []
            for r in 0..<repeats {
                for s in steps { plan.append((s["label"] as? String, try parallelCall(s, c, rep: r))) }
            }
            plans.append(plan)
        }
        let results = Mutex<[(String?, String, UInt64?)]>([])
        await withTaskGroup(of: Void.self) { group in
            for plan in plans {
                group.addTask {
                    for (label, f) in plan {
                        let (st, q) = f()
                        results.withLock { $0.append((label, st, q)) }
                    }
                }
            }
        }
        let all = results.withLock { $0 }
        let e = step["expect"] as? [String: Any] ?? [:]
        let newest = all.compactMap(\.2).max()
        if e["final_block_is_newest"] as? Bool == true, let q = newest {
            _ = try await wait(10, "the newest query's block") {
                queuedBlocks(l).contains { $0.queryNo == q } ? true : nil
            }
            let queued = queuedBlocks(l)
            if queued.last?.queryNo != q { throw fail("a block arrived after the newest query's") }
            let first = queued.filter { $0.queryNo == q }.map(\.seq).min() ?? 0
            if let late = checkThenRemove(l, q, first, keep: { $0.queryNo > q }) {
                throw fail("a block of query \(late.queryNo) arrived after the newest query's")
            }
            // Only after the wait: before it, an older block may still legally arrive first.
            floor = (l, q)
        } else if let q = newest {
            removeBlocks(l) { $0.queryNo > q }
        }
        if let bad = all.first(where: { $0.1.hasPrefix("error") }) { throw fail(bad.1) }
        if e["all_ok"] as? Bool == true, let bad = all.first(where: { $0.1 != "ok" }) {
            throw fail("parallel call \(bad.0 ?? "") returned \(bad.1)")
        }
        if let t = e["ok_total"] as? [String: Any] {
            let labels = t["labels"] as? [String] ?? []
            var oks = 0
            for r in all where labels.contains(r.0 ?? "") {
                if r.1 == "ok" {
                    oks += 1
                } else if r.1 != "invalid_argument" {
                    throw fail("\(r.0 ?? "") returned \(r.1)")
                }
            }
            try eq("ok_total", oks, t["count"] as? Int ?? 0)
        }
        if let allowed = e["allowed_statuses"] as? [String: [String]] {
            for r in all {
                if let set = allowed[r.0 ?? ""] {
                    if !set.contains(r.1) { throw fail("\(r.0 ?? "") returned \(r.1)") }
                } else if e["all_ok"] == nil, r.1 != "ok" {
                    throw fail("\(r.0 ?? "") returned \(r.1)")
                }
            }
        }
    }

    func parallelCall(_ s: [String: Any], _ c: Core, rep: Int) throws -> @Sendable () -> (String, UInt64?) {
        func status(_ body: @escaping @Sendable () throws -> Void) -> @Sendable () -> (String, UInt64?) {
            {
                do {
                    try body()
                    return ("ok", nil)
                } catch let e as FlashCore.FlashError {
                    return (statusNames[Int(e.kind.rawValue)], nil)
                } catch {
                    return ("error: \(error)", nil)
                }
            }
        }
        switch s["op"] as? String ?? "" {
        case "search":
            let text = try str(s["text"], rep: rep)
            let scope = SearchScope(
                rawValue: scopeNumber(s["scope"] as? String ?? "root") ?? 0)!
            let plugin = s["plugin"] as? String ?? ""
            return {
                do { return ("ok", try c.search(text, scope: scope, plugin: plugin)) } catch let e
                    as FlashCore.FlashError
                {
                    return (statusNames[Int(e.kind.rawValue)], nil)
                } catch { return ("error: \(error)", nil) }
            }
        case "keys": return try parallelKeys(s, c, rep: rep)
        case "key":
            let k = try key(s["kind"] as? String, s["ch"] as? String)
            return status { _ = try c.keyTyped(k) }
        case "copy":
            let text = try str(s["text"], rep: rep)
            return status { try c.clipboardChanged(.text(text)) }
        case "setting_get":
            let k = try str(s["key"], rep: rep)
            return status { _ = try c.setting(k) }
        case "setting_set":
            let k = try str(s["key"], rep: rep)
            let v = try str(s["value"], rep: rep)
            return status { try c.setSetting(k, v) }
        case "shortcuts_dangling": return status { _ = try c.danglingShortcuts() }
        case "index_status": return status { _ = try c.indexStatus() }
        case "flush":
            let ms = s["timeout_ms"] as? Int ?? 5000
            return status { try c.flush(timeout: .milliseconds(ms)) }
        case "snippet_add":
            let n = try str(s["name"], rep: rep)
            let k = try str(s["keyword"], rep: rep)
            let t = try str(s["text"], rep: rep)
            return status { _ = try c.addSnippet(name: n, keyword: k, text: t) }
        case "alias_add":
            let k = try str(s["item_key"], rep: rep)
            let a = try str(s["alias"], rep: rep)
            return status { try c.addAlias(a, for: k) }
        case "apps_sync":
            let list = try appList(s, rep: rep)
            return status { try c.appsSync(list) }
        case "apps_changed":
            let added = try apps(s["added"] as? [[String: Any]] ?? [], rep: rep)
            let removed = try (s["removed"] as? [Any] ?? []).map { try str($0, rep: rep) }
            return status { try c.appsChanged(added: added, removed: removed) }
        case "files_changed":
            let kinds: [String: FileChangeKind] = ["created": .created, "removed": .removed]
            let changes = try (s["changes"] as? [[String: Any]] ?? []).map {
                FileChange(kind: kinds[$0["kind"] as? String ?? ""] ?? .created, path: try str($0["path"], rep: rep))
            }
            return status { _ = try c.filesChanged(changes, cursor: 0) }
        case "index_scan": return status { try c.scanFiles() }
        case "activate":
            let name = String((s["query"] as? String ?? "last").drop { $0 == "$" })
            guard case .query(_, let q, let blocks) = bound[name] else { throw fail("\(name) is not a bound query") }
            let b = blocks.last?.blockNo ?? 0
            let row = UInt32(s["row"] as? Int ?? 0)
            return status { _ = try c.activate(queryNo: q, blockNo: b, row: row) }
        default: throw fail("\(s["op"] ?? "?") is not allowed in parallel")
        }
    }

    private func parallelKeys(_ s: [String: Any], _ c: Core, rep: Int) throws -> @Sendable () -> (String, UInt64?) {
        let text = try str(s["text"], rep: rep)
        let want = (s["expect"] as? [String: Any])?["last"] as? [String: Any]
        let wantText = try want.map { try expand($0["text"] as? String ?? "") }
        let wantErase = want?["erase"] as? Int
        return {
            let scalars = Array(text.unicodeScalars)
            for (i, sc) in scalars.enumerated() {
                do {
                    let d = try c.keyTyped(.character(sc))
                    if i + 1 == scalars.count, let wantText {
                        guard case .expand(let erase, let t, _) = d, erase == wantErase, same(t, wantText) else {
                            return ("error: the last key did not expand", nil)
                        }
                    } else if d != .none {
                        return ("error: key \(i) expanded", nil)
                    }
                } catch let e as FlashCore.FlashError {
                    return (statusNames[Int(e.kind.rawValue)], nil)
                } catch { return ("error: \(error)", nil) }
            }
            return ("ok", nil)
        }
    }

    func onNextEvent(_ step: [String: Any], _ l: Int) async throws {
        guard let kindName = step["kind"] as? String, let k = eventNames.firstIndex(of: kindName) else {
            throw fail("on_next_event needs a kind")
        }
        let calls: [HookCall] = try (step["calls"] as? [[String: Any]] ?? []).map { c in
            switch c["op"] as? String ?? "" {
            case "search": return .search(try bytes(c["text"]))
            case "activate": return .activateRow0
            case "setting_get": return .settingGet(try bytes(c["key"]))
            case "setting_set": return .settingSet(try bytes(c["key"]), try bytes(c["value"]))
            case "flush": return .flush(UInt32(c["timeout_ms"] as? Int ?? 1000))
            case "key": return .key((c["ch"] as? String)?.unicodeScalars.first?.value ?? 0x61)
            case "shortcuts_dangling": return .dangling
            case "index_status": return .indexStatus
            case "index_scan": return .indexScan
            case "clip_get": return .clipGet(Array(try expand(c["id"] as? String ?? "").utf8))
            case "poll_search_until_cancelled": return .pollUntilCancelled
            case let other: throw fail("\(other) is not a hook call")
            }
        }
        recorders[l].state.withLock {
            $0.hookKind = UInt32(k + 1)
            $0.hookCalls = calls
            $0.hookStarted = false
            $0.hookStatuses = nil
        }
        if step["then_free"] as? Bool == true {
            let h = try handle(l)
            let (st, _) = rawSearch(h, Array("zq".utf8))
            try eq("trigger search", st, "ok")
            _ = try await wait(10, "the hook to start") { recorders[l].state.withLock { $0.hookStarted } ? true : nil }
            // From a thread of the player's own, while the callback still runs.
            try free(l)
        }
    }
}
