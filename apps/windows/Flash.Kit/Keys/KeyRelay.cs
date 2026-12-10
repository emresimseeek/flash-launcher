using System.Collections.Concurrent;

namespace Flash.Kit.Keys;

/// <summary>The raw values both key sources read, reduced the same way.</summary>
public static class KeyFacts
{
    /// <summary>The input code of a raw input message: only the low byte of its first parameter.</summary>
    public static uint RawInputCode(nuint wParam) => (uint)(wParam & 0xFF);

    /// <summary>The extra information as 32 bits: raw input carries it as 32 bits while the hook and
    /// the injector carry a pointer-sized value, so both are compared on the low half only.</summary>
    public static uint Tag(nuint extraInformation) => unchecked((uint)extraInformation);

    /// <summary>Whether the process's raw input registrations still name the key thread's window for
    /// both classes: one window per class per process gets raw input, the last one registered.</summary>
    public static bool RegistrationHolds(IReadOnlyList<(ushort Page, ushort Usage, nint Window)> registered, nint keyWindow, bool mouse)
    {
        bool Names(ushort usage) => registered.Any(r => r.Page == 0x01 && r.Usage == usage && r.Window == keyWindow);
        return Names(0x06) && (!mouse || Names(0x02));
    }

    /// <summary>The usages a stop may remove: only those still registered to the key thread's window. A
    /// removal names no window and so drops the process's whole registration for its class, which another
    /// of Flash's windows may have taken since.</summary>
    public static IReadOnlyList<ushort> UsagesToRemove(IReadOnlyList<(ushort Page, ushort Usage, nint Window)> registered, nint keyWindow, bool mouse)
    {
        var usages = new List<ushort>(2);
        foreach (var usage in mouse ? new ushort[] { 0x06, 0x02 } : [0x06])
        {
            if (registered.Any(r => r.Page == 0x01 && r.Usage == usage && r.Window == keyWindow))
            {
                usages.Add(usage);
            }
        }
        return usages;
    }
}

/// <summary>
/// Hands key events from the hook thread to the key thread: the hook's callback only copies the event
/// and returns, because a callback that takes too long is removed by the system without a word.
/// </summary>
public sealed class KeyRelay(Action wake)
{
    private readonly ConcurrentQueue<RawKey> _queue = new();

    /// <summary>The hook callback's whole job (hook thread).</summary>
    public void Enqueue(RawKey key)
    {
        _queue.Enqueue(key);
        wake();
    }

    /// <summary>Delivers what arrived (key thread).</summary>
    public int Drain(Action<RawKey> onKey)
    {
        var count = 0;
        while (_queue.TryDequeue(out var key))
        {
            onKey(key);
            count++;
        }
        return count;
    }
}

/// <summary>When the backup hook is put back: a removed hook sends no signal, so it is reinstalled at
/// the moments a long pause or a session change could have removed it.</summary>
public sealed class HookReinstaller(Action reinstall)
{
    /// <summary>How many reinstalls ran.</summary>
    public int Count { get; private set; }

    /// <summary>The session was unlocked.</summary>
    public void Unlocked() => Run();

    /// <summary>The PC resumed.</summary>
    public void Resumed() => Run();

    /// <summary>A Flash window was activated.</summary>
    public void FlashActivated() => Run();

    private void Run()
    {
        Count++;
        reinstall();
    }
}
