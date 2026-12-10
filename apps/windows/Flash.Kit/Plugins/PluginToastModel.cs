using Flash.Core;
using Flash.Kit.Apps;

namespace Flash.Kit.Plugins;

/// <summary>
/// Headless state model for non-blocking plugin toast banners (<c>ctx.toast</c>) and
/// floating Space Black Matte HUD pills (<c>ctx.hud</c>).
/// Keyed by <see cref="PluginToastEvent.Id"/> so an <see cref="PluginToastStyle.Animated"/> toast
/// updates in place and does not auto-dismiss until completed or dismissed.
/// </summary>
public sealed class PluginToastModel(IUiTimers timers)
{
    /// <summary>How long a completed in-launcher toast remains visible.</summary>
    public static readonly TimeSpan ToastDismissDelay = TimeSpan.FromMilliseconds(3500);

    /// <summary>How long a floating HUD pill remains visible.</summary>
    public static readonly TimeSpan HudDismissDelay = TimeSpan.FromMilliseconds(1800);

    private IDisposable? _toastTimer;
    private IDisposable? _hudTimer;

    /// <summary>Raised whenever the active toast or HUD changes.</summary>
    public event Action? Changed;

    /// <summary>Currently visible in-launcher toast banner, or null when hidden.</summary>
    public PluginToastEvent? ActiveToast { get; private set; }

    /// <summary>Currently visible floating HUD pill, or null when hidden.</summary>
    public PluginToastEvent? ActiveHud { get; private set; }

    /// <summary>Most recently received non-HUD toast event (retained even after auto-dismiss).</summary>
    public PluginToastEvent? LastToast { get; private set; }

    /// <summary>Most recently received floating HUD event (retained even after auto-dismiss).</summary>
    public PluginToastEvent? LastHud { get; private set; }

    /// <summary>Routes a <see cref="PluginToastEvent"/> to either the floating HUD or in-launcher toast.</summary>
    public void Show(PluginToastEvent toast)
    {
        ArgumentNullException.ThrowIfNull(toast);
        if (toast.IsHud)
        {
            LastHud = toast;
            ActiveHud = toast;
            _hudTimer?.Dispose();
            _hudTimer = timers.Once(HudDismissDelay, DismissHud);
            Changed?.Invoke();
            return;
        }

        LastToast = toast;
        ActiveToast = toast;
        _toastTimer?.Dispose();
        _toastTimer = null;
        if (toast.Style != PluginToastStyle.Animated)
        {
            _toastTimer = timers.Once(ToastDismissDelay, DismissToast);
        }
        Changed?.Invoke();
    }

    /// <summary>Dismisses the active in-launcher toast banner.</summary>
    public void DismissToast()
    {
        _toastTimer?.Dispose();
        _toastTimer = null;
        if (ActiveToast is not null)
        {
            ActiveToast = null;
            Changed?.Invoke();
        }
    }

    /// <summary>Dismisses the active floating HUD pill.</summary>
    public void DismissHud()
    {
        _hudTimer?.Dispose();
        _hudTimer = null;
        if (ActiveHud is not null)
        {
            ActiveHud = null;
            Changed?.Invoke();
        }
    }
}
