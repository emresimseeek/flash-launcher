using System.Runtime.InteropServices;
using System.Text;
using Flash.Core;
using Flash.Core.Native;
using FlashAction = Flash.Core.FlashAction;
using FlashCore = Flash.Core.Native.FlashCore;
using NativeFileChange = Flash.Core.Native.FlashFileChange;

namespace Flash.Bridge.Tests;

/// <summary>Steps with more moving parts.</summary>
internal sealed unsafe partial class ScenarioPlayer
{
    private static string RawSnippetAdd(nint h, byte[] name, byte[] kw, byte[] text)
    {
        long id = 0;
        fixed (byte* n = name, k = kw, t = text)
        {
            var np = n; var kp = k; var tp = t;
            return Raw.Name(Raw.Done(NativeMethods.flash_snippet_add((FlashCore*)h, np, (nuint)name.Length, kp, (nuint)kw.Length, tp, (nuint)text.Length, &id, Raw.E)));
        }
    }

    private string RawAppsSync(int l, List<AppRecord> apps)
    {
        // Only the raw-core scenarios use this: plain records without alt names.
        var strings = apps.SelectMany(a => new[] { a.StableId, a.Name, a.Launch }).Select(s => Encoding.UTF8.GetBytes(s)).ToList();
        var handles = strings.Select(s => GCHandle.Alloc(s, GCHandleType.Pinned)).ToList();
        try
        {
            FlashStr S(int i) => new() { ptr = (byte*)handles[i].AddrOfPinnedObject(), len = (nuint)strings[i].Length };
            var recs = new FlashAppRecord[apps.Count];
            for (var i = 0; i < apps.Count; i++)
            {
                recs[i] = new FlashAppRecord { stable_id = S(i * 3), name = S((i * 3) + 1), launch = S((i * 3) + 2) };
            }

            fixed (FlashAppRecord* r = recs)
            {
                var rp = r;
                return Raw.Name(Raw.Done(NativeMethods.flash_apps_sync((FlashCore*)_raw[l], rp, (nuint)recs.Length, (nuint)sizeof(FlashAppRecord), Raw.E)));
            }
        }
        finally
        {
            foreach (var h in handles)
            {
                h.Free();
            }
        }
    }

    private void Copy(Dictionary<string, object?> step, int l, long? rep)
    {
        var kind = (string)step["kind"]!;
        var one = (step.GetValueOrDefault("paths") as List<object?> ?? []).Select(p => Bytes(p, rep)).ToList();
        var times = (int)(step.GetValueOrDefault("paths_times") as long? ?? 1);
        var paths = Enumerable.Repeat(one, times).SelectMany(x => x).ToList();
        var source = Bytes(step.GetValueOrDefault("source_app"), rep);
        if (IsHex(step.GetValueOrDefault("text")) || (step.GetValueOrDefault("paths") as List<object?> ?? []).Any(IsHex))
        {
            // Bytes that are not UTF-8 reach the core only through the raw call.
            var text = Bytes(step.GetValueOrDefault("text"), rep);
            var handles = paths.Select(p => GCHandle.Alloc(p, GCHandleType.Pinned)).ToList();
            try
            {
                var strs = paths.Select((p, i) => new FlashStr { ptr = (byte*)handles[i].AddrOfPinnedObject(), len = (nuint)p.Length }).ToArray();
                var st = WithHandle(l, h =>
                {
                    fixed (byte* t = text, s = source)
                    fixed (FlashStr* ps = strs)
                    {
                        var item = new FlashClipItem
                        {
                            struct_size = (uint)sizeof(FlashClipItem),
                            kind = kind == "files" ? 3u : 1u,
                            text = new FlashStr { ptr = t, len = (nuint)text.Length },
                            paths = ps,
                            path_count = (nuint)strs.Length,
                            source_app = new FlashStr { ptr = s, len = (nuint)source.Length },
                        };
                        return Raw.Done(NativeMethods.flash_clipboard_changed((FlashCore*)h, &item, Raw.E));
                    }
                });
                CheckStatus(step, Raw.Name(st));
            }
            finally
            {
                foreach (var h in handles)
                {
                    h.Free();
                }
            }

            return;
        }

        ClipContent content = kind switch
        {
            "text" => new TextClip(
                Str(step.GetValueOrDefault("text"), rep),
                step.ContainsKey("html") ? Bytes(step["html"], rep) : null,
                step.ContainsKey("rtf") ? Bytes(step["rtf"], rep) : null),
            "image" => new ImageClip(step["png"] as string == "fixture:1x1" ? _pngFixture : System.Convert.FromHexString((string)step["png"]!)),
            "files" => new FilesClip(paths.Select(p => Encoding.UTF8.GetString(p)).ToList()),
            _ => throw Fail($"unknown copy kind {kind}"),
        };
        var c = CoreOf(l);
        var src = step.ContainsKey("source_app") ? Encoding.UTF8.GetString(source) : null;
        CheckStatus(step, Call(() => c.ClipboardChanged(content, src)));
    }

