namespace Flash.Kit.Display;

/// <summary>What the Clean Keyboard hook does with one key event.</summary>
public enum CleanKeyboardKeyAction
{
    /// <summary>Hand the event on.</summary>
    Pass,

    /// <summary>Block the key-down and count it.</summary>
    Swallow,

    /// <summary>Hand the event on: the deadline has passed, so the lock must end now.</summary>
    PassExpired,
}

/// <summary>
/// The lock decision the keyboard hook reads without a lock or a wait: armed with an absolute deadline,
/// open once it passes, whether or not the overlay's own thread is responsive.
/// </summary>
public sealed class CleanKeyboardGate
{
    // 0 is open; any other value is the deadline on the caller's millisecond clock.
    private long _deadlineMs;

    /// <summary>True while keys are being blocked.</summary>
    public bool IsArmed => Volatile.Read(ref _deadlineMs) != 0;

    /// <summary>Starts or moves the lock; keys are blocked until <paramref name="deadlineMs"/>.</summary>
    public void Arm(long deadlineMs) => Volatile.Write(ref _deadlineMs, Math.Max(1L, deadlineMs));

    /// <summary>Opens the gate at once.</summary>
    public void Disarm() => Volatile.Write(ref _deadlineMs, 0L);

    /// <summary>
    /// The hook's choice for one event. Key-ups always pass: the lock starts from a shortcut whose Ctrl and
    /// Alt are still held, and a swallowed release would leave them down in the system's key state after
    /// the unlock. A release on its own types nothing.
    /// </summary>
    public CleanKeyboardKeyAction Decide(bool isKeyUp, long nowMs)
    {
        var deadline = Volatile.Read(ref _deadlineMs);
        if (deadline == 0)
        {
            return CleanKeyboardKeyAction.Pass;
        }
        if (nowMs >= deadline)
        {
            return CleanKeyboardKeyAction.PassExpired;
        }
        return isKeyUp ? CleanKeyboardKeyAction.Pass : CleanKeyboardKeyAction.Swallow;
    }

    /// <summary>Opens the gate when the deadline has passed; true only for the caller that opened it, so
    /// the overlay is told once.</summary>
    public bool Expire(long nowMs)
    {
        var deadline = Volatile.Read(ref _deadlineMs);
        return deadline != 0 && nowMs >= deadline && Interlocked.CompareExchange(ref _deadlineMs, 0L, deadline) == deadline;
    }
}
