using System.Runtime.InteropServices;
using System.Text;
using Flash.Core;
using Flash.Core.Native;
using FlashCore = Flash.Core.Native.FlashCore;

namespace Flash.Bridge.Tests;

internal sealed unsafe partial class ScenarioPlayer : IDisposable
{
    private static readonly string[] _eventNames =
        ["results", "results_stale", "settings_changed", "error", "index_progress", "shortcuts_dangling_changed", "account_changed"];

    private readonly LoadedScenario _scenario;
    private readonly Flash.Core.Core?[] _cores = new Flash.Core.Core?[2];
    private readonly nint[] _raw = new nint[2];
    private readonly bool _rawMode;
    private readonly Recorder[] _rec = [new(), new()];
    private readonly GCHandle[] _ctx = new GCHandle[2];
    private readonly int[] _marks = new int[2];
    private readonly Dictionary<string, Bound> _bound = [];
    private readonly string?[] _separator = new string?[2];

    // The FlashConfig.flags and flags2 each core was started with, which restart keeps.
    private readonly ulong[] _flags = new ulong[2];
    private readonly ulong[] _flags2 = new ulong[2];
    private readonly bool[] _hostServicesOn = new bool[2];
    private readonly ScenarioHostServices[] _hostServices = [new(), new()];
    private readonly int?[] _afterFree = new int?[2];
    private readonly long _now0 = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();
    private (int, ulong)? _unchecked;

    // After a `parallel` step: no block of a query below this one may arrive any more.
    private (int, ulong)? _floor;
    private long _clock;

    internal ScenarioPlayer(LoadedScenario scenario)
    {
        _scenario = scenario;
        Scratch = new Scratch("scenario-" + scenario.Name.Replace('.', '-'));
        Root = Path.Combine(Scratch.Path, "root");
        Data = [Path.Combine(Scratch.Path, "data"), Path.Combine(Scratch.Path, "data_b")];
        _rawMode = scenario.Steps.Any(s => s["op"] as string == "on_next_event") ||
            scenario.Name is "shutdown.free_during_scan" or "shutdown.no_event_after_free";
        for (var i = 0; i < 2; i++)
        {
            _ctx[i] = GCHandle.Alloc(_rec[i]);
        }
    }

    internal Scratch Scratch { get; }

    internal string Root { get; }

    internal string[] Data { get; }

    public void Dispose()
    {
        for (var l = 0; l < 2; l++)
        {
            _cores[l]?.Dispose();
            _cores[l] = null;
            if (_raw[l] != 0)
            {
                NativeMethods.flash_core_free((FlashCore*)_raw[l]);
                _raw[l] = 0;
            }

            _ctx[l].Free();
        }

        Scratch.Dispose();
    }

    private static ScenarioFailure Fail(string m) => new(m);

    // MARK: values

    /// <summary>Expands placeholders; <paramref name="toml"/> escapes the scratch paths for a TOML basic string,
    /// where a Windows path's backslashes would otherwise read as escapes.</summary>
    internal string Expand(string text, long? rep = null, bool toml = false)
    {
        string InToml(string p) => toml ? TomlEscape(p) : p;
        var sb = new StringBuilder();
        var i = 0;
        while (i < text.Length)
        {
            var at = text.IndexOf('$', i);
            if (at < 0)
            {
                sb.Append(text, i, text.Length - i);
                break;
            }

            sb.Append(text, i, at - i);
            if (at + 1 < text.Length && text[at + 1] == '{')
            {
                var end = text.IndexOf('}', at);
                if (end < 0)
                {
                    throw Fail($"unclosed placeholder in {text}");
                }

                var name = text[(at + 2)..end];
                sb.Append(name switch
                {
                    "data" => InToml(Data[0]),
                    "data_b" => InToml(Data[1]),
                    "root" => InToml(Root),
                    "sep" => InToml(System.IO.Path.DirectorySeparatorChar.ToString()),
                    "rep" when rep != null => rep.Value.ToString(System.Globalization.CultureInfo.InvariantCulture),
                    _ => throw Fail($"unknown placeholder ${{{name}}}"),
                });
                i = end + 1;
            }
            else
            {
                var j = at + 1;
                while (j < text.Length && (char.IsAsciiLetterOrDigit(text[j]) || text[j] == '_'))
                {
                    j++;
                }

                if (j == at + 1)
                {
                    sb.Append('$');
                    i = at + 1;
                    continue;
                }

                sb.Append(_bound.GetValueOrDefault(text[(at + 1)..j]) switch
                {
                    TextBound t => t.Text,
                    IntBound n => n.Value.ToString(System.Globalization.CultureInfo.InvariantCulture),
                    _ => throw Fail($"unknown bound name ${text[(at + 1)..j]}"),
                });
                i = j;
            }
        }

        return sb.ToString();
    }