    private static readonly string[] _changeKinds = ["created", "removed", "renamed", "rescan_dir", "rescan_all"];

    private void FilesChanged(Dictionary<string, object?> step, int l, long? rep)
    {
        GuardRoots(l);
        var list = (step.GetValueOrDefault("changes") as List<object?> ?? []).Cast<Dictionary<string, object?>>().ToList();
        var e = ExpectOf(step);
        var cursor = (ulong)(step.GetValueOrDefault("cursor") as long? ?? 0);
        if (list.Any(c => IsHex(c.GetValueOrDefault("path")) || IsHex(c.GetValueOrDefault("old_path"))))
        {
            // A path that is not UTF-8 reaches the core only as event bytes, through the raw call.
            var text = new List<byte>();
            var recs = new List<NativeFileChange>();
            FlashTextRef Ref(object? v)
            {
                if (v == null)
                {
                    return default;
                }

                var b = Bytes(v, rep);
                var r = new FlashTextRef { offset = (uint)text.Count, len = (uint)b.Length };
                text.AddRange(b);
                return r;
            }

            foreach (var c in list)
            {
                var path = Ref(c.GetValueOrDefault("path"));
                var old = Ref(c.GetValueOrDefault("old_path"));
                recs.Add(new NativeFileChange { kind = (byte)(Array.IndexOf(_changeKinds, (string)c["kind"]!) + 1), is_dir = (byte)(c.GetValueOrDefault("is_dir") as bool? == true ? 1 : 0), path = path, old_path = old });
            }

            var tb = text.ToArray();
            var ra = recs.ToArray();
            var (st, skipped) = WithHandle(l, h =>
            {
                fixed (byte* t = tb)
                fixed (NativeFileChange* r = ra)
                {
                    uint sk = 0;
                    var batch = new FlashFileBatch { struct_size = 48, record_size = (uint)sizeof(NativeFileChange), records = r, count = (nuint)ra.Length, text = t, text_len = (nuint)tb.Length, cursor = cursor };
                    var s = Raw.Done(NativeMethods.flash_files_changed((FlashCore*)h, &batch, &sk, Raw.E));
                    return (s, sk);
                }
            });
            CheckStatus(step, Raw.Name(st));
            if (e.GetValueOrDefault("skipped") is long ws)
            {
                Eq("skipped", (long)skipped, ws);
            }

            return;
        }

        var changes = list.Select(c => new FileChange(
            (FileChangeKind)(Array.IndexOf(_changeKinds, (string)c["kind"]!) + 1),
            c.GetValueOrDefault("is_dir") as bool? ?? false,
            Str(c.GetValueOrDefault("path"), rep),
            Str(c.GetValueOrDefault("old_path"), rep))).ToArray();
        var core = CoreOf(l);
        var n = 0;
        CheckStatus(step, Call(() => n = core.FilesChanged(changes, cursor)));
        if (e.GetValueOrDefault("skipped") is long w)
        {
            Eq("skipped", (long)n, w);
        }
    }

