using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;
using FlashCore = Flash.Core.Native.FlashCore;
using NativeFlashError = Flash.Core.Native.FlashError;

namespace Flash.Bridge.Tests;

internal sealed class Ev
{
    public required string Kind { get; init; }
    public string Section { get; init; } = "";
    public uint Status { get; init; }
    public string Message { get; init; } = "";
    public string Details { get; init; } = "";
    public string State { get; init; } = "";
    public HashSet<string> Flags { get; init; } = [];
    public uint Aliases { get; init; }
    public uint Hotkeys { get; init; }
    public bool Claimed { get; set; }
}

internal sealed record Row(string Title, string Subtitle, ushort Kind, ushort Plugin, string Accessory, string IconKey, List<long[]> Matches);

internal sealed record RBlock(ulong QueryNo, ulong BlockNo, List<Row> Rows)
{
    // Arrival order across every query of one core label, stamped when the block is queued, so "never after the
    // newer query's block" can be checked after blocks were taken out of order.
    public ulong Seq { get; init; }
}

internal enum HookKind
{
    Search,
    ActivateRow0,
    SettingGet,
    SettingSet,
    Flush,
    Key,
    Dangling,
    IndexStatus,
    IndexScan,
    ClipGet,
    PollUntilCancelled,
}

internal sealed record HookCall(HookKind Kind, byte[] A, byte[] B, uint N);

/// <summary>Events and blocks of one core label, filled from the core threads; waits pulse on the lock.</summary>
internal sealed class Recorder
{
    public readonly object Gate = new();
    public readonly List<Ev> Events = [];
    public readonly List<RBlock> Blocks = [];
    public readonly List<string> Problems = [];
    public int Callbacks;
    public uint? HookKind;
    public List<HookCall> HookCalls = [];
    public bool HookStarted;
    public List<string>? HookStatuses;
    public nint Core;
    private ulong _nextSeq;

    public void Add(Ev? ev, RBlock? block)
    {
        lock (Gate)
        {
            if (ev != null)
            {
                Events.Add(ev);
            }

            if (block != null)
            {
                Blocks.Add(block with { Seq = ++_nextSeq });
            }

            Monitor.PulseAll(Gate);
        }
    }

    /// <summary>Waits until <paramref name="ready"/> gives a value; woken by every event, never by a sleep.</summary>
    public T Wait<T>(double seconds, string what, Func<T?> ready)
        where T : class
    {
        var deadline = DateTime.UtcNow.AddSeconds(seconds);
        lock (Gate)
        {
            while (true)
            {
                if (ready() is { } v)
                {
                    return v;
                }

                var left = deadline - DateTime.UtcNow;
                if (left <= TimeSpan.Zero)
                {
                    throw new ScenarioFailure($"timed out waiting for {what}");
                }

                Monitor.Wait(Gate, left);
            }
        }
    }
}

internal static unsafe class Raw
{
    internal static readonly string[] StatusNames =
    [
        "ok", "invalid_argument", "not_found", "permission_denied", "database_busy", "database_corrupt", "io",
        "config_invalid", "cancelled", "timeout", "internal", "database_too_new",
    ];

    internal static string Name(FlashStatus s) => (uint)s < StatusNames.Length ? StatusNames[(int)s] : "unknown";

    internal static string Str(FlashStr s) => s.len == 0 ? "" : Encoding.UTF8.GetString(s.ptr, (int)s.len);

    internal static HashSet<string> Flags(uint f)
    {
        var o = new HashSet<string>();
        if ((f & 1) != 0)
        {
            o.Add("stale");
        }

        if ((f & 2) != 0)
        {
            o.Add("discarded");
        }

        if ((f & 4) != 0)
        {
            o.Add("truncated");
        }

        if ((f & 8) != 0)
        {
            o.Add("unreachable");
        }

        return o;
    }

    internal static readonly string[] States = ["loading", "empty", "scanning", "ready"];

    [ThreadStatic]
    private static NativeFlashError** _slot;

