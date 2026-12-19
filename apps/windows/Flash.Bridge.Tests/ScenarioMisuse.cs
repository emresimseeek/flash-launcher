using System.Runtime.InteropServices;
using System.Text;
using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Native.FlashCore;
using NativeFileChange = Flash.Core.Native.FlashFileChange;
using NativeFlashError = Flash.Core.Native.FlashError;

namespace Flash.Bridge.Tests;

internal static unsafe class Misuse
{
    private const string Invalid = "invalid_argument";

    private sealed class Case
    {
        public readonly List<string> Failures = [];

        public void Want(string what, FlashStatus got, string want)
        {
            if (Raw.Name(got) != want)
            {
                Failures.Add($"{what}: {Raw.Name(got)} instead of {want}");
            }
        }
    }

    private static byte[] B(string s) => Encoding.UTF8.GetBytes(s);

    private static (FlashStatus, nint) CoreNew(uint size, byte[] dir, uint sep = 0, Recorder? rec = null, GCHandle? ctx = null)
    {
        FlashCore* created = (FlashCore*)0xAAAA_AAAA;
        fixed (byte* d = dir)
        {
            var cfg = new FlashConfig
            {
                struct_size = size,
                data_dir = new FlashStr { ptr = d, len = (nuint)dir.Length },
                callback = rec != null ? &Raw.Callback : null,
                ctx = ctx is { } h ? (void*)GCHandle.ToIntPtr(h) : null,
                decimal_separator = sep,
            };
            var s = Raw.Done(NativeMethods.flash_core_new(&cfg, &created, Raw.E));
            return (s, (nint)created);
        }
    }

    internal static void Run(string name, ScenarioPlayer p, int l)
    {
        var c = new Case();
        switch (name)
        {
            case "null_core":
                NullCore(c);
                break;
            case "null_outs":
                p.WithHandle(l, h => NullOuts(c, (FlashCore*)h, p));
                break;
            case "bad_utf8_inputs":
                p.WithHandle(l, h => BadUtf8(c, (FlashCore*)h));
                p.WithHandle(l, h =>
                {
                    c.Want("a normal search after", Raw.Search((FlashCore*)h, B("sa")), "ok");
                    return 0;
                });
                break;
            case "struct_size_guards":
                p.WithHandle(l, h => StructSizes(c, (FlashCore*)h, p));
                break;
            case "limits":
                p.WithHandle(l, h => Limits(c, (FlashCore*)h));
                break;
            case "unknown_enum_values":
                p.WithHandle(l, h => UnknownEnums(c, (FlashCore*)h));
                break;
            case "free_null_noops":
                NativeMethods.flash_results_free(null);
                NativeMethods.flash_list_free(null);
                NativeMethods.flash_error_free(null);
                NativeMethods.flash_string_free(default);
                NativeMethods.flash_core_free(null);
                break;
            case "forced_panic":
                NativeFlashError* err = null;
                c.Want("flash_test_force_panic", NativeMethods.flash_test_force_panic(&err), "internal");
                if (err == null)
                {
                    c.Failures.Add("no error object for the panic");
                }
                else
                {
                    if (!Raw.Str(err->details).Contains("forced panic", StringComparison.Ordinal))
                    {
                        c.Failures.Add("details lack forced panic");
                    }

                    NativeMethods.flash_error_free(err);
                }

                break;
            case "config_and_core_new":
                ConfigAndCoreNew(c, p);
                break;
            case "null_with_length":
                p.WithHandle(l, h => NullWithLength(c, (FlashCore*)h));
                break;
            case "record_sizes":
                p.WithHandle(l, h => RecordSizes(c, (FlashCore*)h));
                break;
            case "files_batch_rules":
                p.WithHandle(l, h => FilesBatchRules(c, (FlashCore*)h, p));
                break;
            case "apps_record_rules":
                AppsRecordRules(c, p, l);
                break;
            case "call_argument_ranges":
                p.WithHandle(l, h => CallRanges(c, (FlashCore*)h));
                break;
            case "log_arguments":
                LogArguments(c);
                break;
            default:
                throw new ScenarioFailure($"unknown misuse case {name}");
        }

        if (c.Failures.Count > 0)
        {
            throw new ScenarioFailure(string.Join("; ", c.Failures));
        }
    }

