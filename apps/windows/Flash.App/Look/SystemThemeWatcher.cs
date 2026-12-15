using Flash.Kit.Look;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.UI.ViewManagement;

namespace Flash.App.Look;

/// <summary>
/// Reads the Windows app mode and personalization accent from <see cref="UISettings"/> and reports changes on the
/// UI thread. <see cref="UISettings.ColorValuesChanged"/> is raised off the UI thread and often several times for
/// one change in Personalization, so a burst is coalesced into one read on the dispatcher.
/// </summary>
internal sealed partial class SystemThemeWatcher : IDisposable
{
    private readonly UISettings _settings = new();
    private readonly DispatcherQueue _queue;
    private readonly Action<SystemLook> _changed;
    private int _pending;
    private bool _disposed;

    /// <summary>Starts watching; <paramref name="changed"/> runs on the UI thread with the new look whenever it differs.</summary>
    public SystemThemeWatcher(DispatcherQueue queue, Action<SystemLook> changed)
    {
        _queue = queue;
        _changed = changed;
        Current = Read();
        _settings.ColorValuesChanged += OnColorValuesChanged;
    }

    /// <summary>The look read last.</summary>
    public SystemLook Current { get; private set; }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _settings.ColorValuesChanged -= OnColorValuesChanged;
    }

    private void OnColorValuesChanged(UISettings sender, object args)
    {
        if (Interlocked.Exchange(ref _pending, 1) == 1)
        {
            return;
        }
        if (!_queue.TryEnqueue(DispatcherQueuePriority.Low, Refresh))
        {
            _ = Interlocked.Exchange(ref _pending, 0);
        }
    }

    private void Refresh()
    {
        _ = Interlocked.Exchange(ref _pending, 0);
        if (_disposed)
        {
            return;
        }
        var look = Read();
        if (look == Current)
        {
            return;
        }
        Current = look;
        _changed(look);
    }

    // Dark mode is a light default text colour, the test Microsoft's light and dark theme guidance gives for
    // UIColorType.Foreground. A failed read keeps the last known look.
    private SystemLook Read()
    {
        try
        {
            var dark = SystemLook.IsColorLight(Rgb(_settings.GetColorValue(UIColorType.Foreground)));
            var ramp = new WindowsAccentRamp(
                Rgb(_settings.GetColorValue(UIColorType.Accent)),
                Rgb(_settings.GetColorValue(UIColorType.AccentLight1)),
                Rgb(_settings.GetColorValue(UIColorType.AccentLight2)),
                Rgb(_settings.GetColorValue(UIColorType.AccentLight3)),
                Rgb(_settings.GetColorValue(UIColorType.AccentDark1)),
                Rgb(_settings.GetColorValue(UIColorType.AccentDark2)),
                Rgb(_settings.GetColorValue(UIColorType.AccentDark3)));
            return new SystemLook(dark, ramp);
        }
        catch (Exception e) when (e is System.Runtime.InteropServices.COMException or UnauthorizedAccessException)
        {
            AppLog.Warn($"system colours not read hr=0x{e.HResult:X8}");
            return Current == default ? SystemLook.Unknown : Current;
        }
    }

    private static uint Rgb(Windows.UI.Color c) => ((uint)c.R << 16) | ((uint)c.G << 8) | c.B;
}
