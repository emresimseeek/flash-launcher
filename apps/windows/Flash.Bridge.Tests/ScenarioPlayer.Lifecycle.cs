using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Native.FlashCore;

namespace Flash.Bridge.Tests;

internal sealed unsafe partial class ScenarioPlayer
{
    private static readonly byte[] _pngFixture =
    [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3a, 0x7e, 0x9b,
        0x55, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x00, 0x00, 0x00,
        0x02, 0x00, 0x01, 0xe5, 0x27, 0xde, 0xfc, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
        0x42, 0x60, 0x82,
    ];

    private string Start(
        int l, string? sep, ulong flags, ulong flags2 = 0, byte[]? randomKey = null, bool hostServices = false)
    {
        CheckAfterFree(l);
        _afterFree[l] = null;
        _separator[l] = sep;
        _flags[l] = flags;
        _flags2[l] = flags2;
        _randomKey[l] = randomKey;
        _hostServicesOn[l] = hostServices;
        if (_rawMode)
        {
            var dir = Encoding.UTF8.GetBytes(Data[l]);
            FlashCore* created = null;
            FlashStatus s;
            fixed (byte* d = dir)
            {
                var cfg = new FlashConfig
                {
                    struct_size = (uint)sizeof(FlashConfig),
                    data_dir = new FlashStr { ptr = d, len = (nuint)dir.Length },
                    callback = &Raw.Callback,
                    ctx = (void*)GCHandle.ToIntPtr(_ctx[l]),
                    decimal_separator = sep == "," ? ',' : sep == "." ? '.' : 0u,
                    flags = flags,
                    flags2 = flags2,
                };
                if (randomKey is { Length: 32 })
                {
                    for (var i = 0; i < 32; i++)
                    {
                        cfg.random_key[i] = randomKey[i];
                    }
                }

                s = Raw.Done(NativeMethods.flash_core_new(&cfg, &created, Raw.E));
            }

            if (created != null)
            {
                _raw[l] = (nint)created;
                lock (_rec[l].Gate)
                {
                    _rec[l].Core = (nint)created;
                }
            }

            return Raw.Name(s);
        }

        var label = l;
        return Call(() => _cores[l] = new Flash.Core.Core(new CoreConfig
        {
            DataDir = Data[l],
            OnEvent = ev => Record(label, ev),
            DecimalSeparator = sep == "," ? DecimalSeparator.Comma : DecimalSeparator.Dot,
            Features = (CoreFeatures)flags,
            RandomKey = randomKey,
            HostServices = hostServices ? _hostServices[l] : null,
            Features2 = (CoreFeatures2)flags2,
        }));
    }

    // A block the caller owns (the empty window's), copied with the same layout and range checks as
    // an event's block.
    private static RBlock CopyWrapperBlock(ResultBlock block)
    {
        if (block.LayoutVersion != 2)
        {
            throw Fail("layout_version is not 2");
        }

        var rows = new List<Row>();
        for (var i = 0; i < block.Count; i++)
        {
            var x = block.Record(i);
            var last = 0;
            foreach (var (s, len) in x.Matches)
            {
                if (s < last || s + len > x.Title.Length)
                {
                    throw Fail("a match range lies outside its title");
                }

                last = s + len;
            }

            rows.Add(new Row(x.Title, x.Subtitle, x.Kind, x.Plugin, x.Accessory, x.IconKey, x.Matches.Select(m => new long[] { m.Start, m.Length }).ToList()));
        }

        return new RBlock(block.QueryNo, block.BlockNo, rows);
    }