    internal static string TomlEscape(string text) =>
        text.Replace("\\", "\\\\", StringComparison.Ordinal).Replace("\"", "\\\"", StringComparison.Ordinal);

    internal byte[] Bytes(object? v, long? rep = null, bool toml = false)
    {
        switch (v)
        {
            case null:
                return [];
            case string s:
                return Encoding.UTF8.GetBytes(Expand(s, rep, toml));
            case Dictionary<string, object?> o when o.TryGetValue("hex", out var h):
                return System.Convert.FromHexString((string)h!);
            case Dictionary<string, object?> o when o.TryGetValue("repeat", out var r):
                return Encoding.UTF8.GetBytes(string.Concat(Enumerable.Repeat(Expand((string)r!, rep, toml), (int)(long)o["times"]!)));
            default:
                throw Fail($"not a text: {v}");
        }
    }

    internal string Str(object? v, long? rep = null, bool toml = false) =>
        new UTF8Encoding(false, true).GetString(Bytes(v, rep, toml));

    private static bool IsHex(object? v) => v is Dictionary<string, object?> o && o.ContainsKey("hex");

    internal string PathOf(string p)
    {
        var e = Expand(p);
        return System.IO.Path.IsPathRooted(e) ? e : System.IO.Path.Combine(Root, e);
    }

    internal static void WriteFile(string path, byte[] bytes)
    {
        System.IO.Directory.CreateDirectory(System.IO.Path.GetDirectoryName(path)!);
        var tmp = path + ".scenario-tmp";
        File.WriteAllBytes(tmp, bytes);
        File.Move(tmp, path, overwrite: true);
    }

    private string WithRoots(string toml)
    {
        var text = Expand(toml, toml: true);
        if (!text.Split('\n').Any(l => l.TrimStart().StartsWith("[files]", StringComparison.Ordinal)))
        {
            if (text.Length > 0 && !text.EndsWith('\n'))
            {
                text += "\n";
            }

            text += $"[files]\nroots = [\"{TomlEscape(Root)}\"]\n";
        }

        return text;
    }

    private void WriteConfig(string toml, int label = 0) =>
        WriteFile(System.IO.Path.Combine(Data[label], "config.toml"), Encoding.UTF8.GetBytes(WithRoots(toml)));

    private static bool Same(string a, string b) => string.Equals(a, b, StringComparison.Ordinal);

    // MARK: play

    internal void Play()
    {
        // A break left by an earlier scenario that failed first is not this one's.
        Raw.ContractProblems.Clear();
        LayOut();
        var started = DateTime.UtcNow;
        for (var i = 0; i < _scenario.Steps.Count; i++)
        {
            var step = _scenario.Steps[i];
            if (DateTime.UtcNow - started > TimeSpan.FromSeconds(60))
            {
                throw Fail($"step {i}: past the 60 s cap");
            }

            try
            {
                Run(step, null);
                foreach (var r in _rec)
                {
                    lock (r.Gate)
                    {
                        if (r.Problems.Count > 0)
                        {
                            throw Fail(r.Problems[0]);
                        }
                    }
                }

                if (Raw.ContractProblems.TryDequeue(out var broken))
                {
                    Raw.ContractProblems.Clear();
                    throw Fail(broken);
                }
            }
            catch (Exception e) when (e is ScenarioFailure or FlashException)
            {
                throw Fail($"step {i} ({step["op"]}): {e.Message}");
            }
        }

        CheckExtraBlock();
        CheckAfterFree(0);
        CheckAfterFree(1);
    }

