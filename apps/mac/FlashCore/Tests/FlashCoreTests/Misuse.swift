import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// The Swift scenario player: it reads tests/scenarios/*.json with the
// same strictness as the Rust player (unknown fields, wrong types and duplicate keys fail the
// load), plays normal steps through the FlashCore wrapper and raw steps through CFlash.

// MARK: - The misuse catalogue, the same table as the Rust player's raw.rs

@MainActor
enum Misuse {
    static let invalid = "invalid_argument"

    final class Case {
        var failures: [String] = []
        func want(_ what: String, _ got: UInt32, _ want: String) {
            if statusName(got) != want { failures.append("\(what): \(statusName(got)) instead of \(want)") }
        }
    }

    /// Calls `body` with an error out and frees what it returned.
    static func st(_ body: (UnsafeMutablePointer<UnsafeMutablePointer<CFlash.FlashError>?>) -> UInt32) -> UInt32 {
        var err: UnsafeMutablePointer<CFlash.FlashError>?
        let s = body(&err)
        errDone("misuse call", s, err)
        return s
    }

    static func bytes(_ s: String) -> [UInt8] { Array(s.utf8) }

    struct SearchInput {
        let text: [UInt8]
        var scope: UInt32 = 0
        var limit: UInt32 = 0
        var offset: UInt32 = 0
        var size: UInt32 = UInt32(MemoryLayout<FlashSearchRequest>.size)
    }

