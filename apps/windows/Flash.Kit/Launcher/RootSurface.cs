namespace Flash.Kit.Launcher;

/// <summary>The system's high-contrast state; the window adapts ThemeSettings to it and the tests fake it.</summary>
public interface IHighContrastSettings
{
    /// <summary>Whether a contrast theme is on.</summary>
    bool HighContrast { get; }

    /// <summary>Raised when the state may have changed.</summary>
    event EventHandler? Changed;
}

/// <summary>
/// Whether the panel root shows the opaque window brush. Not while the acrylic is drawn, since an opaque
/// brush would hide the material; but in high contrast, and whenever the acrylic is not drawn, or the
/// panel would have no background at all.
/// </summary>
public sealed class RootSurface
{
    private readonly IHighContrastSettings _settings;
    private readonly Action<bool> _apply;
    private bool _backdropActive;

    /// <summary>Starts with no acrylic (it is drawn only once its target connects) and follows the settings.</summary>
    public RootSurface(IHighContrastSettings settings, Action<bool> apply)
    {
        _settings = settings;
        _apply = apply;
        _settings.Changed += (_, _) => Update();
        Update();
    }

    /// <summary>Whether the window brush is shown now.</summary>
    public bool ShowsWindowBrush => _settings.HighContrast || !_backdropActive;

    /// <summary>The acrylic started or stopped being drawn.</summary>
    public void SetBackdropActive(bool active)
    {
        _backdropActive = active;
        Update();
    }

    private void Update() => _apply(ShowsWindowBrush);
}