    private void LayOut()
    {
        foreach (var d in new[] { Root, Data[0], Data[1] })
        {
            System.IO.Directory.CreateDirectory(d);
        }

        if (_scenario.Tree is { } tree)
        {
            foreach (var f in (tree.GetValueOrDefault("files") as List<object?> ?? []).Cast<string>())
            {
                WriteFile(System.IO.Path.Combine(Root, f), []);
            }

            foreach (var d in (tree.GetValueOrDefault("dirs") as List<object?> ?? []).Cast<string>())
            {
                System.IO.Directory.CreateDirectory(System.IO.Path.Combine(Root, d));
            }

            foreach (var p in (tree.GetValueOrDefault("packages") as List<object?> ?? []).Cast<string>())
            {
                WriteFile(System.IO.Path.Combine(Root, p, "Info.plist"), []);
            }

            if (tree.GetValueOrDefault("generate") is Dictionary<string, object?> g)
            {
                for (var d = 0; d < (long)g["dirs"]!; d++)
                {
                    var dir = System.IO.Path.Combine(Root, $"d{d:D4}");
                    System.IO.Directory.CreateDirectory(dir);
                    for (var f = 0; f < (long)g["files_per_dir"]!; f++)
                    {
                        File.WriteAllBytes(System.IO.Path.Combine(dir, $"f{f:D5}.txt"), []);
                    }
                }
            }
        }

        WriteConfig("", 1);
        WriteConfig(_scenario.ConfigToml ?? "");
    }

    private static int Label(Dictionary<string, object?> step) => step.GetValueOrDefault("core") switch
    {
        null or "a" => 0,
        "b" => 1,
        var other => throw Fail($"unknown core label {other}"),
    };

    internal Flash.Core.Core CoreOf(int l) => _cores[l] ?? throw Fail($"core {(l == 0 ? "a" : "b")} is not running");

    /// <summary>The native handle for raw steps: the raw core, or a lease on the wrapper's handle.</summary>
    internal T WithHandle<T>(int l, Func<nint, T> body)
    {
        if (_rawMode)
        {
            return _raw[l] != 0 ? body(_raw[l]) : throw Fail("raw core is not running");
        }

        using var lease = CoreOf(l).Acquire();
        return body((nint)lease.Raw);
    }

    private static string Call(Action body)
    {
        try
        {
            body();
            return "ok";
        }
        catch (FlashException e)
        {
            return Raw.StatusNames[(int)e.Kind];
        }
    }

    private static List<string> WantStatus(Dictionary<string, object?> step)
    {
        var e = step.GetValueOrDefault("expect") as Dictionary<string, object?>;
        return e?.GetValueOrDefault("status_any") is List<object?> any
            ? any.Cast<string>().ToList()
            : [e?.GetValueOrDefault("status") as string ?? "ok"];
    }

    private static void CheckStatus(Dictionary<string, object?> step, string got)
    {
        var want = WantStatus(step);
        if (!want.Contains(got))
        {
            throw Fail($"{step["op"]}: status {got}, expected {string.Join("|", want)}");
        }
    }

    private static void Eq<T>(string what, T got, T want)
    {
        if (!EqualityComparer<T>.Default.Equals(got, want))
        {
            throw Fail($"{what}: got {got}, expected {want}");
        }
    }

    /// <summary>A row action back as the record's numbers, so the scenario compares no per-OS words.</summary>
    private static string ActionNumbers(RowAction a)
    {
        var mods = (a.Shortcut?.Primary == true ? NativeMethods.FLASH_SHORTCUT_MOD_PRIMARY : 0)
            | (a.Shortcut?.Shift == true ? NativeMethods.FLASH_SHORTCUT_MOD_SHIFT : 0)
            | (a.Shortcut?.Alt == true ? NativeMethods.FLASH_SHORTCUT_MOD_ALT : 0)
            | (a.Shortcut?.Control == true ? NativeMethods.FLASH_SHORTCUT_MOD_CONTROL : 0);
        var flags = (a.NamesFrontApp ? NativeMethods.FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP : 0)
            | (a.Destructive ? NativeMethods.FLASH_ROW_ACTION_FLAG_DESTRUCTIVE : 0)
            | (a.WhileRunning ? NativeMethods.FLASH_ROW_ACTION_FLAG_WHILE_RUNNING : 0);
        return string.Join(",", (uint)a.Kind, (uint)a.Pick, a.Shortcut?.Key ?? 0, mods, flags);
    }

