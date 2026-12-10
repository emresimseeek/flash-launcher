using Flash.App.Settings;
using Flash.Kit.PinOverlay;

namespace Flash.App.PinOverlay;

/// <summary>Owns all active always-on-top <see cref="PinOverlayWindow"/> instances on Windows.</summary>
internal sealed class PinOverlayController
{
    private readonly PinOverlayModel _model = new();
    private readonly Dictionary<Guid, PinOverlayWindow> _windows = [];
    private readonly Func<string?> _appearance;
    private readonly Action<string> _copyImage;

    public PinOverlayController(Func<string?> appearance, Action<string> copyImage)
    {
        _appearance = appearance;
        _copyImage = copyImage;
    }

    /// <summary>Current count of active pinned image overlays.</summary>
    public int Count => _model.Count;

    /// <summary>Pins <paramref name="imagePath"/> into an always-on-top overlay window.</summary>
    public Guid? PinImageFile(string imagePath)
    {
        if (string.IsNullOrWhiteSpace(imagePath) || !File.Exists(imagePath))
        {
            return null;
        }

        var (added, evictedId) = _model.PinImage(
            imagePath,
            PinOverlayMetrics.FallbackWidth,
            PinOverlayMetrics.FallbackHeight);

        if (evictedId is { } oldId && _windows.Remove(oldId, out var oldWindow))
        {
            oldWindow.Close();
        }

        var slotIndex = Math.Max(0, _model.Count - 1);
        var window = new PinOverlayWindow(added, slotIndex, _appearance());
        window.ZoomRequested += OnZoom;
        window.ResetZoomRequested += OnResetZoom;
        window.OpacityRequested += OnOpacity;
        window.CopyRequested += (_, path) => _copyImage(path);
        window.Gone += OnWindowGone;

        _windows[added.Id] = window;
        _ = WindowGlue.Activate(window);
        return added.Id;
    }

    /// <summary>Closes one pinned overlay window by id.</summary>
    public bool Unpin(Guid id)
    {
        var removed = _model.Unpin(id);
        if (_windows.Remove(id, out var window))
        {
            window.Close();
        }
        return removed;
    }

    /// <summary>Closes all active pinned overlay windows and clears model state.</summary>
    public void UnpinAll()
    {
        _ = _model.UnpinAll();
        var open = _windows.Values.ToArray();
        _windows.Clear();
        foreach (var window in open)
        {
            window.Close();
        }
    }

    private void OnZoom(Guid id, double delta)
    {
        if (_model.Zoom(id, delta) is { } updated && _windows.TryGetValue(id, out var window))
        {
            window.ApplyState(updated, resizeWindow: true);
        }
    }

    private void OnResetZoom(Guid id)
    {
        if (_model.ResetZoom(id) is { } updated && _windows.TryGetValue(id, out var window))
        {
            window.ApplyState(updated, resizeWindow: true);
        }
    }

    private void OnOpacity(Guid id, double delta)
    {
        if (_model.StepOpacity(id, delta) is { } updated && _windows.TryGetValue(id, out var window))
        {
            window.ApplyState(updated, resizeWindow: false);
        }
    }

    private void OnWindowGone(Guid id)
    {
        _ = _windows.Remove(id);
        _ = _model.Unpin(id);
    }
}