    // Set when a call was handed E, so Done checks only calls that had an error out.
    [ThreadStatic]
    private static bool _armed;

    /// <summary>
    /// Contract breaks of <c>*out_err</c> found on raw calls. Kept, never thrown, because hooks make raw
    /// calls inside the C callback; the player fails the step that follows.
    /// </summary>
    internal static readonly System.Collections.Concurrent.ConcurrentQueue<string> ContractProblems = new();

    /// <summary>An error out for one call on this thread; <see cref="Done"/> frees what the call put there.</summary>
    internal static NativeFlashError** E
    {
        get
        {
            if (_slot == null)
            {
                _slot = (NativeFlashError**)NativeMemory.AllocZeroed((nuint)sizeof(nint));
            }

            _armed = true;
            return _slot;
        }
    }

    /// <summary><c>*out_err</c> is non-NULL with a matching kind after a failed call and NULL after a successful one.</summary>
    internal static FlashStatus Done(FlashStatus s)
    {
        var err = _slot == null ? null : *_slot;
        if (_armed)
        {
            _armed = false;
            if (s == FlashStatus.Ok && err != null)
            {
                ContractProblems.Enqueue("ok but *out_err is not NULL");
            }
            else if (s != FlashStatus.Ok && err == null)
            {
                ContractProblems.Enqueue($"{s} without an error object");
            }
            else if (err != null && err->kind != (uint)s)
            {
                ContractProblems.Enqueue($"error kind {err->kind} does not match status {s}");
            }
        }

        if (err != null)
        {
            NativeMethods.flash_error_free(err);
            *_slot = null;
        }

        return s;
    }

    internal static RBlock CopyBlock(FlashResultHeader* h)
    {
        try
        {
            if (h->layout_version != 2)
            {
                throw new ScenarioFailure($"block layout_version {h->layout_version}");
            }

            var bytes = new ReadOnlySpan<byte>(h, (int)h->total_len);
            var recSize = sizeof(FlashResultRecord);
            if (32 + (recSize * (int)h->item_count) > (int)h->text_offset)
            {
                throw new ScenarioFailure("records past the text area");
            }

            string Text(FlashTextRef r)
            {
                var start = (int)h->text_offset + (int)r.offset;
                if (start + (int)r.len > (int)h->total_len)
                {
                    throw new ScenarioFailure("text ref past total_len");
                }

                return Encoding.UTF8.GetString((byte*)h + start, (int)r.len);
            }

            var rows = new List<Row>();
            for (var i = 0; i < h->item_count; i++)
            {
                var r = Unsafe.ReadUnaligned<FlashResultRecord>((byte*)h + 32 + (i * recSize));
                var ms = new List<long[]>();
                var start = (int)h->text_offset + (int)r.matches.offset;
                for (var j = 0; j + 3 < r.matches.len; j += 4)
                {
                    ms.Add([bytes[start + j] | (bytes[start + j + 1] << 8), bytes[start + j + 2] | (bytes[start + j + 3] << 8)]);
                }

                rows.Add(new Row(Text(r.title), Text(r.subtitle), r.kind, r.plugin, Text(r.accessory), Text(r.icon_key), ms));
            }

            return new RBlock(h->query_no, h->block_no, rows);
        }
        finally
        {
            NativeMethods.flash_results_free(h);
        }
    }

    internal static FlashStatus Search(FlashCore* core, byte[] text, uint scope = 0, uint limit = 0, uint offset = 0, uint? size = null)
    {
        // 0xAA bytes, so a failed call that leaves the out unwritten is caught.
        ulong q = Sentinel;
        fixed (byte* t = text)
        {
            var req = new FlashSearchRequest { struct_size = size ?? (uint)sizeof(FlashSearchRequest), text = new FlashStr { ptr = t, len = (nuint)text.Length }, scope = scope, limit = limit, offset = offset };
            var s = Raw.Done(NativeMethods.flash_search(core, &req, &q, Raw.E));
            QueryNoReset(s, q);
            return s;
        }
    }