    private void IndexStatusStep(Dictionary<string, object?> step, int l)
    {
        var e = ExpectOf(step);
        string state;
        ulong entries, cursor, skipped;
        HashSet<string> flags;
        if (_rawMode)
        {
            var s = default(FlashIndexStatus);
            CheckStatus(step, Raw.Name(Raw.Done(NativeMethods.flash_index_status((FlashCore*)_raw[l], &s, (uint)sizeof(FlashIndexStatus), Raw.E))));
            (state, entries, cursor, skipped, flags) = (Raw.States[Math.Min(s.state, 3)], s.entries, s.cursor, s.skipped, Raw.Flags(s.flags));
        }
        else
        {
            var c = CoreOf(l);
            var s = default(IndexStatus);
            CheckStatus(step, Call(() => s = c.GetIndexStatus()));
            (state, entries, cursor, skipped) = (Raw.States[(int)s.State], s.Entries, s.Cursor, s.Skipped);
            flags = [];
            if (s.IsStale)
            {
                flags.Add("stale");
            }

            if (s.WasDiscarded)
            {
                flags.Add("discarded");
            }

            if (s.IsTruncated)
            {
                flags.Add("truncated");
            }

            if (s.IsUnreachable)
            {
                flags.Add("unreachable");
            }
        }

        if (e.GetValueOrDefault("state") is string ws)
        {
            Eq("state", state, ws);
        }

        if (e.GetValueOrDefault("state_any") is List<object?> any && !any.Contains(state))
        {
            throw Fail($"state {state} not allowed");
        }

        if (e.GetValueOrDefault("entries") is long we)
        {
            Eq("entries", (long)entries, we);
        }

        if (e.GetValueOrDefault("entries_min") is long wem && (long)entries < wem)
        {
            throw Fail($"entries {entries} < {wem}");
        }

        if (e.GetValueOrDefault("flags") is List<object?> wf && !flags.SetEquals(wf.Cast<string>()))
        {
            throw Fail($"flags: got [{string.Join(",", flags)}]");
        }

        if (e.GetValueOrDefault("cursor") is long wc)
        {
            Eq("cursor", (long)cursor, wc);
        }

        if (e.GetValueOrDefault("skipped_total") is long wt)
        {
            Eq("skipped", (long)skipped, wt);
        }

        if (e.GetValueOrDefault("skipped_min") is long wm && (long)skipped < wm)
        {
            throw Fail($"skipped {skipped} < {wm}");
        }

        Bind(step, new IntBound((long)skipped));
    }

