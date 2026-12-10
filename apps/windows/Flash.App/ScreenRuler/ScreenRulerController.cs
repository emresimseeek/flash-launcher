using Flash.App.Settings;

namespace Flash.App.ScreenRuler;

/// <summary>Owns the single lazy always-on-top <see cref="ScreenRulerWindow"/> on Windows.</summary>
internal sealed class ScreenRulerController
{
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyText;
    private ScreenRulerWindow? _window;

    public ScreenRulerController(Func<string?> appearance, Action<string> copyText)
    {
        _appearance = appearance;
        _copyText = copyText;
    }

    /// <summary>True while the Screen Ruler overlay window is open.</summary>
    public bool IsOpen => _window is not null;

    /// <summary>Opens the Screen Ruler overlay (or brings the existing one forward).</summary>
    public void Show()
    {
        if (_window is null)
        {
            var created = new ScreenRulerWindow(_appearance(), _copyText);
            created.Gone += () => _window = null;
            _window = created;
        }
        _ = WindowGlue.Activate(_window);
    }

    /// <summary>Toggles the Screen Ruler overlay open or closed.</summary>
    public void Toggle()
    {
        if (_window is not null)
        {
            Close();
        }
        else
        {
            Show();
        }
    }

    /// <summary>Applies updated appearance theme if the overlay is open.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Closes the Screen Ruler overlay cleanly on app shutdown.</summary>
    public void Close()
    {
        var window = _window;
        _window = null;
        window?.Close();
    }
}
