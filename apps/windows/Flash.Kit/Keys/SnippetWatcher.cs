using Flash.Core;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.Kit.Keys;

/// <summary>What the key thread reads about the front per key; the app reads it from Win32.</summary>
public interface IKeyContext
{
    /// <summary>The foreground window.</summary>
    nint ForegroundWindow();

    /// <summary>The keyboard layout of the window's thread.</summary>
    nint LayoutOf(nint window);

    /// <summary>Whether the window is one of Flash's.</summary>
    bool IsFlashWindow(nint window);

    /// <summary>The clock (QPC ticks).</summary>
    long Now();
}

/// <summary>An expansion the core asked for, handed to the clipboard thread.</summary>
/// <param name="Erase">How many characters to erase.</param>
/// <param name="Text">The text to paste; held in memory only, never logged.</param>
/// <param name="Window">The foreground window at the keyword's last key.</param>
/// <param name="Ticket">Cancelled by a foreign key or mouse button before the job injects.</param>
/// <param name="KeyStamp">The clock at the keyword's last key.</param>
public sealed record ExpansionRequest(int Erase, string Text, nint Window, ExpansionTicket Ticket, long KeyStamp);

/// <summary>
/// The key thread's pipeline: Flash's own events are dropped before the core sees them, a moved
/// generation or a new foreground window sends one "other" first, keys are mapped and passed to the
/// core one by one, and an expansion is handed to the clipboard thread at once. Nothing typed is kept
/// beyond the call and nothing typed is logged.
/// </summary>
public sealed class SnippetWatcher(Func<KeyEvent, KeyDecision> keyTyped, KeyMapper mapper, KeyLane lane, IKeyContext context, Action<ExpansionRequest> expand)
{
    private readonly KeyEvent[] _events = new KeyEvent[8];
    private int _lastGeneration = int.MinValue;
    private nint _lastWindow = -1;
    private nint _layout;
    private bool _isFlash;
    private long _layoutAt;

    /// <summary>
    /// How long a foreground window's layout is used before it is read again, in clock ticks. The
    /// window's owner and layout are read when the window changes, not per key: a key's reads cost more
    /// than its translation and the core's match together in the real-app typing check. An expansion
    /// reads the layout once more before it is handed on.
    /// </summary>
    public long LayoutRefresh { get; set; } = System.Diagnostics.Stopwatch.Frequency / 2;

    /// <summary>How many events reached the core.</summary>
    public int Sent { get; private set; }


    /// <summary>How many of them the core answered with an expansion.</summary>
    public int Expansions { get; private set; }

    /// <summary>How many expansions were dropped because the window's layout had changed since its keys
    /// were mapped.</summary>
    public int DroppedForLayout { get; private set; }

    /// <summary>The probe-only match mode: each mapped character is compared with this sequence and only
    /// the counts are kept.</summary>
    public KeyMatch? Match { get; set; }

    /// <summary>One event from the key source (key thread).</summary>
    public void OnKey(RawKey key)
    {
        if (key.ExtraInformation == InputTag.Value)
        {
            lane.CountDropped(byTag: true);
            return;
        }
        var now = context.Now();
        // The time window stands in for the tag only until one tagged event has been seen: once the tag is
        // known to arrive, no event is dropped for its timing alone.
        if (key.Synthetic && lane.Dropped.ByTag == 0 && lane.InInjectionWindow(now))
        {
            lane.CountDropped(byTag: false);
            return;
        }
        if (key.Up)
        {
            // A release only moves the tracked modifiers and sends nothing, so the front is not read for
            // it: a changed window or generation sends its "other" before the next press, which is the
            // same order for the core.
            _ = mapper.Map(key, 0, _events);
            return;
        }
        if (lane.Pending is { } pending && pending.TryCancel())
        {
            lane.BumpGeneration();
        }
        var window = context.ForegroundWindow();
        var other = false;
        var generation = lane.Generation;
        if (generation != _lastGeneration)
        {
            _lastGeneration = generation;
            other = true;
        }
        if (window != _lastWindow)
        {
            _lastWindow = window;
            other = true;
            _isFlash = context.IsFlashWindow(window);
            _layout = context.LayoutOf(window);
            _layoutAt = now;
        }
        else if (now - _layoutAt >= LayoutRefresh)
        {
            // A layout switch moves no window, so the layout is read again while the typing goes on.
            _layout = context.LayoutOf(window);
            _layoutAt = now;
        }
        if (other)
        {
            Send(KeyEvent.Other, window, now);
        }
        var count = mapper.Map(key, _layout, _events);
        if (count == 0)
        {
            return;
        }
        if (lane.FlashWindowActive || _isFlash)
        {
            // Nothing expands inside Flash, the snippet editor included.
            Send(KeyEvent.Other, window, now);
            return;
        }
        for (var i = 0; i < count; i++)
        {
            Match?.Compare(_events[i]);
            Send(_events[i], window, now);
        }
    }

