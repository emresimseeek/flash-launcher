using System.Globalization;
using Flash.Core;

namespace Flash.Kit.SystemMonitor;

/// <summary>Shared thresholds, timing, and layout constants for Mini System Monitor.</summary>
public static class TrayMonitorMetrics
{
    /// <summary>CPU or memory percentage at or above which high-load state is flagged.</summary>
    public const double HighLoadThreshold = 85.0;

    /// <summary>Polling interval in milliseconds while the monitor pill is enabled.</summary>
    public const int SampleIntervalMs = 2000;

    /// <summary>Default floating pill width in effective pixels.</summary>
    public const double PillWidth = 340.0;

    /// <summary>Default floating pill height in effective pixels.</summary>
    public const double PillHeight = 44.0;

    /// <summary>Margin kept inside the monitor work area when docking the pill.</summary>
    public const double ScreenMargin = 20.0;
}

/// <summary>Display format mode for the Mini System Monitor pill.</summary>
public enum TrayMonitorMode
{
    /// <summary>Compact CPU and RAM percentages (<c>CPU 14% · RAM 62%</c>).</summary>
    Compact,

    /// <summary>CPU percentage only (<c>CPU 14%</c>).</summary>
    CpuOnly,

    /// <summary>Memory percentage and GB usage (<c>RAM 62% (19.8/32.0 GB)</c>).</summary>
    MemoryOnly,

    /// <summary>CPU, RAM, and network throughput (<c>CPU 14% · RAM 62% · ↓1.2 M/s ↑120 K/s</c>).</summary>
    Full,
}

/// <summary>Integer pixel rectangle representing a monitor work area or floating pill bounds.</summary>
public readonly record struct TrayMonitorBounds(int X, int Y, int Width, int Height);

/// <summary>Shared identity for the Windows-side Mini System Monitor action.</summary>
public static class TrayMonitorAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Mini System Monitor";

    private const string SentinelIcon = "flash.tray_monitor";

    /// <summary>Creates the synthetic actions-panel entry for toggling Mini System Monitor.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('M', Primary: true, Shift: false, Alt: true),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Mini System Monitor entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;
}