    private void Search(Dictionary<string, object?> step, int l, long? rep)
    {
        var text = Str(step["text"], rep);
        var scope = ScopeNumber(step.GetValueOrDefault("scope") as string ?? "root");
        CheckExtraBlock();
        var clipKinds = ClipKinds.All;
        if (step.GetValueOrDefault("clip_kinds") is List<object?> kindList)
        {
            foreach (var item in kindList.Cast<string>())
            {
                clipKinds |= item switch
                {
                    "text" => ClipKinds.Text,
                    "image" => ClipKinds.Image,
                    "files" => ClipKinds.Files,
                    _ => throw Fail($"unknown clip kind {item}"),
                };
            }
        }

        var (st, q) = SearchNo(
            l,
            text,
            scope,
            (uint)(step.GetValueOrDefault("limit") as long? ?? 0),
            (uint)(step.GetValueOrDefault("offset") as long? ?? 0),
            step.GetValueOrDefault("plugin") as string ?? "",
            clipKinds);
        CheckStatus(step, st);
        if (st != "ok")
        {
            return;
        }

        if (step.GetValueOrDefault("superseded") as bool? == true)
        {
            _bound["last"] = new QueryBound(l, q, []);
            Bind(step, new QueryBound(l, q, []));
            return;
        }

        var n = (int)(step.GetValueOrDefault("blocks") as long? ?? throw Fail("search needs blocks"));
        var got = TakeBlocks(l, q, n);
        _unchecked = (l, q);
        var e = ExpectOf(step);
        CheckBlock(got[^1], e);
        if (e.GetValueOrDefault("first") is Dictionary<string, object?> f)
        {
            try
            {
                CheckBlock(got[0], f);
            }
            catch (ScenarioFailure x)
            {
                throw Fail($"first block: {x.Message}");
            }
        }

        if (e.GetValueOrDefault("sections") is { } sections)
        {
            var want = sections as List<object?> ?? throw Fail("search sections are [results, files, fallbacks(, pinned)]");
            var c = CoreOf(l);
            BlockSections parts = default;
            Eq("block sections status", Call(() => parts = c.BlockSections(q, got[^1].BlockNo)), "ok");
            long[] gotParts = want.Count == 4
                ? [parts.Results, parts.Files, parts.Fallbacks, parts.Pinned]
                : [parts.Results, parts.Files, parts.Fallbacks];
            EqList("block sections", gotParts, want.Select(x => (long)x!));
        }

        _bound["last"] = new QueryBound(l, q, got);
        Bind(step, new QueryBound(l, q, got));
    }

    private void Activate(Dictionary<string, object?> step, int l)
    {
        var name = (step.GetValueOrDefault("query") as string ?? "last").TrimStart('$');
        var qb = _bound.GetValueOrDefault(name) as QueryBound ?? throw Fail($"{name} is not a bound query");
        var which = step.GetValueOrDefault("block") as string ?? "final";
        var block = which switch
        {
            "final" => qb.Blocks.LastOrDefault(),
            "first" => qb.Blocks.FirstOrDefault(),
            "zero" or "past_last" => null,
            _ => throw Fail($"unknown block {which}"),
        };
        var blockNo = which switch
        {
            "zero" => 0UL,
            "past_last" => (qb.Blocks.LastOrDefault()?.BlockNo ?? 0) + 1,
            _ => block?.BlockNo ?? 0,
        };
        var row = (int)(step.GetValueOrDefault("row") as long? ?? 0);
        if (step.GetValueOrDefault("title") is string t)
        {
            row = block?.Rows.FindIndex(r => Same(r.Title, t)) ?? -1;
            if (row < 0)
            {
                throw Fail($"no row titled {t}");
            }
        }

        var pick = PickOf(step.GetValueOrDefault("pick") as string ?? "primary");
        var c = CoreOf(l);
        var a = default(FlashAction);
        CheckStatus(step, Call(() => a = c.Activate(qb.QueryNo, blockNo, (uint)row, pick)));
        CheckAction(ExpectOf(step), a);
    }

    private void ClipGet(Dictionary<string, object?> step, int l)
    {
        var c = CoreOf(l);
        var id = Expand((string)step["id"]!);
        Clip? clip = null;
        CheckStatus(step, Call(() => clip = c.Clip(id)));
        if (clip == null)
        {
            return;
        }

        var e = ExpectOf(step);
        static bool Has(string? p) => !string.IsNullOrEmpty(p) && File.Exists(p);
        if (e.GetValueOrDefault("kind") is string k)
        {
            Eq("clip kind", new[] { "", "text", "image", "files" }[(int)clip.Kind], k);
        }

        if (e.GetValueOrDefault("text") is string t)
        {
            Eq("clip text", clip.Text, Expand(t));
        }

        if (e.GetValueOrDefault("source_app") is string s)
        {
            Eq("clip source_app", clip.SourceApp ?? "", s);
        }

        if (e.GetValueOrDefault("has_image") is bool hi)
        {
            Eq("has_image", Has(clip.ImagePath), hi);
        }

        if (e.GetValueOrDefault("has_html") is bool hh)
        {
            Eq("has_html", Has(clip.HtmlPath), hh);
        }

        if (e.GetValueOrDefault("has_rtf") is bool hr)
        {
            Eq("has_rtf", Has(clip.RtfPath), hr);
        }

        if (e.GetValueOrDefault("formats") is List<object?> f)
        {
            var got = new List<string>();
            if (clip.HtmlPath != null)
            {
                got.Add("html");
            }

            if (clip.RtfPath != null)
            {
                got.Add("rtf");
            }

            EqList("formats", got, f.Cast<string>());
        }
    }