    /// <summary>A row-action shortcut back as the record's <c>key,modifiers</c> numbers.</summary>
    private static string ShortcutNumbers(Shortcut s) => string.Join(
        ",",
        s.Key,
        (s.Primary ? NativeMethods.FLASH_SHORTCUT_MOD_PRIMARY : 0)
            | (s.Shift ? NativeMethods.FLASH_SHORTCUT_MOD_SHIFT : 0)
            | (s.Alt ? NativeMethods.FLASH_SHORTCUT_MOD_ALT : 0)
            | (s.Control ? NativeMethods.FLASH_SHORTCUT_MOD_CONTROL : 0));

    private static void EqList<T>(string what, IEnumerable<T> got, IEnumerable<T> want)
    {
        var g = got.ToList();
        var w = want.ToList();
        if (!g.SequenceEqual(w))
        {
            throw Fail($"{what}: got [{string.Join(", ", g)}], expected [{string.Join(", ", w)}]");
        }
    }

    private void Bind(Dictionary<string, object?> step, Bound value)
    {
        if (step.GetValueOrDefault("as") is string name)
        {
            _bound[name] = value;
        }
    }

    private long Id(object? v) => v switch
    {
        long n => n,
        string s when _bound.GetValueOrDefault(s.TrimStart('$')) is IntBound i => i.Value,
        _ => throw Fail($"not an id: {v}"),
    };

    // MARK: events and blocks

    private bool Matches(Ev ev, string kind, Dictionary<string, object?>? m)
    {
        if (ev.Kind != kind)
        {
            return false;
        }

        if (m == null)
        {
            return true;
        }

        return (m.GetValueOrDefault("section") is not string s || Same(ev.Section, s))
            && (m.GetValueOrDefault("status") is not string st || Raw.StatusNames[(int)ev.Status] == st)
            && (m.GetValueOrDefault("message_contains") is not string mc || ev.Message.Contains(Expand(mc), StringComparison.Ordinal))
            && (m.GetValueOrDefault("details_contains") is not string dc || ev.Details.Contains(Expand(dc), StringComparison.Ordinal))
            && (m.GetValueOrDefault("state") is not string state || ev.State == state)
            && (m.GetValueOrDefault("flags") is not List<object?> f || ev.Flags.SetEquals(f.Cast<string>()))
            && (m.GetValueOrDefault("aliases") is not long a || ev.Aliases == a)
            && (m.GetValueOrDefault("hotkeys") is not long h || ev.Hotkeys == h);
    }

    private int WaitEvent(int l, string kind, Dictionary<string, object?>? m, double seconds)
    {
        if (!_eventNames.Contains(kind))
        {
            throw Fail($"unknown event kind {kind}");
        }

        var r = _rec[l];
        var from = _marks[l];
        var found = r.Wait<object>(seconds, $"{kind} event", () =>
        {
            for (var i = from; i < r.Events.Count; i++)
            {
                if (!r.Events[i].Claimed && Matches(r.Events[i], kind, m))
                {
                    r.Events[i].Claimed = true;
                    return i;
                }
            }

            return null;
        });
        return (int)found;
    }

    private int Unclaimed(int l, string kind, Dictionary<string, object?>? m)
    {
        var r = _rec[l];
        lock (r.Gate)
        {
            return r.Events.Skip(_marks[l]).Count(e => !e.Claimed && Matches(e, kind, m));
        }
    }