/// <summary>Immutable snapshot of sampled CPU, memory, and optional network stats.</summary>
public sealed record TrayMonitorSnapshot(
    double CpuPercent,
    double MemoryPercent,
    ulong MemoryUsedBytes,
    ulong MemoryTotalBytes,
    ulong NetDownBytesPerSec = 0,
    ulong NetUpBytesPerSec = 0)
{
    /// <summary>CPU utilization clamped to <c>[0, 100]</c>.</summary>
    public double ClampedCpuPercent =>
        double.IsFinite(CpuPercent) ? Math.Clamp(CpuPercent, 0.0, 100.0) : 0.0;

    /// <summary>Memory utilization clamped to <c>[0, 100]</c>.</summary>
    public double ClampedMemoryPercent =>
        double.IsFinite(MemoryPercent) ? Math.Clamp(MemoryPercent, 0.0, 100.0) : 0.0;

    /// <summary>True when either CPU or memory meets or exceeds <see cref="TrayMonitorMetrics.HighLoadThreshold"/>.</summary>
    public bool IsHighLoad =>
        ClampedCpuPercent >= TrayMonitorMetrics.HighLoadThreshold
        || ClampedMemoryPercent >= TrayMonitorMetrics.HighLoadThreshold;

    /// <summary>Formats this snapshot for <paramref name="mode"/> using <see cref="CultureInfo.InvariantCulture"/>.</summary>
    public string Format(TrayMonitorMode mode)
    {
        var cpu = ((int)Math.Round(ClampedCpuPercent, MidpointRounding.AwayFromZero))
            .ToString(CultureInfo.InvariantCulture);
        var mem = ((int)Math.Round(ClampedMemoryPercent, MidpointRounding.AwayFromZero))
            .ToString(CultureInfo.InvariantCulture);

        return mode switch
        {
            TrayMonitorMode.CpuOnly => $"CPU {cpu}%",
            TrayMonitorMode.MemoryOnly =>
                $"RAM {mem}% ({FormatGigabytes(MemoryUsedBytes)}/{FormatGigabytes(MemoryTotalBytes)} GB)",
            TrayMonitorMode.Full =>
                $"CPU {cpu}% \u00B7 RAM {mem}% \u00B7 \u2193{FormatRate(NetDownBytesPerSec)} \u2191{FormatRate(NetUpBytesPerSec)}",
            _ => $"CPU {cpu}% \u00B7 RAM {mem}%",
        };
    }

    /// <summary>Formats a throughput rate in <c>B/s</c>, <c>K/s</c>, <c>M/s</c>, or <c>G/s</c>.</summary>
    public static string FormatRate(ulong bytesPerSec)
    {
        if (bytesPerSec < 1024UL)
        {
            return $"{bytesPerSec.ToString(CultureInfo.InvariantCulture)} B/s";
        }
        if (bytesPerSec < 1_048_576UL)
        {
            var kb = bytesPerSec / 1024.0;
            return kb >= 100.0
                ? $"{((int)Math.Round(kb, MidpointRounding.AwayFromZero)).ToString(CultureInfo.InvariantCulture)} K/s"
                : $"{kb.ToString("0.0", CultureInfo.InvariantCulture)} K/s";
        }
        if (bytesPerSec < 1_073_741_824UL)
        {
            var mb = bytesPerSec / 1_048_576.0;
            return $"{mb.ToString("0.0", CultureInfo.InvariantCulture)} M/s";
        }
        var gb = bytesPerSec / 1_073_741_824.0;
        return $"{gb.ToString("0.0", CultureInfo.InvariantCulture)} G/s";
    }

    /// <summary>Formats a byte count in gigabytes with one decimal place.</summary>
    public static string FormatGigabytes(ulong bytes)
    {
        var gb = bytes / 1_073_741_824.0;
        return gb.ToString("0.0", CultureInfo.InvariantCulture);
    }

    /// <summary>Computes CPU utilization percentage from two Win32 <c>GetSystemTimes</c> snapshots.</summary>
    public static double ComputeCpuPercent(
        ulong prevIdle,
        ulong prevKernel,
        ulong prevUser,
        ulong curIdle,
        ulong curKernel,
        ulong curUser)
    {
        if (curIdle < prevIdle || curKernel < prevKernel || curUser < prevUser)
        {
            return 0.0;
        }
        var idleDelta = curIdle - prevIdle;
        var kernelDelta = curKernel - prevKernel;
        var userDelta = curUser - prevUser;
        var total = kernelDelta + userDelta;
        if (total == 0 || idleDelta >= total)
        {
            return 0.0;
        }
        var busy = total - idleDelta;
        return Math.Clamp((busy * 100.0) / total, 0.0, 100.0);
    }
}

/// <summary>Presenter and timer lifecycle seam for headless Mini System Monitor tests.</summary>
public interface ITrayMonitorPresenter
{
    /// <summary>Shows the floating pill with initial text and load state.</summary>
    void Show(string text, bool isHighLoad);

    /// <summary>Updates the visible pill text and load state.</summary>
    void Update(string text, bool isHighLoad);

    /// <summary>Hides the floating pill.</summary>
    void Hide();

    /// <summary>Starts periodic sampling timer (only called when enabled).</summary>
    void StartTimer();

    /// <summary>Stops periodic sampling timer (always called when disabled).</summary>
    void StopTimer();
}

/// <summary>Pure C# state store for Mini System Monitor with zero background timers while disabled.</summary>
public sealed class TrayMonitorModel
{
    private static readonly TrayMonitorSnapshot _emptySnapshot = new(0.0, 0.0, 0UL, 0UL, 0UL, 0UL);