    private void Record(int l, FlashEvent ev)
    {
        var r = _rec[l];
        Interlocked.Increment(ref r.Callbacks);
        switch (ev)
        {
            case ResultsEvent res:
                using (res.Block)
                {
                    var rows = new List<Row>();
                    for (var i = 0; i < res.Block.Count; i++)
                    {
                        var x = res.Block.Record(i);
                        var units = x.Title.Length;
                        var last = 0;
                        foreach (var (s, len) in x.Matches)
                        {
                            if (s < last || s + len > units)
                            {
                                lock (r.Gate)
                                {
                                    r.Problems.Add("a match range lies outside its title");
                                }
                            }

                            last = s + len;
                        }

                        rows.Add(new Row(x.Title, x.Subtitle, x.Kind, x.Plugin, x.Accessory, x.IconKey, x.Matches.Select(m => new long[] { m.Start, m.Length }).ToList()));
                    }

                    if (res.Block.LayoutVersion != 2)
                    {
                        lock (r.Gate)
                        {
                            r.Problems.Add("layout_version is not 2");
                        }
                    }

                    r.Add(null, new RBlock(res.Block.QueryNo, res.Block.BlockNo, rows));
                }

                break;
            case ResultsStaleEvent:
                r.Add(new Ev { Kind = "results_stale" }, null);
                break;
            case SettingsChangedEvent s:
                r.Add(new Ev { Kind = "settings_changed", Section = s.Section }, null);
                break;
            case BackgroundErrorEvent e:
                r.Add(new Ev { Kind = "error", Status = (uint)e.Error.Kind, Message = e.Error.Message, Details = e.Error.Details }, null);
                break;
            case IndexProgressEvent p:
                var flags = new HashSet<string>();
                if (p.Status.IsStale)
                {
                    flags.Add("stale");
                }

                if (p.Status.WasDiscarded)
                {
                    flags.Add("discarded");
                }

                if (p.Status.IsTruncated)
                {
                    flags.Add("truncated");
                }

                if (p.Status.IsUnreachable)
                {
                    flags.Add("unreachable");
                }

                r.Add(new Ev { Kind = "index_progress", State = Raw.States[(int)p.Status.State], Flags = flags }, null);
                break;
            case ShortcutsDanglingChangedEvent d:
                r.Add(new Ev { Kind = "shortcuts_dangling_changed", Aliases = d.Counts.Aliases, Hotkeys = d.Counts.Hotkeys }, null);
                break;
            case AccountChangedEvent:
                r.Add(new Ev { Kind = "account_changed" }, null);
                break;
            default:
                break;
        }
    }

    private void Free(int l)
    {
        if (_rawMode)
        {
            if (_raw[l] == 0)
            {
                throw Fail("free: no core");
            }

            var started = DateTime.UtcNow;
            NativeMethods.flash_core_free((FlashCore*)_raw[l]);
            _raw[l] = 0;
            if (DateTime.UtcNow - started > TimeSpan.FromSeconds(3))
            {
                throw Fail("flash_core_free took too long");
            }
        }
        else
        {
            (_cores[l] ?? throw Fail("free: no core")).Dispose();
            _cores[l] = null;
        }

        _afterFree[l] = Volatile.Read(ref _rec[l].Callbacks);
        _unchecked = null;
        _floor = null;
    }

    private List<AppRecord> Apps(List<object?> list, long? rep) => list.Cast<Dictionary<string, object?>>().Select(a => new AppRecord(
        Str(a["stable_id"], rep),
        Str(a["name"], rep),
        (a.GetValueOrDefault("alt_names") as List<object?> ?? []).Select(x => Str(x, rep)).ToList(),
        Str(a["launch"], rep),
        Str(a.GetValueOrDefault("icon_key"), rep),
        a.GetValueOrDefault("modified_ms") as long? ?? 0,
        Str(a.GetValueOrDefault("reveal_path"), rep))).ToList();

    private List<AppRecord> AppList(Dictionary<string, object?> step, long? rep)
    {
        if (step.GetValueOrDefault("fixture") is string f)
        {
            using var doc = JsonDocument.Parse(File.ReadAllBytes(System.IO.Path.Combine(Loader.Directory, "fixtures", $"{f}.json")));
            var list = doc.RootElement.EnumerateArray().Select(e =>
            {
                var d = new Dictionary<string, object?>();
                foreach (var p in e.EnumerateObject())
                {
                    d[p.Name] = p.Value.ValueKind == JsonValueKind.Array
                        ? p.Value.EnumerateArray().Select(x => (object?)x.GetString()).ToList()
                        : p.Value.ValueKind == JsonValueKind.Number ? p.Value.GetInt64() : p.Value.GetString();
                }

                return (object?)d;
            }).ToList();
            return Apps(list, rep);
        }

        return Apps(step.GetValueOrDefault("apps") as List<object?> ?? [], rep);
    }

    private static KeyEvent Key(string? kind, string? ch) => kind switch
    {
        "char" => KeyEvent.Character(Rune.GetRuneAt(ch ?? throw Fail("char key without ch"), 0)),
        "backspace" => KeyEvent.Backspace,
        "enter" => KeyEvent.Enter,
        "other" => KeyEvent.Other,
        _ => throw Fail($"unknown key kind {kind}"),
    };