    private const ulong Sentinel = 0xAAAA_AAAA_AAAA_AAAA;

    private static void QueryNoReset(FlashStatus s, ulong q)
    {
        if (s != FlashStatus.Ok && q != 0)
        {
            Raw.ContractProblems.Enqueue($"flash_search: failed but *out_query_no is {q}, not 0");
        }
    }

    internal static (FlashStatus, ulong) SearchNo(FlashCore* core, byte[] text, uint scope = 0)
    {
        ulong q = Sentinel;
        fixed (byte* t = text)
        {
            var req = new FlashSearchRequest { struct_size = (uint)sizeof(FlashSearchRequest), text = new FlashStr { ptr = t, len = (nuint)text.Length }, scope = scope };
            var s = Raw.Done(NativeMethods.flash_search(core, &req, &q, Raw.E));
            QueryNoReset(s, q);
            return (s, q);
        }
    }

    private static List<string> RunHook(FlashCore* core, List<HookCall> calls, RBlock? block)
    {
        var o = new List<string>();
        foreach (var c in calls)
        {
            FlashStatus s;
            switch (c.Kind)
            {
                case HookKind.Search:
                    s = Search(core, c.A);
                    break;
                case HookKind.ActivateRow0:
                    var action = default(Flash.Core.Native.FlashAction);
                    s = Raw.Done(NativeMethods.flash_activate(core, block?.QueryNo ?? 0, block?.BlockNo ?? 0, 0, 0, &action, Raw.E));
                    NativeMethods.flash_string_free(action.arg);
                    break;
                case HookKind.SettingGet:
                    var outValue = default(FlashStr);
                    fixed (byte* k = c.A)
                    {
                        var kp = k;
                        s = Raw.Done(NativeMethods.flash_setting_get(core, kp, (nuint)c.A.Length, &outValue, Raw.E));
                    }

                    NativeMethods.flash_string_free(outValue);
                    break;
                case HookKind.SettingSet:
                    fixed (byte* k = c.A, v = c.B)
                    {
                        var kp = k; var vp = v;
                        s = Raw.Done(NativeMethods.flash_setting_set(core, kp, (nuint)c.A.Length, vp, (nuint)c.B.Length, Raw.E));
                    }

                    break;
                case HookKind.Flush:
                    s = Raw.Done(NativeMethods.flash_core_flush(core, c.N, Raw.E));
                    break;
                case HookKind.Key:
                    var d = default(FlashKeyDecision);
                    s = Raw.Done(NativeMethods.flash_key_typed(core, 1, c.N, &d, Raw.E));
                    break;
                case HookKind.Dangling:
                    uint a = 0, h = 0;
                    s = Raw.Done(NativeMethods.flash_shortcuts_dangling(core, &a, &h, Raw.E));
                    break;
                case HookKind.IndexStatus:
                    var st = default(FlashIndexStatus);
                    s = Raw.Done(NativeMethods.flash_index_status(core, &st, (uint)sizeof(FlashIndexStatus), Raw.E));
                    break;
                case HookKind.IndexScan:
                    s = Raw.Done(NativeMethods.flash_index_scan(core, Raw.E));
                    break;
                case HookKind.ClipGet:
                    FlashListHeader* list = null;
                    fixed (byte* idp = c.A)
                    {
                        var ip = idp;
                        s = Raw.Done(NativeMethods.flash_clip_get(core, ip, (nuint)c.A.Length, &list, Raw.E));
                    }

                    NativeMethods.flash_list_free(list);
                    break;
                default:
                    var deadline = DateTime.UtcNow.AddSeconds(2);
                    s = FlashStatus.Timeout;
                    while (DateTime.UtcNow < deadline)
                    {
                        if (Search(core, "a"u8.ToArray()) == FlashStatus.Cancelled)
                        {
                            s = FlashStatus.Cancelled;
                            break;
                        }
                    }

                    break;
            }

            o.Add(Name(s));
        }

        return o;
    }

