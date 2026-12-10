namespace Flash.Kit.Launcher;

/// <summary>Why the panel was asked to show.</summary>
public enum ShowSource
{
    /// <summary>The launcher hotkey.</summary>
    Hotkey,
    /// <summary>A click or Enter on the tray icon, or "Open Flash" in its menu.</summary>
    Tray,
    /// <summary>A second launch handed its activation over.</summary>
    Redirect,
}

/// <summary>Why the panel hides.</summary>
public enum HideReason
{
    /// <summary>Esc in the field.</summary>
    Escape,
    /// <summary>The launcher hotkey while visible.</summary>
    Toggle,
    /// <summary>Another window took the foreground (light dismiss).</summary>
    Deactivated,
    /// <summary>An action ran.</summary>
    Action,
    /// <summary>The session was locked.</summary>
    SessionLock,
    /// <summary>The machine is suspending.</summary>
    Suspend,
    /// <summary>A display was added, removed or changed.</summary>
    DisplayChange,
    /// <summary>A close request (Alt+F4) on the pre-created window.</summary>
    Close,
}

/// <summary>The window side of the launcher; the real window implements it and the tests fake it.</summary>
public interface IPanelHost
{
    /// <summary>Places, uncloaks and focuses the panel.</summary>
    void ShowPanel(ShowSource source);

    /// <summary>Cloaks the panel and lets Windows pick the next foreground window.</summary>
    void HidePanel(HideReason reason);

    /// <summary>Clears the query, drops the current block and resets the selection.</summary>
    void ResetContent();
}

/// <summary>Show, hide and toggle, and the rule that every hide starts the next show empty.</summary>
public sealed class LauncherController(IPanelHost host)
{
    /// <summary>Whether the panel is visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Shows the panel when hidden, hides it when visible.</summary>
    public void Toggle(ShowSource source)
    {
        if (IsVisible)
        {
            Hide(HideReason.Toggle);
        }
        else
        {
            Show(source);
        }
    }

    /// <summary>Shows the panel; a show while visible only brings it forward again.</summary>
    public void Show(ShowSource source)
    {
        IsVisible = true;
        host.ShowPanel(source);
    }

    /// <summary>Hides the panel and clears it; a hide while hidden does nothing.</summary>
    public void Hide(HideReason reason)
    {
        if (!IsVisible)
        {
            return;
        }
        IsVisible = false;
        host.HidePanel(reason);
        host.ResetContent();
    }
}

/// <summary>
/// Holds a redirected activation that arrives before the controller exists (the activation event can
/// fire before start-up has built it) and replays it once when the controller is attached.
/// </summary>
public sealed class ActivationReplay
{
    private LauncherController? _controller;
    private bool _pending;

    /// <summary>A redirected launch asks for the panel.</summary>
    public void Request()
    {
        if (_controller is { } c)
        {
            c.Show(ShowSource.Redirect);
        }
        else
        {
            _pending = true;
        }
    }

    /// <summary>The controller now exists; a request kept meanwhile is replayed once.</summary>
    public void Attach(LauncherController controller)
    {
        _controller = controller;
        if (_pending)
        {
            _pending = false;
            controller.Show(ShowSource.Redirect);
        }
    }
}