    private void DecisionMatches(object? want, KeyDecision got)
    {
        if (want is string w)
        {
            if (w != "none" || got.Expand)
            {
                throw Fail($"decision: got {got}, expected {w}");
            }

            return;
        }

        if (want is not Dictionary<string, object?> d)
        {
            return;
        }

        var kind = d.GetValueOrDefault("kind") as string ?? "";
        if (kind == "expand_template")
        {
            if (!got.Expand || !got.IsTemplate || got.Erase != (long)d["erase"]! || !Same(got.Text, Expand((string)d["text"]!)))
            {
                throw Fail($"decision: got {got}, expected {string.Join(", ", d.Select(kv => $"{kv.Key}={kv.Value}"))}");
            }

            return;
        }

        var mode = d["mode"] as string == "paste" ? ExpandMode.Paste : ExpandMode.Type;
        if (!got.Expand || got.IsTemplate || got.Erase != (long)d["erase"]! || !Same(got.Text, Expand((string)d["text"]!)) || got.Mode != mode || (long)d["cursor_back"]! != 0)
        {
            throw Fail($"decision: got {got}, expected {string.Join(", ", d.Select(kv => $"{kv.Key}={kv.Value}"))}");
        }
    }

    private void CheckBlock(RBlock b, Dictionary<string, object?> e)
    {
        var titles = b.Rows.Select(r => r.Title).ToList();
        if (e.GetValueOrDefault("top") is string top && (titles.Count == 0 || !Same(titles[0], Expand(top))))
        {
            throw Fail($"top: got {titles.FirstOrDefault()}, expected {top}");
        }

        if (e.GetValueOrDefault("titles") is List<object?> ts)
        {
            var want = ts.Select(t => Expand((string)t!)).ToList();
            if (titles.Count < want.Count || !titles.Take(want.Count).SequenceEqual(want, StringComparer.Ordinal))
            {
                throw Fail($"titles: got [{string.Join(", ", titles)}], expected prefix [{string.Join(", ", want)}]");
            }
        }

        foreach (var c in (e.GetValueOrDefault("contains") as List<object?> ?? []).Cast<string>())
        {
            if (!titles.Contains(Expand(c), StringComparer.Ordinal))
            {
                throw Fail($"contains: {c} not in [{string.Join(", ", titles)}]");
            }
        }

        foreach (var a in (e.GetValueOrDefault("absent") as List<object?> ?? []).Cast<string>())
        {
            if (titles.Contains(Expand(a), StringComparer.Ordinal))
            {
                throw Fail($"absent: {a} is in [{string.Join(", ", titles)}]");
            }
        }

        if (e.GetValueOrDefault("count") is long n)
        {
            Eq("count", titles.Count, (int)n);
        }

        var rows = e.GetValueOrDefault("rows") as List<object?> ?? [];
        for (var i = 0; i < rows.Count; i++)
        {
            var w = (Dictionary<string, object?>)rows[i]!;
            var r = i < b.Rows.Count ? b.Rows[i] : throw Fail($"rows: no row {i}");
            if (w.GetValueOrDefault("title") is string t)
            {
                Eq($"row {i} title", r.Title, Expand(t));
            }

            if (w.GetValueOrDefault("subtitle") is string st)
            {
                Eq($"row {i} subtitle", r.Subtitle, Expand(st));
            }

            if (w.GetValueOrDefault("kind") is string k)
            {
                Eq($"row {i} kind", RecordKindName(r.Kind), k);
            }

            if (w.GetValueOrDefault("plugin") is long p)
            {
                Eq($"row {i} plugin", (long)r.Plugin, p);
            }

            if (w.GetValueOrDefault("accessory") is string ac)
            {
                Eq($"row {i} accessory", r.Accessory, ac);
            }

            if (w.GetValueOrDefault("icon_key") is string ik)
            {
                Eq($"row {i} icon_key", r.IconKey, ik);
            }

            if (w.GetValueOrDefault("matches") is List<object?> ms)
            {
                EqList($"row {i} matches", r.Matches.Select(m => $"{m[0]}:{m[1]}"), ms.Select(m => $"{((List<object?>)m!)[0]}:{((List<object?>)m!)[1]}"));
            }
        }

        foreach (var k in (e.GetValueOrDefault("absent_kinds") as List<object?> ?? []).Cast<string>())
        {
            if (b.Rows.Any(r => RecordKindName(r.Kind) == k))
            {
                throw Fail($"absent_kinds: a {k} row is there");
            }
        }
    }
}