    private void Parallel(Dictionary<string, object?> step, int l)
    {
        GuardRoots(l);
        var c = CoreOf(l);
        var threads = ((List<object?>)step["threads"]!).Cast<List<object?>>().ToList();
        var repeats = (int)(step.GetValueOrDefault("repeat") as long? ?? 1);
        // Every inner call resolved here, so the threads only call the wrapper.
        var plans = threads.Select(steps =>
            Enumerable.Range(0, repeats).SelectMany(r => steps.Cast<Dictionary<string, object?>>().Select(s => (Label: s.GetValueOrDefault("label") as string, Call: ParallelCall(s, c, r)))).ToList()).ToList();
        var results = new System.Collections.Concurrent.ConcurrentBag<(string? Label, string Status, ulong? Q)>();
        var workers = plans.Select(plan => new Thread(() =>
        {
            foreach (var (label, call) in plan)
            {
                var (st, q) = call();
                results.Add((label, st, q));
            }
        })).ToList();
        workers.ForEach(t => t.Start());
        workers.ForEach(t => t.Join());
        var e = ExpectOf(step);
        var newest = results.Where(r => r.Q != null).Select(r => r.Q!.Value).DefaultIfEmpty(0UL).Max();
        if (e.GetValueOrDefault("final_block_is_newest") as bool? == true && newest > 0)
        {
            _rec[l].Wait<object>(10, "the newest query's block", () => _rec[l].Blocks.Any(b => b.QueryNo == newest) ? true : null);
            lock (_rec[l].Gate)
            {
                if (_rec[l].Blocks[^1].QueryNo != newest)
                {
                    throw Fail("a block arrived after the newest query's");
                }

                var first = _rec[l].Blocks.Where(b => b.QueryNo == newest).Min(b => b.Seq);
                if (RecorderBlocks.LateOlderBlock(_rec[l].Blocks, newest, first) is { } late)
                {
                    throw Fail($"a block of query {late.QueryNo} arrived after the newest query's");
                }

                _rec[l].Blocks.RemoveAll(b => b.QueryNo <= newest);
            }

            // Only after the wait: before it, an older block may still legally arrive first.
            _floor = (l, newest);
        }
        else if (newest > 0)
        {
            lock (_rec[l].Gate)
            {
                _rec[l].Blocks.RemoveAll(b => b.QueryNo <= newest);
            }
        }

        if (results.FirstOrDefault(r => r.Status.StartsWith("error", StringComparison.Ordinal)) is { Status: not null } bad && bad.Status.StartsWith("error", StringComparison.Ordinal))
        {
            throw Fail(bad.Status);
        }

        if (e.GetValueOrDefault("all_ok") as bool? == true && results.FirstOrDefault(r => r.Status != "ok") is { Status: not null } nok && nok.Status != "ok")
        {
            throw Fail($"parallel call {nok.Label} returned {nok.Status}");
        }

        if (e.GetValueOrDefault("ok_total") is Dictionary<string, object?> total)
        {
            var labels = ((List<object?>)total["labels"]!).Cast<string>().ToList();
            var oks = 0L;
            foreach (var r in results.Where(r => r.Label != null && labels.Contains(r.Label)))
            {
                if (r.Status == "ok")
                {
                    oks++;
                }
                else if (r.Status != "invalid_argument")
                {
                    throw Fail($"{r.Label} returned {r.Status}");
                }
            }

            Eq("ok_total", oks, (long)total["count"]!);
        }

        if (e.GetValueOrDefault("allowed_statuses") is Dictionary<string, object?> allowed)
        {
            foreach (var r in results)
            {
                if (r.Label != null && allowed.TryGetValue(r.Label, out var set))
                {
                    if (!((List<object?>)set!).Contains(r.Status))
                    {
                        throw Fail($"{r.Label} returned {r.Status}");
                    }
                }
                else if (!e.ContainsKey("all_ok") && r.Status != "ok")
                {
                    throw Fail($"{r.Label} returned {r.Status}");
                }
            }
        }
    }