    static func search(_ h: OpaquePointer?, _ input: SearchInput) -> UInt32 {
        input.text.withUnsafeBufferPointer { b in
            var req = FlashSearchRequest(
                struct_size: input.size, text: FlashStr(ptr: b.baseAddress, len: b.count), scope: input.scope,
                limit: input.limit, offset: input.offset, plugin: FlashStr(ptr: nil, len: 0),
                clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0), filter: FlashStr(ptr: nil, len: 0),
                cursor: FlashStr(ptr: nil, len: 0))
            var q: UInt64 = 0
            return st { flash_search(h, &req, &q, $0) }
        }
    }

    static func coreNew(
        _ size: UInt32, _ dir: [UInt8], sep: UInt32 = 0, callback: Bool = false,
        recorder: RawRecorder? = nil
    ) -> (UInt32, OpaquePointer?) {
        var created: OpaquePointer? = OpaquePointer(bitPattern: 0xAAAA_AAAA)
        let ctx = recorder.map { Unmanaged.passUnretained($0).toOpaque() }
        let s = dir.withUnsafeBufferPointer { d in
            var cfg = FlashConfig()
            cfg.struct_size = size
            cfg.data_dir = FlashStr(ptr: d.baseAddress, len: d.count)
            cfg.callback = callback ? rawCallback : nil
            cfg.ctx = ctx
            cfg.decimal_separator = sep
            return st { flash_core_new(&cfg, &created, $0) }
        }
        return (s, created)
    }

    static func run(_ name: String, player p: ScenarioPlayer, label l: Int) async throws {
        let c = Case()
        let h = try? p.handle(l)
        switch name {
        case "null_core": nullCore(c)
        case "null_outs": try nullOuts(c, h!, p)
        case "bad_utf8_inputs":
            badUtf8(c, h!)
            c.want("a normal search after", search(h, SearchInput(text: bytes("sa"))), "ok")
        case "struct_size_guards": structSizes(c, h!, p)
        case "limits": limits(c, h!, p, l)
        case "unknown_enum_values": unknownEnums(c, h!)
        case "free_null_noops":
            flash_results_free(nil)
            flash_list_free(nil)
            flash_error_free(nil)
            flash_string_free(FlashStr(ptr: nil, len: 0))
            flash_core_free(nil)
        case "forced_panic":
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            c.want("flash_test_force_panic", flash_test_force_panic(&err), "internal")
            if let err {
                if !string(err.pointee.details).contains("forced panic") {
                    c.failures.append("details lack forced panic")
                }
                flash_error_free(err)
            } else {
                c.failures.append("no error object for the panic")
            }
        case "config_and_core_new": try await configAndCoreNew(c, p)
        case "null_with_length": nullWithLength(c, h!)
        case "record_sizes": recordSizes(c, h!)
        case "files_batch_rules": filesBatchRules(c, h!, p)
        case "apps_record_rules": try appsRecordRules(c, h!, p, l)
        case "call_argument_ranges": callRanges(c, h!)
        case "log_arguments": logArguments(c)
        default: throw fail("unknown misuse case \(name)")
        }
        if !c.failures.isEmpty { throw fail(c.failures.joined(separator: "; ")) }
    }

    static func nullCore(_ c: Case) {
        let n: OpaquePointer? = nil
        let t = bytes("x")
        t.withUnsafeBufferPointer { tb in
            let tp = tb.baseAddress
            var action = CFlash.FlashAction()
            var s = FlashStr(ptr: nil, len: 0)
            var list: UnsafeMutablePointer<FlashListHeader>?
            var id: Int64 = 0
            var u: UInt32 = 0
            var u2: UInt32 = 0
            var removed: UInt64 = 0
            var d = FlashKeyDecision()
            var status = FlashIndexStatus()
            var info = FlashSettingInfo()
            c.want("flash_search", search(n, SearchInput(text: t)), invalid)
            c.want("flash_activate", st { flash_activate(n, 1, 1, 0, 0, &action, $0) }, invalid)
            c.want("flash_setting_get", st { flash_setting_get(n, tp, 1, &s, $0) }, invalid)
            c.want("flash_setting_set", st { flash_setting_set(n, tp, 1, tp, 1, $0) }, invalid)
            c.want(
                "flash_setting_describe",
                st { flash_setting_describe(n, 0, &info, MemoryLayout<FlashSettingInfo>.size, $0) }, invalid)
            c.want("flash_quicklink_add", st { flash_quicklink_add(n, tp, 1, tp, 1, &id, $0) }, invalid)
            c.want("flash_quicklink_update", st { flash_quicklink_update(n, 1, tp, 1, tp, 1, $0) }, invalid)
            c.want("flash_quicklink_remove", st { flash_quicklink_remove(n, 1, $0) }, invalid)
            c.want("flash_quicklink_list", st { flash_quicklink_list(n, &list, $0) }, invalid)
            c.want("flash_alias_add", st { flash_alias_add(n, tp, 1, tp, 1, $0) }, invalid)
            c.want("flash_alias_remove", st { flash_alias_remove(n, tp, 1, $0) }, invalid)
            c.want("flash_alias_list", st { flash_alias_list(n, &list, $0) }, invalid)
            c.want("flash_hotkey_set", st { flash_hotkey_set(n, tp, 1, tp, 1, $0) }, invalid)
            c.want("flash_hotkey_remove", st { flash_hotkey_remove(n, tp, 1, $0) }, invalid)
            c.want("flash_hotkey_list", st { flash_hotkey_list(n, &list, $0) }, invalid)
            c.want("flash_hotkey_fired", st { flash_hotkey_fired(n, tp, 1, &action, $0) }, invalid)
            c.want("flash_shortcuts_dangling", st { flash_shortcuts_dangling(n, &u, &u2, $0) }, invalid)
            c.want("flash_snippet_add", st { flash_snippet_add(n, tp, 1, tp, 1, tp, 1, &id, $0) }, invalid)
            c.want("flash_snippet_update", st { flash_snippet_update(n, 1, tp, 1, tp, 1, tp, 1, $0) }, invalid)
            c.want("flash_snippet_remove", st { flash_snippet_remove(n, 1, $0) }, invalid)
            c.want("flash_snippet_list", st { flash_snippet_list(n, &list, $0) }, invalid)
            c.want("flash_key_typed", st { flash_key_typed(n, 1, 0x61, &d, $0) }, invalid)
            var item = FlashClipItem(
                struct_size: UInt32(MemoryLayout<FlashClipItem>.size), kind: 1, text: FlashStr(ptr: tp, len: 1),
                html: FlashBytes(), rtf: FlashBytes(), png: FlashBytes(), paths: nil, path_count: 0,
                source_app: FlashStr(ptr: nil, len: 0))
            c.want("flash_clipboard_changed", st { flash_clipboard_changed(n, &item, $0) }, invalid)
            c.want("flash_clip_get", st { flash_clip_get(n, tp, 1, &list, $0) }, invalid)
            c.want("flash_clip_delete", st { flash_clip_delete(n, tp, 1, $0) }, invalid)
            c.want("flash_clip_clear", st { flash_clip_clear(n, 0, 0, &removed, $0) }, invalid)
            c.want("flash_calc_history_delete", st { flash_calc_history_delete(n, tp, 1, $0) }, invalid)
            c.want("flash_calc_history_clear", st { flash_calc_history_clear(n, &removed, $0) }, invalid)
            c.want("flash_ranking_clear", st { flash_ranking_clear(n, $0) }, invalid)
            c.want("flash_core_flush", st { flash_core_flush(n, 100, $0) }, invalid)
            c.want("flash_index_scan", st { flash_index_scan(n, $0) }, invalid)
            var batch = FlashFileBatch(
                struct_size: UInt32(MemoryLayout<FlashFileBatch>.size), record_size: 20, records: nil, count: 0,
                text: nil, text_len: 0, cursor: 0)
            c.want("flash_files_changed", st { flash_files_changed(n, &batch, &u, $0) }, invalid)
            c.want("flash_index_status", st { flash_index_status(n, &status, 48, $0) }, invalid)
            var app = FlashAppRecord(
                stable_id: FlashStr(ptr: tp, len: 1), name: FlashStr(ptr: tp, len: 1), alt_names: nil, alt_count: 0,
                launch: FlashStr(ptr: tp, len: 1), icon_key: FlashStr(ptr: nil, len: 0), modified_ms: 0)
            c.want(
                "flash_apps_sync", st { flash_apps_sync(n, &app, 1, MemoryLayout<FlashAppRecord>.size, $0) }, invalid)
            c.want(
                "flash_apps_changed",
                st { flash_apps_changed(n, &app, 1, MemoryLayout<FlashAppRecord>.size, nil, 0, $0) }, invalid)
            c.want("flash_plugin_install", st { flash_plugin_install(n, tp, 1, $0) }, invalid)
            c.want("flash_plugin_install_box", st { flash_plugin_install_box(n, tp, 1, $0) }, invalid)
            c.want("flash_scripts_install", st { flash_scripts_install(n, tp, 1, $0) }, invalid)
            c.want("flash_plugin_remove", st { flash_plugin_remove(n, tp, 1, $0) }, invalid)
            c.want("flash_plugin_set_enabled", st { flash_plugin_set_enabled(n, tp, 1, 1, $0) }, invalid)
            c.want("flash_plugin_list", st { flash_plugin_list(n, &list, $0) }, invalid)
            flash_core_free(nil)
        }
    }

    static func nullOuts(_ c: Case, _ h: OpaquePointer, _ p: ScenarioPlayer) throws {
        let t = bytes("x")
        let key = bytes("core.learning")
        let kw = bytes("@@nullout")
        let id64 = [UInt8](repeating: UInt8(ascii: "a"), count: 64)
        var u: UInt32 = 0
        let dir = bytes(p.data[0].path)
        t.withUnsafeBufferPointer { tb in
            let tp = tb.baseAddress
            var req = FlashSearchRequest(
                struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size), text: FlashStr(ptr: tp, len: 1), scope: 0,
                limit: 0, offset: 0, plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0,
                tag: FlashStr(ptr: nil, len: 0), filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
            c.want("flash_search.out_query_no", flash_search(h, &req, nil, nil), invalid)
            c.want("flash_activate.out_action", flash_activate(h, 1, 1, 0, 0, nil, nil), invalid)
            c.want("flash_hotkey_fired.out_action", flash_hotkey_fired(h, tp, 1, nil, nil), invalid)
            c.want("flash_quicklink_list.out_list", flash_quicklink_list(h, nil, nil), invalid)
            c.want("flash_alias_list.out_list", flash_alias_list(h, nil, nil), invalid)
            c.want("flash_hotkey_list.out_list", flash_hotkey_list(h, nil, nil), invalid)
            c.want("flash_snippet_list.out_list", flash_snippet_list(h, nil, nil), invalid)
            c.want(
                "flash_clip_get.out_list",
                id64.withUnsafeBufferPointer { flash_clip_get(h, $0.baseAddress, 64, nil, nil) }, invalid)
            c.want(
                "flash_setting_get.out_value",
                key.withUnsafeBufferPointer { flash_setting_get(h, $0.baseAddress, $0.count, nil, nil) }, invalid)
            c.want("flash_key_typed.out_decision", flash_key_typed(h, 4, 0, nil, nil), invalid)
            c.want("flash_index_status.out_status", flash_index_status(h, nil, 48, nil), invalid)
            var rec = CFlash.FlashFileChange(
                kind: 5, is_dir: 0, reserved: 0, path: FlashTextRef(), old_path: FlashTextRef())
            var batch = FlashFileBatch(
                struct_size: UInt32(MemoryLayout<FlashFileBatch>.size), record_size: 20, records: nil, count: 1,
                text: nil, text_len: 0, cursor: 0)
            withUnsafePointer(to: &rec) { r in
                batch.records = r
                c.want("flash_files_changed.out_skipped", flash_files_changed(h, &batch, nil, nil), invalid)
            }
            c.want("flash_quicklink_add.out_id", flash_quicklink_add(h, tp, 1, tp, 1, nil, nil), invalid)
            c.want(
                "flash_snippet_add.out_id",
                kw.withUnsafeBufferPointer { flash_snippet_add(h, tp, 1, $0.baseAddress, $0.count, tp, 1, nil, nil) },
                invalid)
            c.want("flash_clip_clear.out_removed", flash_clip_clear(h, 0, 0, nil, nil), invalid)
            c.want("flash_calc_history_clear.out_removed", flash_calc_history_clear(h, nil, nil), invalid)
            c.want("flash_version.out_abi", flash_version(nil, nil), invalid)
            c.want("flash_build_version.out", flash_build_version(nil, nil), invalid)
            c.want("flash_store_schema_version.out_known", flash_store_schema_version(nil, &u, nil), invalid)
            c.want("flash_store_schema_version.out_min_compat", flash_store_schema_version(&u, nil, nil), invalid)
            c.want(
                "flash_store_prepare_downgrade.out_backup_created",
                dir.withUnsafeBufferPointer { d in
                    flash_store_prepare_downgrade(FlashStr(ptr: d.baseAddress, len: d.count), 30, nil, nil)
                }, invalid)
            c.want(
                "flash_core_new.out_core",
                dir.withUnsafeBufferPointer { d in
                    var cfg = FlashConfig()
                    cfg.struct_size = 48
                    cfg.data_dir = FlashStr(ptr: d.baseAddress, len: d.count)
                    return flash_core_new(&cfg, nil, nil)
                }, invalid)
            c.want(
                "flash_setting_describe.out_info",
                flash_setting_describe(h, 0, nil, MemoryLayout<FlashSettingInfo>.size, nil), invalid)
            c.want("flash_shortcuts_dangling.out_aliases", flash_shortcuts_dangling(h, nil, &u, nil), invalid)
            c.want("flash_shortcuts_dangling.out_hotkeys", flash_shortcuts_dangling(h, &u, nil, nil), invalid)
            var home = CFlash.FlashHomeRequest(struct_size: 12, suggestion_limit: 0, flags: 0, fill_rows: 0)
            var sections = CFlash.FlashHomeSections()
            var block: UnsafeMutablePointer<FlashResultHeader>?
            c.want("flash_home.out_block", flash_home(h, &home, nil, &sections, 16, nil), invalid)
            c.want("flash_home.out_sections", flash_home(h, &home, &block, nil, 16, nil), invalid)
            c.want("flash_row_item_key.out_key", flash_row_item_key(h, 1, 1, 0, nil, nil), invalid)
            c.want("flash_pin_list.out_list", flash_pin_list(h, nil, nil), invalid)
            c.want("flash_command_list.out_list", flash_command_list(h, nil, nil), invalid)
            c.want("flash_row_actions.out_list", flash_row_actions(h, 1, 1, 0, nil, nil), invalid)
            c.want("flash_row_action_shortcuts.out_list", flash_row_action_shortcuts(h, nil, nil), invalid)
            c.want("flash_index_roots.out_list", flash_index_roots(h, nil, nil), invalid)
            c.want("flash_block_sections.out", flash_block_sections(h, 1, 1, nil, 16, nil), invalid)
            c.want("flash_fallback_list.out_list", flash_fallback_list(h, nil, nil), invalid)
            c.want("flash_plugin_list.out_list", flash_plugin_list(h, nil, nil), invalid)
            c.want("flash_timer_list.out_list", flash_timer_list(h, nil, nil), invalid)
        }
    }

    static func badUtf8(_ c: Case, _ h: OpaquePointer) {
        let bad: [UInt8] = [0xff]
        let key = bytes("core.learning")
        let item = bytes("apps:com.apple.Safari")
        let url = bytes("https://x/{query}")
        c.want("search text", search(h, SearchInput(text: bad)), invalid)
        bad.withUnsafeBufferPointer { b in
            let bp = b.baseAddress
            var out = FlashStr(ptr: nil, len: 0)
            var id: Int64 = 0
            c.want("setting key", st { flash_setting_get(h, bp, 1, &out, $0) }, invalid)
            c.want(
                "setting value",
                key.withUnsafeBufferPointer { k in st { flash_setting_set(h, k.baseAddress, k.count, bp, 1, $0) } },
                invalid)
            c.want(
                "quicklink name",
                url.withUnsafeBufferPointer { u in st { flash_quicklink_add(h, bp, 1, u.baseAddress, u.count, &id, $0) }
                }, invalid)
            c.want(
                "alias",
                item.withUnsafeBufferPointer { i in st { flash_alias_add(h, i.baseAddress, i.count, bp, 1, $0) } },
                invalid)
            c.want(
                "hotkey combo",
                item.withUnsafeBufferPointer { i in st { flash_hotkey_set(h, i.baseAddress, i.count, bp, 1, $0) } },
                invalid)
            let idb = bytes("com.x")
            let launch = bytes("/x")
            c.want(
                "app record name",
                idb.withUnsafeBufferPointer { i in
                    launch.withUnsafeBufferPointer { lb in
                        var app = FlashAppRecord(
                            stable_id: FlashStr(ptr: i.baseAddress, len: i.count), name: FlashStr(ptr: bp, len: 1),
                            alt_names: nil, alt_count: 0, launch: FlashStr(ptr: lb.baseAddress, len: lb.count),
                            icon_key: FlashStr(), modified_ms: 0)
                        return st { flash_apps_sync(h, &app, 1, MemoryLayout<FlashAppRecord>.size, $0) }
                    }
                }, invalid)
            let text = bytes("text")
            c.want(
                "clip source_app",
                text.withUnsafeBufferPointer { tb in
                    var it = FlashClipItem(
                        struct_size: UInt32(MemoryLayout<FlashClipItem>.size), kind: 1,
                        text: FlashStr(ptr: tb.baseAddress, len: tb.count), html: FlashBytes(), rtf: FlashBytes(),
                        png: FlashBytes(),
                        paths: nil, path_count: 0, source_app: FlashStr(ptr: bp, len: 1))
                    return st { flash_clipboard_changed(h, &it, $0) }
                }, invalid)
        }
        c.want("data_dir", coreNew(48, bad).0, invalid)
    }

    static func structSizes(_ c: Case, _ h: OpaquePointer, _ p: ScenarioPlayer) {
        let full = UInt32(MemoryLayout<FlashSearchRequest>.size)
        // Zero padding past the struct, as a newer app sends.
        // 39 is below the first request's 40 bytes; 40 to 55 is an older app's request and passes.
        for (size, want) in [(UInt32(39), invalid), (full + 64, "ok")] {
            let text = bytes("sa")
            let s: UInt32 = text.withUnsafeBufferPointer { tb in
                let buf = UnsafeMutableRawPointer.allocate(byteCount: Int(full) + 64, alignment: 8)
                defer { buf.deallocate() }
                buf.initializeMemory(as: UInt8.self, repeating: 0, count: Int(full) + 64)
                buf.storeBytes(
                    of: FlashSearchRequest(
                        struct_size: size, text: FlashStr(ptr: tb.baseAddress, len: tb.count), scope: 0, limit: 0,
                        offset: 0, plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0,
                        tag: FlashStr(ptr: nil, len: 0), filter: FlashStr(ptr: nil, len: 0),
                        cursor: FlashStr(ptr: nil, len: 0)),
                    as: FlashSearchRequest.self)
                var q: UInt64 = 0
                return st { flash_search(h, buf.assumingMemoryBound(to: FlashSearchRequest.self), &q, $0) }
            }
            c.want("FlashSearchRequest size \(size)", s, want)
        }
        let clipFull = UInt32(MemoryLayout<FlashClipItem>.size)
        for (size, want) in [(clipFull - 1, invalid), (clipFull + 64, "ok")] {
            let text = bytes("padded clip \(size)")
            let s: UInt32 = text.withUnsafeBufferPointer { tb in
                let buf = UnsafeMutableRawPointer.allocate(byteCount: Int(clipFull) + 64, alignment: 8)
                defer { buf.deallocate() }
                buf.initializeMemory(as: UInt8.self, repeating: 0, count: Int(clipFull) + 64)
                buf.storeBytes(
                    of: FlashClipItem(
                        struct_size: size, kind: 1, text: FlashStr(ptr: tb.baseAddress, len: tb.count),
                        html: FlashBytes(), rtf: FlashBytes(), png: FlashBytes(), paths: nil, path_count: 0,
                        source_app: FlashStr()),
                    as: FlashClipItem.self)
                return st { flash_clipboard_changed(h, buf.assumingMemoryBound(to: FlashClipItem.self), $0) }
            }
            c.want("FlashClipItem size \(size)", s, want)
        }
        var rec = CFlash.FlashFileChange(
            kind: 5, is_dir: 0, reserved: 0, path: FlashTextRef(), old_path: FlashTextRef())
        for (size, want) in [(UInt32(47), invalid), (UInt32(48 + 64), "ok")] {
            let s: UInt32 = withUnsafePointer(to: &rec) { r in
                let buf = UnsafeMutableRawPointer.allocate(byteCount: 48 + 64, alignment: 8)
                defer { buf.deallocate() }
                buf.initializeMemory(as: UInt8.self, repeating: 0, count: 48 + 64)
                buf.storeBytes(
                    of: FlashFileBatch(
                        struct_size: size, record_size: 20, records: r, count: 1, text: nil, text_len: 0, cursor: 0),
                    as: FlashFileBatch.self)
                var skipped: UInt32 = 0
                return st { flash_files_changed(h, buf.assumingMemoryBound(to: FlashFileBatch.self), &skipped, $0) }
            }
            c.want("FlashFileBatch size \(size)", s, want)
        }
        let dir = bytes(p.scratch.url.path + "/config-size")
        c.want("FlashConfig size 39", coreNew(39, dir).0, invalid)
        let (s, made) = coreNew(48 + 64, dir)
        c.want("FlashConfig size 112", s, "ok")
        if s == 0, let made { flash_core_free(made) }
        let (sFull, madeFull) = coreNew(UInt32(MemoryLayout<FlashConfig>.size), dir)
        c.want("FlashConfig size 120", sFull, "ok")
        if sFull == 0, let madeFull { flash_core_free(madeFull) }
        var status = FlashIndexStatus()
        c.want("flash_index_status out_size 47", st { flash_index_status(h, &status, 47, $0) }, invalid)
    }

    static func limits(_ c: Case, _ h: OpaquePointer, _ p: ScenarioPlayer, _ l: Int) {
        c.want("limit 51", search(h, SearchInput(text: bytes("a"), limit: 51)), invalid)
        c.want("limit 50 offset 451", search(h, SearchInput(text: bytes("a"), limit: 50, offset: 451)), invalid)
        var long = [UInt8](repeating: UInt8(ascii: "a"), count: 1023)
        long += Array(String(repeating: "ç", count: 240).utf8)
        c.want("1500-byte query", search(h, SearchInput(text: long)), "ok")
    }

    static func unknownEnums(_ c: Case, _ h: OpaquePointer) {
        c.want("scope 99", search(h, SearchInput(text: bytes("a"), scope: 99)), invalid)
        var action = CFlash.FlashAction()
        c.want("pick 15", st { flash_activate(h, 1, 1, 0, 15, &action, $0) }, invalid)
        var d = FlashKeyDecision()
        c.want("key kind 0", st { flash_key_typed(h, 0, 0, &d, $0) }, invalid)
        c.want("key kind 9", st { flash_key_typed(h, 9, 0, &d, $0) }, invalid)
        let text = bytes("kind nine")
        c.want(
            "clip kind 9",
            text.withUnsafeBufferPointer { tb in
                var it = FlashClipItem(
                    struct_size: UInt32(MemoryLayout<FlashClipItem>.size), kind: 9,
                    text: FlashStr(ptr: tb.baseAddress, len: tb.count), html: FlashBytes(), rtf: FlashBytes(),
                    png: FlashBytes(),
                    paths: nil, path_count: 0, source_app: FlashStr())
                return st { flash_clipboard_changed(h, &it, $0) }
            }, invalid)
        var removed: UInt64 = 0
        c.want("clear mode 5", st { flash_clip_clear(h, 5, 1, &removed, $0) }, invalid)
        c.want("file change kind 9", batchStatus(h, [(9, 0, (0, 8), (0, 0), 0)], bytes("/x/y.txt")), invalid)
        c.want("is_dir 2", batchStatus(h, [(1, 2, (0, 8), (0, 0), 0)], bytes("/x/y.txt")), invalid)
    }

    static func batchStatus(
        _ h: OpaquePointer, _ recs: [(UInt8, UInt8, (UInt32, UInt32), (UInt32, UInt32), UInt16)],
        _ text: [UInt8], recordSize: UInt32 = 20
    ) -> UInt32 {
        let native = recs.map {
            CFlash.FlashFileChange(
                kind: $0.0, is_dir: $0.1, reserved: $0.4, path: FlashTextRef(offset: $0.2.0, len: $0.2.1),
                old_path: FlashTextRef(offset: $0.3.0, len: $0.3.1))
        }
        return text.withUnsafeBufferPointer { t in
            native.withUnsafeBufferPointer { r in
                var batch = FlashFileBatch(
                    struct_size: 48, record_size: recordSize, records: r.baseAddress, count: r.count,
                    text: t.baseAddress, text_len: t.count, cursor: 0)
                var skipped: UInt32 = 0
                return st { flash_files_changed(h, &batch, &skipped, $0) }
            }
        }
    }

    static func configAndCoreNew(_ c: Case, _ p: ScenarioPlayer) async throws {
        let base = p.scratch.url.path + "/core-new"
        try p.mkdirs(base)
        let comma = UInt32(UInt8(ascii: ","))
        for (size, want) in [(UInt32(40), "4.5"), (41, "4.5"), (42, "4.5"), (43, "4.5"), (44, "4,5")] {
            let rec = RawRecorder(wake: p.recorders[0].wake)
            let (s, made) = coreNew(size, bytes(base + "/size-\(size)"), sep: comma, callback: true, recorder: rec)
            c.want("FlashConfig size \(size)", s, "ok")
            guard s == 0, let made else { continue }
            rec.state.withLock { $0.core = UInt(bitPattern: made) }
            var q: UInt64 = 0
            _ = bytes("9/2").withUnsafeBufferPointer { b in
                var req = FlashSearchRequest(
                    struct_size: 40, text: FlashStr(ptr: b.baseAddress, len: b.count), scope: 0, limit: 0, offset: 0,
                    plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                    filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
                return st { flash_search(made, &req, &q, $0) }
            }
            let title: String? = try? await p.wait(10, "the 9/2 block") {
                rec.state.withLock { st in
                    st.blocks.first { $0.queryNo == q }.map { $0.rows.first { $0.kind == 5 }?.title ?? "" }
                }
            }
            flash_core_free(made)
            if title != want { c.failures.append("size \(size): 9/2 shows \(title ?? "nothing"), expected \(want)") }
        }
        c.want("decimal_separator ';'", coreNew(48, bytes(base + "/sep"), sep: UInt32(UInt8(ascii: ";"))).0, invalid)
        let (emptyStatus, emptyCore) = coreNew(48, [])
        c.want("empty data_dir", emptyStatus, invalid)
        if emptyCore != nil { c.failures.append("*out_core is not NULL after a failure") }
        try p.writeFile(base + "/plain-file", [UInt8(ascii: "x")])
        c.want("data_dir is a file", coreNew(48, bytes(base + "/plain-file")).0, "io")
        let (s, made) = coreNew(48, bytes(base + "/no-callback"))
        c.want("NULL callback", s, "ok")
        if s == 0, let made {
            c.want("search without a callback", search(made, SearchInput(text: bytes("sa"))), "ok")
            c.want("flush without a callback", st { flash_core_flush(made, 5000, $0) }, "ok")
            flash_core_free(made)
        }
    }

    static func nullWithLength(_ c: Case, _ h: OpaquePointer) {
        let k = bytes("core.learning")
        let item = bytes("apps:x")
        let t = bytes("x")
        k.withUnsafeBufferPointer { kb in
            item.withUnsafeBufferPointer { ib in
                t.withUnsafeBufferPointer { tb in
                    var req = FlashSearchRequest(
                        struct_size: 40, text: FlashStr(ptr: nil, len: 3), scope: 0, limit: 0, offset: 0,
                        plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                        filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
                    var q: UInt64 = 0
                    var s = FlashStr()
                    var id: Int64 = 0
                    c.want("search text", st { flash_search(h, &req, &q, $0) }, invalid)
                    c.want("setting key", st { flash_setting_get(h, nil, 4, &s, $0) }, invalid)
                    c.want("setting value", st { flash_setting_set(h, kb.baseAddress, kb.count, nil, 4, $0) }, invalid)
                    c.want("quicklink name", st { flash_quicklink_add(h, nil, 2, tb.baseAddress, 1, &id, $0) }, invalid)
                    c.want("alias", st { flash_alias_add(h, ib.baseAddress, ib.count, nil, 2, $0) }, invalid)
                    c.want("combo", st { flash_hotkey_set(h, ib.baseAddress, ib.count, nil, 2, $0) }, invalid)
                    c.want(
                        "snippet text",
                        st { flash_snippet_add(h, tb.baseAddress, 1, ib.baseAddress, 4, nil, 3, &id, $0) }, invalid)
                    c.want("flash_key_typed keys", st { flash_key_typed(h, 1, 0x61, nil, $0) }, invalid)
                    c.want(
                        "flash_apps_sync records",
                        st { flash_apps_sync(h, nil, 2, MemoryLayout<FlashAppRecord>.size, $0) }, invalid)
                    c.want(
                        "flash_apps_changed removed",
                        st { flash_apps_changed(h, nil, 0, MemoryLayout<FlashAppRecord>.size, nil, 2, $0) }, invalid)
                    var removed = FlashStr(ptr: nil, len: 2)
                    c.want(
                        "flash_apps_changed removed id",
                        st { flash_apps_changed(h, nil, 0, MemoryLayout<FlashAppRecord>.size, &removed, 1, $0) },
                        invalid)
                    var b1 = FlashFileBatch(
                        struct_size: 48, record_size: 20, records: nil, count: 1, text: tb.baseAddress, text_len: 1,
                        cursor: 0)
                    var skipped: UInt32 = 0
                    c.want("FlashFileBatch.records", st { flash_files_changed(h, &b1, &skipped, $0) }, invalid)
                    var rec = CFlash.FlashFileChange(
                        kind: 1, is_dir: 0, reserved: 0, path: FlashTextRef(offset: 0, len: 3), old_path: FlashTextRef()
                    )
                    withUnsafePointer(to: &rec) { r in
                        var b2 = FlashFileBatch(
                            struct_size: 48, record_size: 20, records: r, count: 1, text: nil, text_len: 3, cursor: 0)
                        c.want("FlashFileBatch.text", st { flash_files_changed(h, &b2, &skipped, $0) }, invalid)
                    }
                    c.want("flash_log msg", st { flash_log(2, 0, nil, 3, $0) }, invalid)
                }
            }
        }
    }

    static func recordSizes(_ c: Case, _ h: OpaquePointer) {
        let full = MemoryLayout<FlashAppRecord>.size
        let id = bytes("com.size")
        let name = bytes("Sized")
        let launch = bytes("/Applications/X.app")
        id.withUnsafeBufferPointer { i in
            name.withUnsafeBufferPointer { n in
                launch.withUnsafeBufferPointer { lb in
                    let app = FlashAppRecord(
                        stable_id: FlashStr(ptr: i.baseAddress, len: i.count),
                        name: FlashStr(ptr: n.baseAddress, len: n.count),
                        alt_names: nil, alt_count: 0, launch: FlashStr(ptr: lb.baseAddress, len: lb.count),
                        icon_key: FlashStr(), modified_ms: 0)
                    let buf = UnsafeMutableRawPointer.allocate(byteCount: full + 16, alignment: 8)
                    defer { buf.deallocate() }
                    buf.initializeMemory(as: UInt8.self, repeating: 0, count: full + 16)
                    buf.storeBytes(of: app, as: FlashAppRecord.self)
                    let recs = buf.assumingMemoryBound(to: FlashAppRecord.self)
                    c.want("apps_sync record_size - 1", st { flash_apps_sync(h, recs, 1, full - 1, $0) }, invalid)
                    c.want("apps_sync record_size + 16", st { flash_apps_sync(h, recs, 1, full + 16, $0) }, "ok")
                    c.want(
                        "apps_changed record_size - 1", st { flash_apps_changed(h, recs, 1, full - 1, nil, 0, $0) },
                        invalid)
                    c.want(
                        "apps_changed record_size + 16", st { flash_apps_changed(h, recs, 1, full + 16, nil, 0, $0) },
                        "ok")
                }
            }
        }
        c.want(
            "FlashFileBatch record_size 19", batchStatus(h, [(5, 0, (0, 0), (0, 0), 0)], [], recordSize: 19), invalid)
        let wide = UnsafeMutableRawPointer.allocate(byteCount: 28, alignment: 8)
        defer { wide.deallocate() }
        wide.initializeMemory(as: UInt8.self, repeating: 0, count: 28)
        wide.storeBytes(of: UInt8(5), as: UInt8.self)
        var batch = FlashFileBatch(
            struct_size: 48, record_size: 28, records: wide.assumingMemoryBound(to: CFlash.FlashFileChange.self),
            count: 1, text: nil, text_len: 0, cursor: 0)
        var skipped: UInt32 = 0
        c.want("FlashFileBatch record_size 28", st { flash_files_changed(h, &batch, &skipped, $0) }, "ok")
        var info = FlashSettingInfo()
        c.want(
            "setting_describe info_size - 1",
            st { flash_setting_describe(h, 0, &info, MemoryLayout<FlashSettingInfo>.size - 1, $0) }, invalid)
    }

    static func filesBatchRules(_ c: Case, _ h: OpaquePointer, _ p: ScenarioPlayer) {
        let root = p.scratch.url.path + "/root"
        let good = bytes(root + "/fresh.txt")
        let g = UInt32(good.count)
        let dots = bytes(root + "/a/../b.txt")
        let long = bytes(root + "/" + String(repeating: "x", count: 4097))
        c.want("reserved != 0", batchStatus(h, [(1, 0, (0, g), (0, 0), 1)], good), invalid)
        c.want("path past text_len", batchStatus(h, [(1, 0, (0, g + 1), (0, 0), 0)], good), invalid)
        c.want("old_path on CREATED", batchStatus(h, [(1, 0, (0, g), (0, g), 0)], good), invalid)
        c.want("RENAMED without old_path", batchStatus(h, [(3, 0, (0, g), (0, 0), 0)], good), invalid)
        c.want("RESCAN_ALL with a path", batchStatus(h, [(5, 0, (0, g), (0, 0), 0)], good), invalid)
        c.want("a .. component", batchStatus(h, [(1, 0, (0, UInt32(dots.count)), (0, 0), 0)], dots), invalid)
        c.want("a path over 4096 bytes", batchStatus(h, [(1, 0, (0, UInt32(long.count)), (0, 0), 0)], long), invalid)
    }

    static func appsRecordRules(_ c: Case, _ h: OpaquePointer, _ p: ScenarioPlayer, _ l: Int) throws {
        let core = try p.core(l)
        let many = AppRecord(
            stableID: "com.many", name: "Many", altNames: Array(repeating: "alt", count: 33), launch: "/x")
        c.want("33 alt names", (try? core.appsSync([many])) == nil ? 1 : 0, invalid)
        let id = bytes("com.null")
        id.withUnsafeBufferPointer { i in
            var app = FlashAppRecord(
                stable_id: FlashStr(ptr: i.baseAddress, len: i.count), name: FlashStr(ptr: i.baseAddress, len: i.count),
                alt_names: nil, alt_count: 2, launch: FlashStr(ptr: i.baseAddress, len: i.count), icon_key: FlashStr(),
                modified_ms: 0)
            c.want(
                "NULL alt_names with alt_count 2",
                st { flash_apps_sync(h, &app, 1, MemoryLayout<FlashAppRecord>.size, $0) }, invalid)
        }
        let both = AppRecord(stableID: "com.both", name: "Both", launch: "/x")
        c.want(
            "an id in added and removed", (try? core.appsChanged(added: [both], removed: ["com.both"])) == nil ? 1 : 0,
            invalid)
        let twice = [
            AppRecord(stableID: "com.twice", name: "First", launch: "/x"),
            AppRecord(stableID: "com.twice", name: "Second", launch: "/x"),
        ]
        c.want("a repeated stable_id", (try? core.appsSync(twice)) == nil ? 1 : 0, "ok")
    }

    static func callRanges(_ c: Case, _ h: OpaquePointer) {
        c.want("flush 0 ms", st { flash_core_flush(h, 0, $0) }, invalid)
        c.want("flush 60001 ms", st { flash_core_flush(h, 60001, $0) }, invalid)
        var removed: UInt64 = 0
        c.want("clip_clear before 0", st { flash_clip_clear(h, 1, 0, &removed, $0) }, invalid)
        c.want("clip_clear before -1", st { flash_clip_clear(h, 1, -1, &removed, $0) }, invalid)
        var list: UnsafeMutablePointer<FlashListHeader>?
        let a63 = [UInt8](repeating: UInt8(ascii: "a"), count: 63)
        let upper = [UInt8](repeating: UInt8(ascii: "A"), count: 64)
        let a64 = [UInt8](repeating: UInt8(ascii: "a"), count: 64)
        c.want(
            "clip_get 63 chars",
            a63.withUnsafeBufferPointer { b in st { flash_clip_get(h, b.baseAddress, 63, &list, $0) } }, invalid)
        c.want(
            "clip_get uppercase",
            upper.withUnsafeBufferPointer { b in st { flash_clip_get(h, b.baseAddress, 64, &list, $0) } }, invalid)
        c.want(
            "clip_get unknown id",
            a64.withUnsafeBufferPointer { b in st { flash_clip_get(h, b.baseAddress, 64, &list, $0) } }, "not_found")
        var d = FlashKeyDecision()
        c.want("CHAR 0xD800", st { flash_key_typed(h, 1, 0xD800, &d, $0) }, invalid)
        c.want("CHAR 0x110000", st { flash_key_typed(h, 1, 0x110000, &d, $0) }, invalid)
        c.want("BACKSPACE with ch", st { flash_key_typed(h, 2, 0x61, &d, $0) }, invalid)
    }

    static func logArguments(_ c: Case) {
        func log(_ level: UInt32, _ source: UInt32, _ msg: [UInt8]) -> UInt32 {
            msg.withUnsafeBufferPointer { m in st { flash_log(level, source, m.baseAddress, m.count, $0) } }
        }
        func initLog(_ dir: [UInt8], _ level: UInt32) -> UInt32 {
            dir.withUnsafeBufferPointer { d in st { flash_log_init(d.baseAddress, d.count, level, $0) } }
        }
        c.want("flash_log_init empty dir", initLog([], 2), invalid)
        c.want("flash_log_init non-UTF-8 dir", initLog([0xff], 2), invalid)
        c.want("flash_log_init level 9", initLog(bytes("/nonexistent-flash-log-dir"), 9), invalid)
        c.want("flash_log level 9", log(9, 0, bytes("m")), invalid)
        c.want("flash_log source 9", log(2, 9, bytes("m")), invalid)
        c.want("flash_log non-UTF-8 message", log(2, 0, [0xff]), invalid)
        c.want("flash_log valid", log(2, 0, bytes("scenario misuse.log_arguments")), "ok")
    }
}