    /// <summary>The raw cores' callback: copies every payload in the call and runs an armed hook here.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Callback(void* ctx, uint kind, void* payload)
    {
        try
        {
            var rec = (Recorder)GCHandle.FromIntPtr((nint)ctx).Target!;
            Interlocked.Increment(ref rec.Callbacks);
            Ev? ev = null;
            RBlock? block = null;
            switch ((FlashEventKind)kind)
            {
                case FlashEventKind.Results:
                    try
                    {
                        block = CopyBlock((FlashResultHeader*)payload);
                    }
                    catch (ScenarioFailure e)
                    {
                        lock (rec.Gate)
                        {
                            rec.Problems.Add(e.Message);
                        }
                    }

                    break;
                case FlashEventKind.ResultsStale:
                    ev = new Ev { Kind = "results_stale" };
                    break;
                case FlashEventKind.SettingsChanged:
                    ev = new Ev { Kind = "settings_changed", Section = Str(*(FlashStr*)payload) };
                    break;
                case FlashEventKind.Error:
                    var fe = (NativeFlashError*)payload;
                    ev = new Ev { Kind = "error", Status = fe->kind, Message = Str(fe->message), Details = Str(fe->details) };
                    break;
                case FlashEventKind.IndexProgress:
                    var s = (FlashIndexStatus*)payload;
                    ev = new Ev { Kind = "index_progress", State = States[Math.Min(s->state, 3)], Flags = Flags(s->flags) };
                    break;
                case FlashEventKind.ShortcutsDanglingChanged:
                    var dd = (FlashShortcutsDangling*)payload;
                    ev = new Ev { Kind = "shortcuts_dangling_changed", Aliases = dd->aliases, Hotkeys = dd->hotkeys };
                    break;
                case FlashEventKind.AccountChanged:
                    ev = new Ev { Kind = "account_changed" };
                    break;
                default:
                    // An unknown kind's payload has an unknown owner: neither read nor freed.
                    return;
            }

            List<HookCall>? calls = null;
            nint core = 0;
            lock (rec.Gate)
            {
                if (rec.HookKind == kind)
                {
                    rec.HookKind = null;
                    rec.HookStarted = true;
                    calls = rec.HookCalls;
                    core = rec.Core;
                    Monitor.PulseAll(rec.Gate);
                }
            }

            if (calls != null)
            {
                var statuses = RunHook((FlashCore*)core, calls, block);
                lock (rec.Gate)
                {
                    rec.HookStatuses = statuses;
                }
            }

            rec.Add(ev, block);
        }
        catch (Exception)
        {
            // An exception must never unwind into Rust.
        }
    }
}

internal abstract record Bound;

internal sealed record QueryBound(int Label, ulong QueryNo, List<RBlock> Blocks) : Bound;

internal sealed record TextBound(string Text) : Bound;

internal sealed record IntBound(long Value) : Bound;

internal sealed record PosBound(int Pos) : Bound;

/// <summary>Plays one scenario; every wait is on an event, a flush or a hook result.</summary>

internal static class RecorderBlocks
{
    /// <summary>
    /// The first queued block of a query older than <paramref name="q"/> that arrived after <paramref name="firstSeq"/>,
    /// the arrival of q's first block: an older query must never deliver after a newer one.
    /// </summary>
    internal static RBlock? LateOlderBlock(IEnumerable<RBlock> blocks, ulong q, ulong firstSeq) =>
        blocks.FirstOrDefault(b => b.QueryNo < q && b.Seq > firstSeq);

    /// <summary>Waits for the next block of <paramref name="q"/> not yet taken and removes it from the queue.</summary>
    internal static RBlock Wait(this Recorder r, string what, double seconds, ulong q, List<RBlock> taken) =>
        r.Wait<RBlock>(seconds, what, () =>
        {
            var b = r.Blocks.FirstOrDefault(b => b.QueryNo == q && taken.All(t => t.BlockNo != b.BlockNo));
            if (b != null)
            {
                r.Blocks.Remove(b);
            }

            return b;
        });
}