    private Func<(string, ulong?)> ParallelCall(Dictionary<string, object?> s, Flash.Core.Core c, long rep)
    {
        static Func<(string, ulong?)> St(Action body) => () =>
        {
            try
            {
                body();
                return ("ok", null);
            }
            catch (FlashException e)
            {
                return (Raw.StatusNames[(int)e.Kind], null);
            }
        };
        switch ((string)s["op"]!)
        {
            case "search":
                {
                    var text = Str(s["text"], rep);
                    var scope = (SearchScope)ScopeNumber(s.GetValueOrDefault("scope") as string ?? "root");
                    var plugin = s.GetValueOrDefault("plugin") as string ?? "";
                    return () =>
                    {
                        try
                        {
                            return ("ok", c.Search(text, scope, plugin: plugin));
                        }
                        catch (FlashException e)
                        {
                            return (Raw.StatusNames[(int)e.Kind], null);
                        }
                    };
                }

            case "keys":
                {
                    var runes = Str(s["text"], rep).EnumerateRunes().ToList();
                    var want = ExpectOf(s).GetValueOrDefault("last") as Dictionary<string, object?>;
                    var wantText = want != null ? Expand((string)want["text"]!) : null;
                    var wantErase = want?.GetValueOrDefault("erase") as long?;
                    return () =>
                    {
                        for (var i = 0; i < runes.Count; i++)
                        {
                            try
                            {
                                var d = c.KeyTyped(KeyEvent.Character(runes[i]));
                                if (i + 1 == runes.Count && wantText != null)
                                {
                                    if (!d.Expand || d.Erase != wantErase || !Same(d.Text, wantText))
                                    {
                                        return ("error: the last key did not expand", null);
                                    }
                                }
                                else if (d.Expand)
                                {
                                    return ($"error: key {i} expanded", null);
                                }
                            }
                            catch (FlashException e)
                            {
                                return (Raw.StatusNames[(int)e.Kind], null);
                            }
                        }

                        return ("ok", null);
                    };
                }

            case "key":
                {
                    var k = Key(s.GetValueOrDefault("kind") as string, s.GetValueOrDefault("ch") as string);
                    return St(() => c.KeyTyped(k));
                }

            case "copy":
                {
                    var text = Str(s["text"], rep);
                    return St(() => c.ClipboardChanged(new TextClip(text)));
                }

            case "setting_get":
                {
                    var k = Str(s["key"], rep);
                    return St(() => c.GetSetting(k));
                }

            case "setting_set":
                {
                    var k = Str(s["key"], rep);
                    var v = Str(s["value"], rep, toml: true);
                    return St(() => c.SetSetting(k, v));
                }

            case "shortcuts_dangling":
                return St(() => c.GetDanglingShortcuts());
            case "index_status":
                return St(() => c.GetIndexStatus());
            case "flush":
                {
                    var ms = s.GetValueOrDefault("timeout_ms") as long? ?? 5000;
                    return St(() => c.Flush(TimeSpan.FromMilliseconds(ms)));
                }

            case "snippet_add":
                {
                    var (n, k, t) = (Str(s["name"], rep), Str(s["keyword"], rep), Str(s["text"], rep));
                    return St(() => c.AddSnippet(n, k, t));
                }

            case "alias_add":
                {
                    var (k, a) = (Str(s["item_key"], rep), Str(s["alias"], rep));
                    return St(() => c.AddAlias(a, k));
                }

            case "apps_sync":
                {
                    var list = AppList(s, rep);
                    return St(() => c.AppsSync(list));
                }

            case "apps_changed":
                {
                    var added = Apps(s.GetValueOrDefault("added") as List<object?> ?? [], rep);
                    var removed = (s.GetValueOrDefault("removed") as List<object?> ?? []).Select(x => Str(x, rep)).ToList();
                    return St(() => c.AppsChanged(added, removed));
                }

            case "files_changed":
                {
                    var changes = ((List<object?>)s["changes"]!).Cast<Dictionary<string, object?>>().Select(ch => new FileChange(
                        (FileChangeKind)(Array.IndexOf(_changeKinds, (string)ch["kind"]!) + 1), false, Str(ch["path"], rep), "")).ToArray();
                    return St(() => c.FilesChanged(changes, 0));
                }

            case "index_scan":
                return St(c.ScanFiles);
            case "activate":
                {
                    var name = (s.GetValueOrDefault("query") as string ?? "last").TrimStart('$');
                    var qb = _bound.GetValueOrDefault(name) as QueryBound ?? throw Fail($"{name} is not a bound query");
                    var b = qb.Blocks.LastOrDefault()?.BlockNo ?? 0;
                    var row = (uint)(s.GetValueOrDefault("row") as long? ?? 0);
                    return St(() => c.Activate(qb.QueryNo, b, row));
                }

            default:
                throw Fail($"{s["op"]} is not allowed in parallel");
        }
    }

