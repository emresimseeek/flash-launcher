using Flash.App.Look;
using Flash.Design;
using Microsoft.UI.Composition;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

/// <summary>
/// The panel's acrylic, tinted from the window colour token. The configuration is the app's own, not
/// the framework's default, because the panel must be in its active state before it is uncloaked,
/// while the window is not activated yet.
/// </summary>
internal sealed partial class AcrylicBackdrop : SystemBackdrop
{
    private readonly SystemBackdropConfiguration _config = new() { IsInputActive = true };
    private DesktopAcrylicController? _controller;
    private ElementTheme _theme = ElementTheme.Dark;

    /// <summary>Whether the acrylic is drawn; false means the root shows the window brush instead.</summary>
    public bool IsActive => _controller is not null;

    /// <summary>Raised when the acrylic starts or stops being drawn, which happens only once its target
    /// connects or disconnects.</summary>
    public event EventHandler? ActiveChanged;

    /// <summary>Sets whether the window counts as active for the material.</summary>
    public void SetInputActive(bool active) => _config.IsInputActive = active;

    /// <summary>Tints the acrylic with the active theme's window colour, in <paramref name="theme"/>'s polarity.</summary>
    public void ApplyTheme(ElementTheme theme)
    {
        _theme = theme == ElementTheme.Light ? ElementTheme.Light : ElementTheme.Dark;
        var dark = _theme == ElementTheme.Dark;
        _config.Theme = dark ? SystemBackdropTheme.Dark : SystemBackdropTheme.Light;
        if (_controller is { } c)
        {
            var window = TokenColor.For(FlashTokens.Color.Bg.Window, dark);
            c.TintColor = window;
            c.FallbackColor = window;
            // The controller's default tint and luminosity let the desktop wash the panel out to grey; the
            // tokens keep it the smoked obsidian of the window colour. A custom theme sets its own glass.
            c.TintOpacity = Flash.Kit.Look.ActiveTheme.Current.Custom is { } custom
                ? (float)custom.GlassOpacity
                : (float)FlashTokens.Launcher.TintOpacity;
            c.LuminosityOpacity = (float)FlashTokens.Launcher.LuminosityOpacity;
        }
    }

    /// <inheritdoc />
    protected override void OnTargetConnected(ICompositionSupportsSystemBackdrop connectedTarget, XamlRoot xamlRoot)
    {
        base.OnTargetConnected(connectedTarget, xamlRoot);
        Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread().EnsureSystemDispatcherQueue();
        if (!DesktopAcrylicController.IsSupported())
        {
            ActiveChanged?.Invoke(this, EventArgs.Empty);
            return;
        }
        _controller = new DesktopAcrylicController { Kind = DesktopAcrylicKind.Base };
        ApplyTheme(_theme);
        _controller.AddSystemBackdropTarget(connectedTarget);
        _controller.SetSystemBackdropConfiguration(_config);
        ActiveChanged?.Invoke(this, EventArgs.Empty);
    }

    /// <inheritdoc />
    protected override void OnTargetDisconnected(ICompositionSupportsSystemBackdrop disconnectedTarget)
    {
        base.OnTargetDisconnected(disconnectedTarget);
        if (_controller is { } c)
        {
            _ = c.RemoveSystemBackdropTarget(disconnectedTarget);
            c.Dispose();
            _controller = null;
            ActiveChanged?.Invoke(this, EventArgs.Empty);
        }
    }

    /// <inheritdoc />
    protected override void OnDefaultSystemBackdropConfigurationChanged(ICompositionSupportsSystemBackdrop target, XamlRoot xamlRoot)
    {
        // The app owns its configuration, so the framework's default changing is not followed.
    }
}
