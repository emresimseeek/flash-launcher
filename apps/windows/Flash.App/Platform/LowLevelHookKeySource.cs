using Flash.Kit.Keys;
using Windows.Win32;

namespace Flash.App.Platform;

/// <summary>
/// The backup key source: a low-level keyboard hook on a thread of its own, whose callback only copies
/// the event for the key thread and passes it on at once. The system calls the hook by sending its
/// thread a message, so that thread must never wait behind mapping work, and a hook that takes too long
/// is removed without notice; hence the copy-and-return callback and the reinstall points.
/// </summary>
internal sealed unsafe class LowLevelHookKeySource(KeyThread thread) : IKeySource
{
    private readonly KeyRelay _relay = new(() => _ = PInvoke.PostMessage(thread.Handle, KeyThread.WakeMessage, default, default));
    private HookThread? _hook;
    private Action<RawKey>? _onKey;

    public KeySourceKind Kind => KeySourceKind.Hook;

    public bool Start(Action<RawKey> onKey, Action onMouseDown, out int error)
    {
        _onKey = onKey;
        _hook = new HookThread(_relay);
        error = _hook.Error;
        return error == 0;
    }

    /// <summary>Puts the hook back (a long pause may have removed it).</summary>
    public void Reinstall()
    {
        var old = _hook;
        _hook = new HookThread(_relay);
        old?.Dispose();
    }

    public void Drain()
    {
        if (_onKey is { } onKey)
        {
            _ = _relay.Drain(onKey);
        }
    }

    public void Stop()
    {
        _hook?.Dispose();
        _hook = null;
    }
}
