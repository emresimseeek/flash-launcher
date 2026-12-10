using Flash.Kit.Apps;
using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

/// <summary>Timers on a fake clock: <see cref="Advance"/> moves time and fires what fell due, in order.</summary>
internal sealed class ClockedTimers : IUiTimers
{
    private readonly List<(TimeSpan Due, long Order, Action Action, Handle Handle)> _due = [];
    private long _order;

    public TimeSpan Now { get; private set; }

    public IDisposable Once(TimeSpan delay, Action action)
    {
        var handle = new Handle();
        _due.Add((Now + delay, _order++, action, handle));
        return handle;
    }

    public void Advance(TimeSpan by)
    {
        var end = Now + by;
        while (true)
        {
            var next = _due.Where(d => !d.Handle.Cancelled && d.Due <= end).OrderBy(d => d.Due).ThenBy(d => d.Order).FirstOrDefault();
            if (next.Action is null)
            {
                break;
            }
            _ = _due.Remove(next);
            Now = next.Due;
            next.Action();
        }
        Now = end;
    }

    public void AdvanceMs(int ms) => Advance(TimeSpan.FromMilliseconds(ms));

    public sealed class Handle : IDisposable
    {
        public bool Cancelled { get; private set; }

        public void Dispose() => Cancelled = true;
    }
}

/// <summary>A clipboard in memory that records every call with the calling thread.</summary>
internal sealed class FakeClipboard : IClipboardIo
{
    private readonly Dictionary<string, uint> _registered = new(StringComparer.OrdinalIgnoreCase);

    public List<(uint Format, byte[] Data)> Content { get; } = [];

    public List<string> Calls { get; } = [];

    public HashSet<int> Threads { get; } = [];

    public uint Seq { get; set; } = 100;

    public int OpenFailures { get; set; }

    /// <summary>Runs on each failed open: what the app that held the clipboard did meanwhile.</summary>
    public Action? OpenFailed { get; set; }

    public bool Hung { get; set; }

    public bool IsOpen { get; private set; }

    /// <summary>Called on each read: a test can move the clock to stand for a slow delayed render.</summary>
    public Action<uint>? OnRead { get; set; }

    /// <summary>Formats the enumeration lists but that have no byte data (a GDI handle, say).</summary>
    public HashSet<uint> NoBytes { get; } = [];

    /// <summary>How many of the next writes fail, as a failed allocation would.</summary>
    public int FailPuts { get; set; }

    /// <summary>Formats whose every write fails, so a write can stop after its first formats went on.</summary>
    public HashSet<uint> FailFormats { get; } = [];

    private void Note(string call)
    {
        Calls.Add(call);
        _ = Threads.Add(Environment.CurrentManagedThreadId);
    }

    public bool Open()
    {
        Note("open");
        if (OpenFailures > 0)
        {
            OpenFailures--;
            OpenFailed?.Invoke();
            return false;
        }
        IsOpen = true;
        return true;
    }

    public void Close()
    {
        Note("close");
        IsOpen = false;
    }

    public uint Sequence()
    {
        Note("seq");
        return Seq;
    }

    public bool Has(uint format) => Content.Any(c => c.Format == format);

    public IReadOnlyList<uint> Formats()
    {
        Note("formats");
        Assert.True(IsOpen);
        return Content.Select(c => c.Format).ToList();
    }

    public bool OwnerHung()
    {
        Note("hung?");
        return Hung;
    }

    public FormatRead Read(uint format, long budget, out byte[] data)
    {
        Note($"read {format}");
        Assert.True(IsOpen);
        OnRead?.Invoke(format);
        var found = Content.FirstOrDefault(c => c.Format == format);
        if (found.Data is null || NoBytes.Contains(format))
        {
            data = [];
            return FormatRead.Missing;
        }
        if (found.Data.Length > budget)
        {
            data = [];
            return FormatRead.TooBig;
        }
        data = found.Data;
        return FormatRead.Read;
    }

    public bool Empty()
    {
        Note("empty");
        Assert.True(IsOpen);
        Content.Clear();
        Seq++;
        return true;
    }

    public bool Put(uint format, ReadOnlySpan<byte> data)
    {
        Note($"put {format}");
        Assert.True(IsOpen);
        if (FailPuts > 0)
        {
            FailPuts--;
            return false;
        }
        if (FailFormats.Contains(format))
        {
            return false;
        }
        Content.Add((format, data.ToArray()));
        return true;
    }

    public uint Register(string name)
    {
        if (!_registered.TryGetValue(name, out var id))
        {
            id = 0xC100 + (uint)_registered.Count;
            _registered[name] = id;
        }
        return id;
    }

    /// <summary>The user (or another app) copies text.</summary>
    public void UserCopies(string text, params (uint Format, byte[] Data)[] extra)
    {
        Content.Clear();
        Content.Add(ClipData.UnicodeText(text) is var t ? (t.Format, t.Data) : default);
        Content.AddRange(extra);
        Seq++;
    }

    public string? Text()
    {
        var t = Content.FirstOrDefault(c => c.Format == StandardFormats.UnicodeText);
        return t.Data is null ? null : System.Text.Encoding.Unicode.GetString(t.Data).TrimEnd('\0');
    }
}

/// <summary>Records each injected array; held modifiers come from a script over the fake clock.</summary>
internal sealed class FakeInjector(ClockedTimers clock) : IInputInjector
{
    public List<(TimeSpan At, IReadOnlyList<KeyStroke> Strokes)> Sent { get; } = [];

    public List<ushort> Held { get; } = [];

    public TimeSpan ReleaseAt { get; set; } = TimeSpan.MaxValue;

    public int InsertLimit { get; set; } = int.MaxValue;

    public int Send(IReadOnlyList<KeyStroke> strokes)
    {
        Sent.Add((clock.Now, strokes.ToList()));
        return Math.Min(strokes.Count, InsertLimit);
    }

    public IReadOnlyList<ushort> HeldModifiers() => clock.Now >= ReleaseAt ? [] : Held.ToList();
}

/// <summary>The foreground as a script over the fake clock.</summary>
internal sealed class FakeFront(ClockedTimers clock) : IForegroundProbe
{
    public TimeSpan AppAt { get; set; } = TimeSpan.FromMilliseconds(20);

    public FrontKind Before { get; set; } = FrontKind.Flash;

    public FrontKind After { get; set; } = FrontKind.App;

    public TargetIntegrity Level { get; set; } = TargetIntegrity.Medium;

    public List<string> Calls { get; } = [];

    /// <summary>From this moment the shell is in front (the user clicked the desktop).</summary>
    public TimeSpan ShellAt { get; set; } = TimeSpan.MaxValue;

    public FrontKind Front() => clock.Now >= ShellAt ? FrontKind.Shell : clock.Now >= AppAt ? After : Before;

    public TargetIntegrity Integrity()
    {
        Calls.Add($"integrity at={clock.Now.TotalMilliseconds}");
        return Level;
    }
}