    /// <summary>True while the Mini System Monitor pill and its sampling timer are active.</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Current display mode.</summary>
    public TrayMonitorMode Mode { get; private set; } = TrayMonitorMode.Compact;

    /// <summary>Most recent sampled snapshot, or null before the first sample.</summary>
    public TrayMonitorSnapshot? Latest { get; private set; }

    /// <summary>Formatted text for the latest snapshot (or zeroed placeholder if none sampled yet).</summary>
    public string CurrentText => (Latest ?? _emptySnapshot).Format(Mode);

    /// <summary>True when the latest snapshot indicates high load.</summary>
    public bool IsHighLoad => Latest is { IsHighLoad: true };

    /// <summary>Enables the monitor pill and starts the sampling timer.</summary>
    public void Enable(ITrayMonitorPresenter presenter, TrayMonitorSnapshot? initial = null)
    {
        ArgumentNullException.ThrowIfNull(presenter);
        if (initial is not null)
        {
            Latest = initial;
        }
        IsEnabled = true;
        presenter.Show(CurrentText, IsHighLoad);
        presenter.StartTimer();
    }

    /// <summary>Disables the monitor pill and immediately stops the sampling timer.</summary>
    public void Disable(ITrayMonitorPresenter presenter)
    {
        ArgumentNullException.ThrowIfNull(presenter);
        IsEnabled = false;
        presenter.StopTimer();
        presenter.Hide();
    }

    /// <summary>Toggles enabled state and returns the new <see cref="IsEnabled"/> value.</summary>
    public bool Toggle(ITrayMonitorPresenter presenter, TrayMonitorSnapshot? initial = null)
    {
        ArgumentNullException.ThrowIfNull(presenter);
        if (IsEnabled)
        {
            Disable(presenter);
            return false;
        }
        Enable(presenter, initial);
        return true;
    }

    /// <summary>Cycles to the next display mode and updates the presenter if enabled.</summary>
    public TrayMonitorMode CycleMode(ITrayMonitorPresenter presenter)
    {
        ArgumentNullException.ThrowIfNull(presenter);
        var next = Mode switch
        {
            TrayMonitorMode.Compact => TrayMonitorMode.CpuOnly,
            TrayMonitorMode.CpuOnly => TrayMonitorMode.MemoryOnly,
            TrayMonitorMode.MemoryOnly => TrayMonitorMode.Full,
            _ => TrayMonitorMode.Compact,
        };
        SetMode(next, presenter);
        return next;
    }

    /// <summary>Sets the display mode and updates the presenter if enabled.</summary>
    public void SetMode(TrayMonitorMode mode, ITrayMonitorPresenter presenter)
    {
        ArgumentNullException.ThrowIfNull(presenter);
        Mode = mode;
        if (IsEnabled)
        {
            presenter.Update(CurrentText, IsHighLoad);
        }
    }

    /// <summary>Records a new sample and updates the presenter when enabled.</summary>
    public void IngestSample(TrayMonitorSnapshot sample, ITrayMonitorPresenter presenter)
    {
        ArgumentNullException.ThrowIfNull(sample);
        ArgumentNullException.ThrowIfNull(presenter);
        Latest = sample;
        if (IsEnabled)
        {
            presenter.Update(CurrentText, IsHighLoad);
        }
    }

    /// <summary>Computes a top-right docked rectangle inside <paramref name="workArea"/>.</summary>
    public static TrayMonitorBounds TopRightBounds(TrayMonitorBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = TrayMonitorMetrics.ScreenMargin * s;
        var width = Math.Min(TrayMonitorMetrics.PillWidth * s, Math.Max(workArea.Width - margin, 160.0));
        var height = Math.Min(TrayMonitorMetrics.PillHeight * s, Math.Max(workArea.Height - margin, 36.0));
        var x = Math.Max(workArea.X, workArea.X + workArea.Width - width - margin);
        var y = Math.Max(workArea.Y, workArea.Y + margin);
        return new TrayMonitorBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }
}