    /// <summary>A mouse button went down: a click may move the caret, so no keyword spans it.</summary>
    public void OnMouseDown()
    {
        lane.Pending?.TryCancel();
        lane.BumpGeneration();
    }

    /// <summary>Sent once when the watcher stops, so the core's keyword window is reset.</summary>
    public void SendStop() => _ = keyTyped(KeyEvent.Other);

    private void Send(KeyEvent key, nint window, long now)
    {
        KeyDecision decision;
        try
        {
            decision = keyTyped(key);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"key not handled kind={e.Kind}");
            return;
        }
        Sent++;
        if (!decision.Expand)
        {
            return;
        }
        Expansions++;
        // The layout is kept per window between refreshes, so a switch inside one window (to an input
        // method, say) may not have been seen when the keyword's keys were mapped. It is read again before
        // anything is injected: keys mapped on a layout that is no longer on never expand.
        var layout = context.LayoutOf(window);
        if (layout != _layout)
        {
            _layout = layout;
            _layoutAt = now;
            DroppedForLayout++;
            // The core expects the expansion's own keys next; one "other" ends that and its keyword window.
            Send(KeyEvent.Other, window, now);
            return;
        }
        var ticket = new ExpansionTicket();
        lane.Pending = ticket;
        expand(new ExpansionRequest(decision.Erase, decision.Text, window, ticket, now));
    }
}

/// <summary>Compares mapped characters with an expected sequence, keeping only the two counts.</summary>
public sealed class KeyMatch(string expected)
{
    private readonly int[] _scalars = expected.EnumerateRunes().Select(r => r.Value).ToArray();
    private int _at;

    /// <summary>Characters that matched the expected one at their place.</summary>
    public int Matched { get; private set; }

    /// <summary>Characters that did not, and "other" events in their place.</summary>
    public int Differed { get; private set; }

    /// <summary>Compares one mapped event.</summary>
    public void Compare(KeyEvent key)
    {
        if (key.Kind != KeyKind.Char || _at >= _scalars.Length)
        {
            if (key.Kind == KeyKind.Char)
            {
                Differed++;
            }
            return;
        }
        if (key.Char.Value == _scalars[_at])
        {
            Matched++;
        }
        else
        {
            Differed++;
        }
        _at++;
    }
}

/// <summary>Whether the key watcher may run, and its start and stop.</summary>
public interface IKeyWatcherControl
{
    /// <summary>Starts the key thread and its source.</summary>
    void Start();

    /// <summary>Stops the source and ends the key thread.</summary>
    void Stop();
}

/// <summary>
/// The key watcher runs only while a snippet can expand, the watchers are on and the session is not
/// locked or suspended; otherwise there is no key thread and no registration at all.
/// </summary>
public sealed class WatcherGate(IKeyWatcherControl control, bool watchersOff)
{
    private bool _expandable;
    private bool _expandOn = true;
    private bool _locked;
    private bool _suspended;

    /// <summary>Whether the watcher runs.</summary>
    public bool Running { get; private set; }

    /// <summary>The snippets were read again (at start and after every snippet change).</summary>
    public void SnippetsRead(IReadOnlyList<Snippet> snippets)
    {
        _expandable = snippets.Any(s => !s.IsDisabled);
        Apply();
    }

    /// <summary>The snippets and the expand setting were read again (at start, after every snippet
    /// change and after the setting changed). With expansion off nothing watches the keyboard.</summary>
    public void SnippetsRead(IReadOnlyList<Snippet> snippets, bool expandOn)
    {
        _expandOn = expandOn;
        SnippetsRead(snippets);
    }

    /// <summary>The session locked (true) or unlocked (false).</summary>
    public void Locked(bool locked)
    {
        _locked = locked;
        Apply();
    }

    /// <summary>
    /// The machine suspended (true) or resumed (false). Kept apart from the lock: a resume usually
    /// arrives while the session is still locked, and the watcher must wait for the unlock.
    /// </summary>
    public void Suspended(bool suspended)
    {
        _suspended = suspended;
        Apply();
    }

    /// <summary>Stops for good (quit).</summary>
    public void Shutdown()
    {
        _expandable = false;
        Apply();
    }

    private void Apply()
    {
        var run = _expandable && _expandOn && !watchersOff && !_locked && !_suspended;
        if (run == Running)
        {
            return;
        }
        Running = run;
        if (run)
        {
            control.Start();
        }
        else
        {
            control.Stop();
        }
    }
}