    private static void NullCore(Case c)
    {
        FlashCore* n = null;
        var t = B("x");
        fixed (byte* tp = t)
        {
            var action = default(Flash.Core.Native.FlashAction);
            var s = default(FlashStr);
            FlashListHeader* list = null;
            long id = 0;
            uint u = 0, u2 = 0;
            ulong removed = 0;
            var d = default(FlashKeyDecision);
            var status = default(FlashIndexStatus);
            var info = default(FlashSettingInfo);
            var tt = tp;
            c.Want("flash_search", Raw.Search(n, t), Invalid);
            c.Want("flash_activate", Raw.Done(NativeMethods.flash_activate(n, 1, 1, 0, 0, &action, Raw.E)), Invalid);
            c.Want("flash_setting_get", Raw.Done(NativeMethods.flash_setting_get(n, tt, 1, &s, Raw.E)), Invalid);
            c.Want("flash_setting_set", Raw.Done(NativeMethods.flash_setting_set(n, tt, 1, tt, 1, Raw.E)), Invalid);
            c.Want("flash_setting_describe", Raw.Done(NativeMethods.flash_setting_describe(n, 0, &info, (nuint)sizeof(FlashSettingInfo), Raw.E)), Invalid);
            c.Want("flash_quicklink_add", Raw.Done(NativeMethods.flash_quicklink_add(n, tt, 1, tt, 1, &id, Raw.E)), Invalid);
            c.Want("flash_quicklink_update", Raw.Done(NativeMethods.flash_quicklink_update(n, 1, tt, 1, tt, 1, Raw.E)), Invalid);
            c.Want("flash_quicklink_remove", Raw.Done(NativeMethods.flash_quicklink_remove(n, 1, Raw.E)), Invalid);
            c.Want("flash_quicklink_list", Raw.Done(NativeMethods.flash_quicklink_list(n, &list, Raw.E)), Invalid);
            c.Want("flash_alias_add", Raw.Done(NativeMethods.flash_alias_add(n, tt, 1, tt, 1, Raw.E)), Invalid);
            c.Want("flash_alias_remove", Raw.Done(NativeMethods.flash_alias_remove(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_alias_list", Raw.Done(NativeMethods.flash_alias_list(n, &list, Raw.E)), Invalid);
            c.Want("flash_hotkey_set", Raw.Done(NativeMethods.flash_hotkey_set(n, tt, 1, tt, 1, Raw.E)), Invalid);
            c.Want("flash_hotkey_remove", Raw.Done(NativeMethods.flash_hotkey_remove(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_hotkey_list", Raw.Done(NativeMethods.flash_hotkey_list(n, &list, Raw.E)), Invalid);
            c.Want("flash_hotkey_fired", Raw.Done(NativeMethods.flash_hotkey_fired(n, tt, 1, &action, Raw.E)), Invalid);
            c.Want("flash_shortcuts_dangling", Raw.Done(NativeMethods.flash_shortcuts_dangling(n, &u, &u2, Raw.E)), Invalid);
            c.Want("flash_snippet_add", Raw.Done(NativeMethods.flash_snippet_add(n, tt, 1, tt, 1, tt, 1, &id, Raw.E)), Invalid);
            c.Want("flash_snippet_update", Raw.Done(NativeMethods.flash_snippet_update(n, 1, tt, 1, tt, 1, tt, 1, Raw.E)), Invalid);
            c.Want("flash_snippet_remove", Raw.Done(NativeMethods.flash_snippet_remove(n, 1, Raw.E)), Invalid);
            c.Want("flash_snippet_list", Raw.Done(NativeMethods.flash_snippet_list(n, &list, Raw.E)), Invalid);
            c.Want("flash_key_typed", Raw.Done(NativeMethods.flash_key_typed(n, 1, 'a', &d, Raw.E)), Invalid);
            var item = new FlashClipItem { struct_size = (uint)sizeof(FlashClipItem), kind = 1, text = new FlashStr { ptr = tt, len = 1 } };
            c.Want("flash_clipboard_changed", Raw.Done(NativeMethods.flash_clipboard_changed(n, &item, Raw.E)), Invalid);
            c.Want("flash_clip_get", Raw.Done(NativeMethods.flash_clip_get(n, tt, 1, &list, Raw.E)), Invalid);
            c.Want("flash_clip_delete", Raw.Done(NativeMethods.flash_clip_delete(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_clip_clear", Raw.Done(NativeMethods.flash_clip_clear(n, 0, 0, &removed, Raw.E)), Invalid);
            c.Want("flash_calc_history_delete", Raw.Done(NativeMethods.flash_calc_history_delete(n, tp, 1, Raw.E)), Invalid);
            c.Want("flash_calc_history_clear", Raw.Done(NativeMethods.flash_calc_history_clear(n, &removed, Raw.E)), Invalid);
            c.Want("flash_ranking_clear", Raw.Done(NativeMethods.flash_ranking_clear(n, Raw.E)), Invalid);
            c.Want("flash_core_flush", Raw.Done(NativeMethods.flash_core_flush(n, 100, Raw.E)), Invalid);
            c.Want("flash_index_scan", Raw.Done(NativeMethods.flash_index_scan(n, Raw.E)), Invalid);
            var batch = new FlashFileBatch { struct_size = 48, record_size = 20 };
            c.Want("flash_files_changed", Raw.Done(NativeMethods.flash_files_changed(n, &batch, &u, Raw.E)), Invalid);
            c.Want("flash_index_status", Raw.Done(NativeMethods.flash_index_status(n, &status, 48, Raw.E)), Invalid);
            var app = new FlashAppRecord { stable_id = new FlashStr { ptr = tt, len = 1 }, name = new FlashStr { ptr = tt, len = 1 }, launch = new FlashStr { ptr = tt, len = 1 } };
            c.Want("flash_apps_sync", Raw.Done(NativeMethods.flash_apps_sync(n, &app, 1, (nuint)sizeof(FlashAppRecord), Raw.E)), Invalid);
            c.Want("flash_apps_changed", Raw.Done(NativeMethods.flash_apps_changed(n, &app, 1, (nuint)sizeof(FlashAppRecord), null, 0, Raw.E)), Invalid);
            c.Want("flash_plugin_install", Raw.Done(NativeMethods.flash_plugin_install(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_plugin_install_box", Raw.Done(NativeMethods.flash_plugin_install_box(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_scripts_install", Raw.Done(NativeMethods.flash_scripts_install(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_plugin_remove", Raw.Done(NativeMethods.flash_plugin_remove(n, tt, 1, Raw.E)), Invalid);
            c.Want("flash_plugin_set_enabled", Raw.Done(NativeMethods.flash_plugin_set_enabled(n, tt, 1, 1, Raw.E)), Invalid);
            c.Want("flash_plugin_list", Raw.Done(NativeMethods.flash_plugin_list(n, &list, Raw.E)), Invalid);
            NativeMethods.flash_core_free(null);
        }
    }

    private static int NullOuts(Case c, FlashCore* h, ScenarioPlayer p)
    {
        var t = B("x");
        var key = B("core.learning");
        var kw = B("@@nullout");
        var id64 = Enumerable.Repeat((byte)'a', 64).ToArray();
        var dir = B(p.Data[0]);
        uint u = 0;
        fixed (byte* tp = t, kp = key, kwp = kw, ip = id64, dp = dir)
        {
            var req = new FlashSearchRequest { struct_size = (uint)sizeof(FlashSearchRequest), text = new FlashStr { ptr = tp, len = 1 } };
            c.Want("flash_search.out_query_no", NativeMethods.flash_search(h, &req, null, null), Invalid);
            c.Want("flash_activate.out_action", NativeMethods.flash_activate(h, 1, 1, 0, 0, null, null), Invalid);
            c.Want("flash_hotkey_fired.out_action", NativeMethods.flash_hotkey_fired(h, tp, 1, null, null), Invalid);
            c.Want("flash_quicklink_list.out_list", NativeMethods.flash_quicklink_list(h, null, null), Invalid);
            c.Want("flash_alias_list.out_list", NativeMethods.flash_alias_list(h, null, null), Invalid);
            c.Want("flash_hotkey_list.out_list", NativeMethods.flash_hotkey_list(h, null, null), Invalid);
            c.Want("flash_snippet_list.out_list", NativeMethods.flash_snippet_list(h, null, null), Invalid);
            c.Want("flash_clip_get.out_list", NativeMethods.flash_clip_get(h, ip, 64, null, null), Invalid);
            c.Want("flash_setting_get.out_value", NativeMethods.flash_setting_get(h, kp, (nuint)key.Length, null, null), Invalid);
            c.Want("flash_key_typed.out_decision", NativeMethods.flash_key_typed(h, 4, 0, null, null), Invalid);
            c.Want("flash_index_status.out_status", NativeMethods.flash_index_status(h, null, 48, null), Invalid);
            var rec = new NativeFileChange { kind = 5 };
            var batch = new FlashFileBatch { struct_size = 48, record_size = 20, records = &rec, count = 1 };
            c.Want("flash_files_changed.out_skipped", NativeMethods.flash_files_changed(h, &batch, null, null), Invalid);
            c.Want("flash_quicklink_add.out_id", NativeMethods.flash_quicklink_add(h, tp, 1, tp, 1, null, null), Invalid);
            c.Want("flash_snippet_add.out_id", NativeMethods.flash_snippet_add(h, tp, 1, kwp, (nuint)kw.Length, tp, 1, null, null), Invalid);
            c.Want("flash_clip_clear.out_removed", NativeMethods.flash_clip_clear(h, 0, 0, null, null), Invalid);
            c.Want("flash_calc_history_clear.out_removed", NativeMethods.flash_calc_history_clear(h, null, null), Invalid);
            c.Want("flash_version.out_abi", NativeMethods.flash_version(null, null), Invalid);
            c.Want("flash_build_version.out", NativeMethods.flash_build_version(null, null), Invalid);
            c.Want("flash_store_schema_version.out_known", NativeMethods.flash_store_schema_version(null, &u, null), Invalid);
            c.Want("flash_store_schema_version.out_min_compat", NativeMethods.flash_store_schema_version(&u, null, null), Invalid);
            c.Want("flash_store_prepare_downgrade.out_backup_created", NativeMethods.flash_store_prepare_downgrade(new FlashStr { ptr = dp, len = (nuint)dir.Length }, 30, null, null), Invalid);
            var cfg = new FlashConfig { struct_size = 48, data_dir = new FlashStr { ptr = dp, len = (nuint)dir.Length } };
            c.Want("flash_core_new.out_core", NativeMethods.flash_core_new(&cfg, null, null), Invalid);
            c.Want("flash_setting_describe.out_info", NativeMethods.flash_setting_describe(h, 0, null, (nuint)sizeof(FlashSettingInfo), null), Invalid);
            c.Want("flash_shortcuts_dangling.out_aliases", NativeMethods.flash_shortcuts_dangling(h, null, &u, null), Invalid);
            c.Want("flash_shortcuts_dangling.out_hotkeys", NativeMethods.flash_shortcuts_dangling(h, &u, null, null), Invalid);
            var home = new FlashHomeRequest { struct_size = 12 };
            FlashHomeSections sections;
            FlashResultHeader* block = null;
            c.Want("flash_home.out_block", NativeMethods.flash_home(h, &home, null, &sections, 16, null), Invalid);
            c.Want("flash_home.out_sections", NativeMethods.flash_home(h, &home, &block, null, 16, null), Invalid);
            c.Want("flash_row_item_key.out_key", NativeMethods.flash_row_item_key(h, 1, 1, 0, null, null), Invalid);
            c.Want("flash_pin_list.out_list", NativeMethods.flash_pin_list(h, null, null), Invalid);
            c.Want("flash_command_list.out_list", NativeMethods.flash_command_list(h, null, null), Invalid);
            c.Want("flash_row_actions.out_list", NativeMethods.flash_row_actions(h, 1, 1, 0, null, null), Invalid);
            c.Want("flash_row_action_shortcuts.out_list", NativeMethods.flash_row_action_shortcuts(h, null, null), Invalid);
            c.Want("flash_index_roots.out_list", NativeMethods.flash_index_roots(h, null, null), Invalid);
            c.Want("flash_block_sections.out", NativeMethods.flash_block_sections(h, 1, 1, null, 16, null), Invalid);
            c.Want("flash_fallback_list.out_list", NativeMethods.flash_fallback_list(h, null, null), Invalid);
            c.Want("flash_plugin_list.out_list", NativeMethods.flash_plugin_list(h, null, null), Invalid);
            c.Want("flash_timer_list.out_list", NativeMethods.flash_timer_list(h, null, null), Invalid);
        }

        return 0;
    }

    private static int BadUtf8(Case c, FlashCore* h)
    {
        var bad = new byte[] { 0xff };
        var key = B("core.learning");
        var item = B("apps:com.apple.Safari");
        var url = B("https://x/{query}");
        var idb = B("com.x");
        var launch = B("/x");
        var text = B("text");
        c.Want("search text", Raw.Search(h, bad), Invalid);
        fixed (byte* bp = bad, kp = key, ip = item, up = url, idp = idb, lp = launch, tp = text)
        {
            var b1 = bp; var k1 = kp; var i1 = ip; var u1 = up; var id1 = idp; var l1 = lp; var t1 = tp;
            var o = default(FlashStr);
            long id = 0;
            c.Want("setting key", Raw.Done(NativeMethods.flash_setting_get(h, b1, 1, &o, Raw.E)), Invalid);
            c.Want("setting value", Raw.Done(NativeMethods.flash_setting_set(h, k1, (nuint)key.Length, b1, 1, Raw.E)), Invalid);
            c.Want("quicklink name", Raw.Done(NativeMethods.flash_quicklink_add(h, b1, 1, u1, (nuint)url.Length, &id, Raw.E)), Invalid);
            c.Want("alias", Raw.Done(NativeMethods.flash_alias_add(h, i1, (nuint)item.Length, b1, 1, Raw.E)), Invalid);
            c.Want("hotkey combo", Raw.Done(NativeMethods.flash_hotkey_set(h, i1, (nuint)item.Length, b1, 1, Raw.E)), Invalid);
            var app = new FlashAppRecord { stable_id = new FlashStr { ptr = id1, len = (nuint)idb.Length }, name = new FlashStr { ptr = b1, len = 1 }, launch = new FlashStr { ptr = l1, len = (nuint)launch.Length } };
            c.Want("app record name", Raw.Done(NativeMethods.flash_apps_sync(h, &app, 1, (nuint)sizeof(FlashAppRecord), Raw.E)), Invalid);
            var it = new FlashClipItem { struct_size = (uint)sizeof(FlashClipItem), kind = 1, text = new FlashStr { ptr = t1, len = (nuint)text.Length }, source_app = new FlashStr { ptr = b1, len = 1 } };
            c.Want("clip source_app", Raw.Done(NativeMethods.flash_clipboard_changed(h, &it, Raw.E)), Invalid);
        }

        c.Want("data_dir", CoreNew(48, bad).Item1, Invalid);
        return 0;
    }

    private static int StructSizes(Case c, FlashCore* h, ScenarioPlayer p)
    {
        var full = (uint)sizeof(FlashSearchRequest);
        var text = B("sa");
        fixed (byte* tp = text)
        {
            var buf = stackalloc byte[(int)full + 64];
            // 39 is below the first request's 40 bytes; 40 to 55 is an older app's request and passes.
            foreach (var (size, want) in new[] { (39u, Invalid), (full + 64, "ok") })
            {
                // Zero padding past the struct, as a newer app sends.
                new Span<byte>(buf, (int)full + 64).Clear();
                *(FlashSearchRequest*)buf = new FlashSearchRequest { struct_size = size, text = new FlashStr { ptr = tp, len = 2 } };
                ulong q = 0;
                var b = buf;
                c.Want($"FlashSearchRequest size {size}", Raw.Done(NativeMethods.flash_search(h, (FlashSearchRequest*)b, &q, Raw.E)), want);
            }
        }

        var clipFull = (uint)sizeof(FlashClipItem);
        var clipBuf = stackalloc byte[(int)clipFull + 64];
        foreach (var (size, want) in new[] { (clipFull - 1, Invalid), (clipFull + 64, "ok") })
        {
            var t = B($"padded clip {size}");
            fixed (byte* tp = t)
            {
                var buf = clipBuf;
                new Span<byte>(buf, (int)clipFull + 64).Clear();
                *(FlashClipItem*)buf = new FlashClipItem { struct_size = size, kind = 1, text = new FlashStr { ptr = tp, len = (nuint)t.Length } };
                var b = buf;
                c.Want($"FlashClipItem size {size}", Raw.Done(NativeMethods.flash_clipboard_changed(h, (FlashClipItem*)b, Raw.E)), want);
            }
        }

        var rec = new NativeFileChange { kind = 5 };
        var batchBuf = stackalloc byte[48 + 64];
        foreach (var (size, want) in new[] { (47u, Invalid), (48u + 64, "ok") })
        {
            var buf = batchBuf;
            new Span<byte>(buf, 48 + 64).Clear();
            *(FlashFileBatch*)buf = new FlashFileBatch { struct_size = size, record_size = 20, records = &rec, count = 1 };
            uint skipped = 0;
            var b = buf;
            c.Want($"FlashFileBatch size {size}", Raw.Done(NativeMethods.flash_files_changed(h, (FlashFileBatch*)b, &skipped, Raw.E)), want);
        }

        var dir = B(Path.Combine(p.Scratch.Path, "config-size"));
        c.Want("FlashConfig size 39", CoreNew(39, dir).Item1, Invalid);
        var (s, made) = CoreNew(48 + 64, dir);
        c.Want("FlashConfig size 112", s, "ok");
        if (s == FlashStatus.Ok)
        {
            NativeMethods.flash_core_free((FlashCore*)made);
        }
        var (sFull, madeFull) = CoreNew((uint)sizeof(FlashConfig), dir);
        c.Want("FlashConfig size 120", sFull, "ok");
        if (sFull == FlashStatus.Ok)
        {
            NativeMethods.flash_core_free((FlashCore*)madeFull);
        }

        var status = default(FlashIndexStatus);
        c.Want("flash_index_status out_size 47", Raw.Done(NativeMethods.flash_index_status(h, &status, 47, Raw.E)), Invalid);
        return 0;
    }

    private static int Limits(Case c, FlashCore* h)
    {
        c.Want("limit 51", Raw.Search(h, B("a"), limit: 51), Invalid);
        c.Want("limit 50 offset 451", Raw.Search(h, B("a"), limit: 50, offset: 451), Invalid);
        var longQuery = Enumerable.Repeat((byte)'a', 1023).Concat(B(string.Concat(Enumerable.Repeat("ç", 240)))).ToArray();
        c.Want("1500-byte query", Raw.Search(h, longQuery), "ok");
        return 0;
    }

    private static FlashStatus Batch(FlashCore* h, NativeFileChange[] recs, byte[] text, uint recordSize = 20)
    {
        fixed (NativeFileChange* r = recs)
        fixed (byte* t = text)
        {
            var batch = new FlashFileBatch { struct_size = 48, record_size = recordSize, records = r, count = (nuint)recs.Length, text = t, text_len = (nuint)text.Length };
            uint skipped = 0;
            return Raw.Done(NativeMethods.flash_files_changed(h, &batch, &skipped, Raw.E));
        }
    }

    private static NativeFileChange Change(byte kind, byte isDir, uint off, uint len, uint oldOff = 0, uint oldLen = 0, ushort reserved = 0) => new()
    {
        kind = kind,
        is_dir = isDir,
        reserved = reserved,
        path = new FlashTextRef { offset = off, len = len },
        old_path = new FlashTextRef { offset = oldOff, len = oldLen },
    };

    private static int UnknownEnums(Case c, FlashCore* h)
    {
        c.Want("scope 99", Raw.Search(h, B("a"), scope: 99), Invalid);
        var action = default(Flash.Core.Native.FlashAction);
        c.Want("pick 15", Raw.Done(NativeMethods.flash_activate(h, 1, 1, 0, 15, &action, Raw.E)), Invalid);
        var d = default(FlashKeyDecision);
        c.Want("key kind 0", Raw.Done(NativeMethods.flash_key_typed(h, 0, 0, &d, Raw.E)), Invalid);
        c.Want("key kind 9", Raw.Done(NativeMethods.flash_key_typed(h, 9, 0, &d, Raw.E)), Invalid);
        var text = B("kind nine");
        fixed (byte* tp = text)
        {
            var it = new FlashClipItem { struct_size = (uint)sizeof(FlashClipItem), kind = 9, text = new FlashStr { ptr = tp, len = (nuint)text.Length } };
            c.Want("clip kind 9", Raw.Done(NativeMethods.flash_clipboard_changed(h, &it, Raw.E)), Invalid);
        }

        ulong removed = 0;
        c.Want("clear mode 5", Raw.Done(NativeMethods.flash_clip_clear(h, 5, 1, &removed, Raw.E)), Invalid);
        c.Want("file change kind 9", Batch(h, [Change(9, 0, 0, 8)], B("/x/y.txt")), Invalid);
        c.Want("is_dir 2", Batch(h, [Change(1, 2, 0, 8)], B("/x/y.txt")), Invalid);
        return 0;
    }

    private static void ConfigAndCoreNew(Case c, ScenarioPlayer p)
    {
        var dir = Path.Combine(p.Scratch.Path, "core-new");
        Directory.CreateDirectory(dir);
        foreach (var (size, want) in new[] { (40u, "4.5"), (41u, "4.5"), (42u, "4.5"), (43u, "4.5"), (44u, "4,5") })
        {
            var rec = new Recorder();
            var ctx = GCHandle.Alloc(rec);
            try
            {
                var (s, made) = CoreNew(size, B(Path.Combine(dir, $"size-{size}")), ',', rec, ctx);
                c.Want($"FlashConfig size {size}", s, "ok");
                if (s != FlashStatus.Ok)
                {
                    continue;
                }

                lock (rec.Gate)
                {
                    rec.Core = made;
                }

                var (_, q) = Raw.SearchNo((FlashCore*)made, B("9/2"));
                string? title = null;
                try
                {
                    title = rec.Wait<string>(10, "the 9/2 block", () =>
                        rec.Blocks.FirstOrDefault(b => b.QueryNo == q) is { } b ? b.Rows.FirstOrDefault(r => r.Kind == 5)?.Title ?? "" : null);
                }
                catch (ScenarioFailure)
                {
                }

                NativeMethods.flash_core_free((FlashCore*)made);
                if (title != want)
                {
                    c.Failures.Add($"size {size}: 9/2 shows {title ?? "nothing"}, expected {want}");
                }
            }
            finally
            {
                ctx.Free();
            }
        }

        c.Want("decimal_separator ';'", CoreNew(48, B(Path.Combine(dir, "sep")), ';').Item1, Invalid);
        var (es, ec) = CoreNew(48, []);
        c.Want("empty data_dir", es, Invalid);
        if (ec != 0)
        {
            c.Failures.Add("*out_core is not NULL after a failure");
        }

        File.WriteAllBytes(Path.Combine(dir, "plain-file"), [(byte)'x']);
        c.Want("data_dir is a file", CoreNew(48, B(Path.Combine(dir, "plain-file"))).Item1, "io");
        var (ns, nc) = CoreNew(48, B(Path.Combine(dir, "no-callback")));
        c.Want("NULL callback", ns, "ok");
        if (ns == FlashStatus.Ok)
        {
            c.Want("search without a callback", Raw.Search((FlashCore*)nc, B("sa")), "ok");
            c.Want("flush without a callback", Raw.Done(NativeMethods.flash_core_flush((FlashCore*)nc, 5000, Raw.E)), "ok");
            NativeMethods.flash_core_free((FlashCore*)nc);
        }
    }

    private static int NullWithLength(Case c, FlashCore* h)
    {
        var k = B("core.learning");
        var item = B("apps:x");
        var t = B("x");
        fixed (byte* kp = k, ip = item, tp = t)
        {
            var k1 = kp; var i1 = ip; var t1 = tp;
            var req = new FlashSearchRequest { struct_size = 40, text = new FlashStr { ptr = null, len = 3 } };
            ulong q = 0;
            var s = default(FlashStr);
            long id = 0;
            c.Want("search text", Raw.Done(NativeMethods.flash_search(h, &req, &q, Raw.E)), Invalid);
            c.Want("setting key", Raw.Done(NativeMethods.flash_setting_get(h, null, 4, &s, Raw.E)), Invalid);
            c.Want("setting value", Raw.Done(NativeMethods.flash_setting_set(h, k1, (nuint)k.Length, null, 4, Raw.E)), Invalid);
            c.Want("quicklink name", Raw.Done(NativeMethods.flash_quicklink_add(h, null, 2, t1, 1, &id, Raw.E)), Invalid);
            c.Want("alias", Raw.Done(NativeMethods.flash_alias_add(h, i1, (nuint)item.Length, null, 2, Raw.E)), Invalid);
            c.Want("combo", Raw.Done(NativeMethods.flash_hotkey_set(h, i1, (nuint)item.Length, null, 2, Raw.E)), Invalid);
            c.Want("snippet text", Raw.Done(NativeMethods.flash_snippet_add(h, t1, 1, i1, 4, null, 3, &id, Raw.E)), Invalid);
            c.Want("flash_key_typed keys", Raw.Done(NativeMethods.flash_key_typed(h, 1, 'a', null, Raw.E)), Invalid);
            c.Want("flash_apps_sync records", Raw.Done(NativeMethods.flash_apps_sync(h, null, 2, (nuint)sizeof(FlashAppRecord), Raw.E)), Invalid);
            c.Want("flash_apps_changed removed", Raw.Done(NativeMethods.flash_apps_changed(h, null, 0, (nuint)sizeof(FlashAppRecord), null, 2, Raw.E)), Invalid);
            var removed = new FlashStr { ptr = null, len = 2 };
            c.Want("flash_apps_changed removed id", Raw.Done(NativeMethods.flash_apps_changed(h, null, 0, (nuint)sizeof(FlashAppRecord), &removed, 1, Raw.E)), Invalid);
            var b1 = new FlashFileBatch { struct_size = 48, record_size = 20, records = null, count = 1, text = t1, text_len = 1 };
            uint skipped = 0;
            c.Want("FlashFileBatch.records", Raw.Done(NativeMethods.flash_files_changed(h, &b1, &skipped, Raw.E)), Invalid);
            var rec = Change(1, 0, 0, 3);
            var b2 = new FlashFileBatch { struct_size = 48, record_size = 20, records = &rec, count = 1, text = null, text_len = 3 };
            c.Want("FlashFileBatch.text", Raw.Done(NativeMethods.flash_files_changed(h, &b2, &skipped, Raw.E)), Invalid);
            c.Want("flash_log msg", Raw.Done(NativeMethods.flash_log(2, 0, null, 3, Raw.E)), Invalid);
        }

        return 0;
    }

    private static int RecordSizes(Case c, FlashCore* h)
    {
        var full = sizeof(FlashAppRecord);
        var id = B("com.size");
        var name = B("Sized");
        var launch = B("/Applications/X.app");
        fixed (byte* ip = id, np = name, lp = launch)
        {
            var buf = stackalloc byte[full + 16];
            new Span<byte>(buf, full + 16).Clear();
            *(FlashAppRecord*)buf = new FlashAppRecord { stable_id = new FlashStr { ptr = ip, len = (nuint)id.Length }, name = new FlashStr { ptr = np, len = (nuint)name.Length }, launch = new FlashStr { ptr = lp, len = (nuint)launch.Length } };
            var recs = (FlashAppRecord*)buf;
            c.Want("apps_sync record_size - 1", Raw.Done(NativeMethods.flash_apps_sync(h, recs, 1, (nuint)(full - 1), Raw.E)), Invalid);
            c.Want("apps_sync record_size + 16", Raw.Done(NativeMethods.flash_apps_sync(h, recs, 1, (nuint)(full + 16), Raw.E)), "ok");
            c.Want("apps_changed record_size - 1", Raw.Done(NativeMethods.flash_apps_changed(h, recs, 1, (nuint)(full - 1), null, 0, Raw.E)), Invalid);
            c.Want("apps_changed record_size + 16", Raw.Done(NativeMethods.flash_apps_changed(h, recs, 1, (nuint)(full + 16), null, 0, Raw.E)), "ok");
        }

        c.Want("FlashFileBatch record_size 19", Batch(h, [Change(5, 0, 0, 0)], [], 19), Invalid);
        var wide = stackalloc byte[28];
        new Span<byte>(wide, 28).Clear();
        wide[0] = 5;
        var batch = new FlashFileBatch { struct_size = 48, record_size = 28, records = (NativeFileChange*)wide, count = 1 };
        uint skipped = 0;
        c.Want("FlashFileBatch record_size 28", Raw.Done(NativeMethods.flash_files_changed(h, &batch, &skipped, Raw.E)), "ok");
        var info = default(FlashSettingInfo);
        c.Want("setting_describe info_size - 1", Raw.Done(NativeMethods.flash_setting_describe(h, 0, &info, (nuint)(sizeof(FlashSettingInfo) - 1), Raw.E)), Invalid);
        return 0;
    }

    private static int FilesBatchRules(Case c, FlashCore* h, ScenarioPlayer p)
    {
        var root = Path.Combine(p.Scratch.Path, "root");
        var good = B(root + "/fresh.txt");
        var g = (uint)good.Length;
        var dots = B(root + "/a/../b.txt");
        var longPath = B(root + "/" + new string('x', 4097));
        c.Want("reserved != 0", Batch(h, [Change(1, 0, 0, g, reserved: 1)], good), Invalid);
        c.Want("path past text_len", Batch(h, [Change(1, 0, 0, g + 1)], good), Invalid);
        c.Want("old_path on CREATED", Batch(h, [Change(1, 0, 0, g, 0, g)], good), Invalid);
        c.Want("RENAMED without old_path", Batch(h, [Change(3, 0, 0, g)], good), Invalid);
        c.Want("RESCAN_ALL with a path", Batch(h, [Change(5, 0, 0, g)], good), Invalid);
        c.Want("a .. component", Batch(h, [Change(1, 0, 0, (uint)dots.Length)], dots), Invalid);
        c.Want("a path over 4096 bytes", Batch(h, [Change(1, 0, 0, (uint)longPath.Length)], longPath), Invalid);
        return 0;
    }

    private static void AppsRecordRules(Case c, ScenarioPlayer p, int l)
    {
        var core = p.CoreOf(l);
        static FlashStatus Status(Action a)
        {
            try
            {
                a();
                return FlashStatus.Ok;
            }
            catch (FlashException e)
            {
                return (FlashStatus)e.Kind;
            }
        }

        c.Want("33 alt names", Status(() => core.AppsSync([new AppRecord("com.many", "Many", Enumerable.Repeat("alt", 33).ToList(), "/x", "", 0)])), Invalid);
        p.WithHandle(l, h =>
        {
            var id = B("com.null");
            fixed (byte* ip = id)
            {
                var app = new FlashAppRecord { stable_id = new FlashStr { ptr = ip, len = (nuint)id.Length }, name = new FlashStr { ptr = ip, len = (nuint)id.Length }, alt_count = 2, launch = new FlashStr { ptr = ip, len = (nuint)id.Length } };
                c.Want("NULL alt_names with alt_count 2", Raw.Done(NativeMethods.flash_apps_sync((FlashCore*)h, &app, 1, (nuint)sizeof(FlashAppRecord), Raw.E)), Invalid);
            }

            return 0;
        });
        c.Want("an id in added and removed", Status(() => core.AppsChanged([new AppRecord("com.both", "Both", [], "/x", "", 0)], ["com.both"])), Invalid);
        c.Want("a repeated stable_id", Status(() => core.AppsSync([new AppRecord("com.twice", "First", [], "/x", "", 0), new AppRecord("com.twice", "Second", [], "/x", "", 0)])), "ok");
    }

    private static int CallRanges(Case c, FlashCore* h)
    {
        c.Want("flush 0 ms", Raw.Done(NativeMethods.flash_core_flush(h, 0, Raw.E)), Invalid);
        c.Want("flush 60001 ms", Raw.Done(NativeMethods.flash_core_flush(h, 60001, Raw.E)), Invalid);
        ulong removed = 0;
        c.Want("clip_clear before 0", Raw.Done(NativeMethods.flash_clip_clear(h, 1, 0, &removed, Raw.E)), Invalid);
        c.Want("clip_clear before -1", Raw.Done(NativeMethods.flash_clip_clear(h, 1, -1, &removed, Raw.E)), Invalid);
        FlashListHeader* list = null;
        var a63 = Enumerable.Repeat((byte)'a', 63).ToArray();
        var upper = Enumerable.Repeat((byte)'A', 64).ToArray();
        var a64 = Enumerable.Repeat((byte)'a', 64).ToArray();
        fixed (byte* p63 = a63, pu = upper, p64 = a64)
        {
            var x = p63; var y = pu; var z = p64;
            c.Want("clip_get 63 chars", Raw.Done(NativeMethods.flash_clip_get(h, x, 63, &list, Raw.E)), Invalid);
            c.Want("clip_get uppercase", Raw.Done(NativeMethods.flash_clip_get(h, y, 64, &list, Raw.E)), Invalid);
            c.Want("clip_get unknown id", Raw.Done(NativeMethods.flash_clip_get(h, z, 64, &list, Raw.E)), "not_found");
        }

        var d = default(FlashKeyDecision);
        c.Want("CHAR 0xD800", Raw.Done(NativeMethods.flash_key_typed(h, 1, 0xD800, &d, Raw.E)), Invalid);
        c.Want("CHAR 0x110000", Raw.Done(NativeMethods.flash_key_typed(h, 1, 0x110000, &d, Raw.E)), Invalid);
        c.Want("BACKSPACE with ch", Raw.Done(NativeMethods.flash_key_typed(h, 2, 'a', &d, Raw.E)), Invalid);
        return 0;
    }

    private static void LogArguments(Case c)
    {
        static FlashStatus Log(uint level, uint source, byte[] msg)
        {
            fixed (byte* m = msg)
            {
                var mp = m;
                return Raw.Done(NativeMethods.flash_log(level, source, mp, (nuint)msg.Length, Raw.E));
            }
        }

        static FlashStatus Init(byte[] dir, uint level)
        {
            fixed (byte* d = dir)
            {
                var dp = d;
                return Raw.Done(NativeMethods.flash_log_init(dp, (nuint)dir.Length, level, Raw.E));
            }
        }

        c.Want("flash_log_init empty dir", Init([], 2), Invalid);
        c.Want("flash_log_init non-UTF-8 dir", Init([0xff], 2), Invalid);
        c.Want("flash_log_init level 9", Init(B("/nonexistent-flash-log-dir"), 9), Invalid);
        c.Want("flash_log level 9", Log(9, 0, B("m")), Invalid);
        c.Want("flash_log source 9", Log(2, 9, B("m")), Invalid);
        c.Want("flash_log non-UTF-8 message", Log(2, 0, [0xff]), Invalid);
        c.Want("flash_log valid", Log(2, 0, B("scenario misuse.log_arguments")), "ok");
    }
}