    private List<RBlock> TakeBlocks(int l, ulong q, int n)
    {
        var r = _rec[l];
        var o = new List<RBlock>();
        while (o.Count < n)
        {
            var b = r.Wait($"block {o.Count + 1} of {n} for query {q}", 10, q, o);
            if (o.Count > 0 && o[^1].BlockNo >= b.BlockNo)
            {
                throw Fail("block_no did not increase");
            }

            o.Add(b);
        }

        lock (r.Gate)
        {
            if (RecorderBlocks.LateOlderBlock(r.Blocks, q, o[0].Seq) is { } late)
            {
                throw Fail($"a block of the superseded query {late.QueryNo} arrived after query {q}'s");
            }

            // In the same lock hold as the check, so no block lands unseen in between.
            r.Blocks.RemoveAll(b => b.QueryNo < q);
        }

        return o;
    }

    private void CheckExtraBlock()
    {
        if (_floor is var (fl, fq))
        {
            _floor = null;
            lock (_rec[fl].Gate)
            {
                if (_rec[fl].Blocks.FirstOrDefault(b => b.QueryNo < fq) is { } older)
                {
                    throw Fail($"a block of query {older.QueryNo} arrived after the newest query {fq}'s");
                }
            }
        }

        if (_unchecked is not var (l, q))
        {
            return;
        }

        _unchecked = null;
        var r = _rec[l];
        lock (r.Gate)
        {
            if (r.Blocks.Any(b => b.QueryNo == q))
            {
                throw Fail($"unexpected block for query {q}");
            }

            if (r.Blocks.FirstOrDefault(b => b.QueryNo < q) is { } old)
            {
                throw Fail($"a block of the superseded query {old.QueryNo} arrived after query {q}'s");
            }
        }
    }

    private (string, ulong) SearchNo(int l, string text, uint scope, uint limit = 0, uint offset = 0, string plugin = "", ClipKinds clipKinds = ClipKinds.All)
    {
        if (_rawMode)
        {
            var (s, n) = Raw.SearchNo((FlashCore*)_raw[l], Encoding.UTF8.GetBytes(text), scope);
            return (Raw.Name(s), n);
        }

        ulong q = 0;
        var st = Call(() => q = CoreOf(l).Search(text, (SearchScope)scope, limit, offset, plugin, clipKinds));
        return (st, q);
    }

    private string Flush(int l, long ms)
    {
        if (_rawMode)
        {
            return Raw.Name(Raw.Done(NativeMethods.flash_core_flush((FlashCore*)_raw[l], (uint)ms, Raw.E)));
        }

        var c = CoreOf(l);
        return Call(() => c.Flush(TimeSpan.FromMilliseconds(ms)));
    }

    private void Barrier(int l)
    {
        Eq("barrier flush", Flush(l, 5000), "ok");
        CheckExtraBlock();
        var (st, q) = SearchNo(l, "zq", 0);
        Eq("barrier search", st, "ok");
        TakeBlocks(l, q, 1);
        _unchecked = (l, q);
    }

    private void CheckAfterFree(int l)
    {
        if (_afterFree[l] is { } n && Volatile.Read(ref _rec[l].Callbacks) != n)
        {
            throw Fail("callbacks arrived after flash_core_free returned");
        }
    }

    private string GetSetting(int l, string key, out string value)
    {
        if (_rawMode)
        {
            var outValue = default(FlashStr);
            var k = Encoding.UTF8.GetBytes(key);
            FlashStatus s;
            fixed (byte* kp = k)
            {
                var p = kp;
                s = Raw.Done(NativeMethods.flash_setting_get((FlashCore*)_raw[l], p, (nuint)k.Length, &outValue, Raw.E));
            }

            value = Raw.Str(outValue);
            NativeMethods.flash_string_free(outValue);
            return Raw.Name(s);
        }

        var got = "";
        var st = Call(() => got = CoreOf(l).GetSetting(key));
        value = got;
        return st;
    }

    private void GuardRoots(int l)
    {
        if (GetSetting(l, "files.roots", out var v) != "ok")
        {
            return;
        }

        var parts = v.Split('"');
        for (var i = 1; i < parts.Length; i += 2)
        {
            if (!parts[i].StartsWith(TomlEscape(Scratch.Path), StringComparison.Ordinal))
            {
                throw Fail($"the files roots leave the scratch dir: {v}");
            }
        }
    }
}
