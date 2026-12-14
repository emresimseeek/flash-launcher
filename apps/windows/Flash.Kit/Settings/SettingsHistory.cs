namespace Flash.Kit.Settings;

/// <summary>
/// The settings window's back and forward stacks, as the Mac's detail pane keeps them: showing a page
/// pushes the one before it and forgets what lay ahead; going back or forward moves the current page to
/// the other stack. Showing the page already shown is no step, so a reselect or a rebuild never grows the
/// stacks, and the oldest step is dropped past <see cref="Capacity"/>.
/// </summary>
public sealed class SettingsHistory
{
    /// <summary>The steps each stack keeps by default.</summary>
    public const int DefaultCapacity = 50;

    private readonly List<string> _back = [];
    private readonly List<string> _forward = [];

    /// <summary>A history keeping at most <paramref name="capacity"/> steps in each direction.</summary>
    public SettingsHistory(int capacity = DefaultCapacity)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(capacity, 1);
        Capacity = capacity;
    }

    /// <summary>The most steps each stack keeps.</summary>
    public int Capacity { get; }

    /// <summary>The page shown now, or null before the first.</summary>
    public string? Current { get; private set; }

    /// <summary>Whether a page lies behind the current one.</summary>
    public bool CanGoBack => _back.Count > 0;

    /// <summary>Whether a page lies ahead of the current one.</summary>
    public bool CanGoForward => _forward.Count > 0;

    /// <summary>Raised after any change of the current page or the stacks.</summary>
    public event Action? Changed;

    /// <summary>The user showed <paramref name="id"/> from the sidebar or a link.</summary>
    public void Visit(string id)
    {
        if (Current == id)
        {
            return;
        }
        if (Current is not null)
        {
            Push(_back, Current);
        }
        _forward.Clear();
        Current = id;
        Changed?.Invoke();
    }

    /// <summary>Steps back; the page to show, or null when nothing lies behind.</summary>
    public string? Back() => Step(_back, _forward);

    /// <summary>Steps forward; the page to show, or null when nothing lies ahead.</summary>
    public string? Forward() => Step(_forward, _back);

    /// <summary>Forgets everything, for a window that was hidden: its next open starts a fresh history.</summary>
    public void Reset()
    {
        _back.Clear();
        _forward.Clear();
        Current = null;
        Changed?.Invoke();
    }

    private string? Step(List<string> from, List<string> to)
    {
        while (from.Count > 0)
        {
            var target = from[^1];
            from.RemoveAt(from.Count - 1);
            // A page equal to the current one would be a step that shows nothing.
            if (target == Current)
            {
                continue;
            }
            if (Current is not null)
            {
                Push(to, Current);
            }
            Current = target;
            Changed?.Invoke();
            return target;
        }
        return null;
    }

    private void Push(List<string> stack, string id)
    {
        if (stack.Count > 0 && stack[^1] == id)
        {
            return;
        }
        stack.Add(id);
        if (stack.Count > Capacity)
        {
            stack.RemoveAt(0);
        }
    }
}