    private void OnNextEvent(Dictionary<string, object?> step, int l)
    {
        var kind = Array.IndexOf(_eventNames, step["kind"] as string) + 1;
        if (kind <= 0)
        {
            throw Fail("on_next_event needs a kind");
        }

        var calls = ((List<object?>)step["calls"]!).Cast<Dictionary<string, object?>>().Select(c => (string)c["op"]! switch
        {
            "search" => new HookCall(HookKind.Search, Bytes(c["text"]), [], 0),
            "activate" => new HookCall(HookKind.ActivateRow0, [], [], 0),
            "setting_get" => new HookCall(HookKind.SettingGet, Bytes(c["key"]), [], 0),
            "setting_set" => new HookCall(HookKind.SettingSet, Bytes(c["key"]), Bytes(c["value"]), 0),
            "flush" => new HookCall(HookKind.Flush, [], [], (uint)(c.GetValueOrDefault("timeout_ms") as long? ?? 1000)),
            "key" => new HookCall(HookKind.Key, [], [], (uint)Rune.GetRuneAt(c.GetValueOrDefault("ch") as string ?? "a", 0).Value),
            "shortcuts_dangling" => new HookCall(HookKind.Dangling, [], [], 0),
            "index_status" => new HookCall(HookKind.IndexStatus, [], [], 0),
            "index_scan" => new HookCall(HookKind.IndexScan, [], [], 0),
            "clip_get" => new HookCall(HookKind.ClipGet, Encoding.UTF8.GetBytes(Expand((string)c["id"]!)), [], 0),
            "poll_search_until_cancelled" => new HookCall(HookKind.PollUntilCancelled, [], [], 0),
            var other => throw Fail($"{other} is not a hook call"),
        }).ToList();
        var r = _rec[l];
        lock (r.Gate)
        {
            r.HookKind = (uint)kind;
            r.HookCalls = calls;
            r.HookStarted = false;
            r.HookStatuses = null;
        }

        if (step.GetValueOrDefault("then_free") as bool? == true)
        {
            var (st, _) = Raw.SearchNo((FlashCore*)_raw[l], "zq"u8.ToArray());
            Eq("trigger search", Raw.Name(st), "ok");
            r.Wait<object>(10, "the hook to start", () => r.HookStarted ? true : null);
            // From the player's own thread, while the callback still runs.
            Free(l);
        }
    }
}
