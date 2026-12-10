using System.Globalization;
using Flash.Core;

namespace Flash.Kit.FocusDim;

/// <summary>Shared bounds, presets, and Win32 constants for Focus Dimmer.</summary>
public static class FocusDimMetrics
{
    /// <summary>Minimum dim overlay opacity (15%).</summary>
    public const double MinOpacity = 0.15;

    /// <summary>Maximum dim overlay opacity (80%).</summary>
    public const double MaxOpacity = 0.80;

    /// <summary>Default dim overlay opacity (45%).</summary>
    public const double DefaultOpacity = 0.45;

    /// <summary>Per-step dim opacity increment (10%).</summary>
    public const double OpacityStep = 0.10;

    /// <summary>Subtle preset opacity (25%).</summary>
    public const double PresetSubtle = 0.25;

    /// <summary>Focus preset opacity (45%).</summary>
    public const double PresetFocus = 0.45;

    /// <summary>Deep preset opacity (65%).</summary>
    public const double PresetDeep = 0.65;

    /// <summary>Minimum Win32 layered alpha byte (15%).</summary>
    public const byte MinAlphaByte = 38;

    /// <summary>Maximum Win32 layered alpha byte (80%).</summary>
    public const byte MaxAlphaByte = 204;

    /// <summary>Win32 COLORREF (BGR) for Space Black Matte dim layer.</summary>
    public const uint OverlayColorRef = 0x00060606u;
}

/// <summary>Kind of Windows-native Focus Dimmer row action.</summary>
public enum FocusDimActionKind
{
    /// <summary>Toggle Focus Dimmer on or off.</summary>
    Toggle,

    /// <summary>Enable Focus Dimmer at Subtle (25%) intensity.</summary>
    PresetSubtle,

    /// <summary>Enable Focus Dimmer at Focus (45%) intensity.</summary>
    PresetFocus,

    /// <summary>Enable Focus Dimmer at Deep (65%) intensity.</summary>
    PresetDeep,
}

/// <summary>Shared identity for Windows-native Focus Dimmer actions.</summary>
public static class FocusDimAction
{
    /// <summary>Display title for toggling Focus Dimmer.</summary>
    public const string ToggleTitle = "Toggle Focus Dimmer";

    /// <summary>Display title for Subtle (25%) preset.</summary>
    public const string PresetSubtleTitle = "Dimmer Subtle (25%)";

    /// <summary>Display title for Focus (45%) preset.</summary>
    public const string PresetFocusTitle = "Dimmer Focus (45%)";

    /// <summary>Display title for Deep (65%) preset.</summary>
    public const string PresetDeepTitle = "Dimmer Deep (65%)";

    private const string ToggleIcon = "flash.focus_dim.toggle";
    private const string SubtleIcon = "flash.focus_dim.subtle";
    private const string FocusIcon = "flash.focus_dim.focus";
    private const string DeepIcon = "flash.focus_dim.deep";

    /// <summary>Creates the synthetic actions-panel entries for Focus Dimmer.</summary>
    public static RowAction[] CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('D', Primary: true, Shift: false, Alt: true),
                Title: ToggleTitle,
                Footer: ToggleTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: PresetSubtleTitle,
                Footer: PresetSubtleTitle,
                NamesFrontApp: false,
                Icon: SubtleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: PresetFocusTitle,
                Footer: PresetFocusTitle,
                NamesFrontApp: false,
                Icon: FocusIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: PresetDeepTitle,
                Footer: PresetDeepTitle,
                NamesFrontApp: false,
                Icon: DeepIcon),
        };

    /// <summary>Identifies a synthetic Focus Dimmer action, or returns null.</summary>
    public static FocusDimActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon when action.Title == ToggleTitle => FocusDimActionKind.Toggle,
            SubtleIcon when action.Title == PresetSubtleTitle => FocusDimActionKind.PresetSubtle,
            FocusIcon when action.Title == PresetFocusTitle => FocusDimActionKind.PresetFocus,
            DeepIcon when action.Title == PresetDeepTitle => FocusDimActionKind.PresetDeep,
            _ => null,
        };
}

/// <summary>Platform driver abstraction for the click-through Focus Dimmer overlay window.</summary>
public interface IFocusDimDriver
{
    /// <summary>Creates the overlay window if needed and configures its initial alpha.</summary>
    bool EnsureOverlay(byte alphaByte);

    /// <summary>Updates the overlay window's layered alpha byte.</summary>
    bool UpdateAlpha(byte alphaByte);

    /// <summary>Positions the overlay immediately behind <paramref name="foregroundHwnd"/> across the virtual screen.</summary>
    bool PlaceBehindForeground(nint foregroundHwnd);

    /// <summary>Hides the overlay window without destroying it (e.g. when Flash itself is focused).</summary>
    void HideOverlay();

    /// <summary>Immediately destroys the overlay window and unhooks foreground tracking.</summary>
    void DestroyOverlay();
}

/// <summary>Pure C# state store for Focus Dimmer / Dim Inactive Windows.</summary>
public sealed class FocusDimModel
{
    private readonly HashSet<uint> _excludedPids = [];
    private readonly HashSet<nint> _excludedHwnds = [];

    /// <summary>Creates a model that always excludes <paramref name="selfProcessId"/> (Flash itself).</summary>
    public FocusDimModel(uint selfProcessId, double initialOpacity = FocusDimMetrics.DefaultOpacity)
    {
        SelfProcessId = selfProcessId;
        Opacity = ClampOpacity(initialOpacity);
    }

    /// <summary>Flash's own process ID, which is always excluded from dimming.</summary>
    public uint SelfProcessId { get; }

    /// <summary>True while Focus Dimmer is enabled.</summary>
    public bool IsEnabled { get; private set; }

    /// <summary>Current dim opacity clamped to [<see cref="FocusDimMetrics.MinOpacity"/>, <see cref="FocusDimMetrics.MaxOpacity"/>].</summary>
    public double Opacity { get; private set; }

    /// <summary>Win32 layered alpha byte matching <see cref="Opacity"/>.</summary>
    public byte AlphaByte => ToAlphaByte(Opacity);

    /// <summary>Clamps an opacity value into [<see cref="FocusDimMetrics.MinOpacity"/>, <see cref="FocusDimMetrics.MaxOpacity"/>].</summary>
    public static double ClampOpacity(double value)
    {
        if (!double.IsFinite(value))
        {
            return FocusDimMetrics.DefaultOpacity;
        }
        var clamped = Math.Clamp(value, FocusDimMetrics.MinOpacity, FocusDimMetrics.MaxOpacity);
        return Math.Round(clamped, 2, MidpointRounding.AwayFromZero);
    }

    /// <summary>Converts a dim opacity (<c>0.15..=0.80</c>) to a Win32 alpha byte (<c>38..=204</c>).</summary>
    public static byte ToAlphaByte(double opacity)
    {
        var clamped = ClampOpacity(opacity);
        var scaled = (int)Math.Round(clamped * 255.0, MidpointRounding.AwayFromZero);
        return (byte)Math.Clamp(scaled, FocusDimMetrics.MinAlphaByte, FocusDimMetrics.MaxAlphaByte);
    }

    /// <summary>Adds a process ID to the exclusion set.</summary>
    public void ExcludeProcess(uint pid)
    {
        if (pid != 0)
        {
            _excludedPids.Add(pid);
        }
    }

    /// <summary>Removes a process ID from the exclusion set (Flash's own PID remains excluded).</summary>
    public void IncludeProcess(uint pid) => _excludedPids.Remove(pid);

    /// <summary>Adds a window handle to the exclusion set.</summary>
    public void ExcludeWindow(nint hwnd)
    {
        if (hwnd != 0)
        {
            _excludedHwnds.Add(hwnd);
        }
    }

    /// <summary>Removes a window handle from the exclusion set.</summary>
    public void IncludeWindow(nint hwnd) => _excludedHwnds.Remove(hwnd);

    /// <summary>Returns true when inactive windows should be dimmed behind the given foreground window.</summary>
    public bool ShouldDim(uint foregroundPid, nint foregroundHwnd)
    {
        if (!IsEnabled || foregroundHwnd == 0)
        {
            return false;
        }
        if (SelfProcessId != 0 && foregroundPid == SelfProcessId)
        {
            return false;
        }
        if (foregroundPid != 0 && _excludedPids.Contains(foregroundPid))
        {
            return false;
        }
        return !_excludedHwnds.Contains(foregroundHwnd);
    }

    /// <summary>Formats a compact status summary (e.g. <c>"Focus Dim · 45%"</c> or <c>"Off"</c>).</summary>
    public string FormatSummary()
    {
        if (!IsEnabled)
        {
            return "Off";
        }
        var pct = (int)Math.Round(Opacity * 100.0, MidpointRounding.AwayFromZero);
        return $"Focus Dim \u00B7 {pct.ToString(CultureInfo.InvariantCulture)}%";
    }

    /// <summary>Enables Focus Dimmer and applies the overlay behind the current foreground window when eligible.</summary>
    public bool Enable(IFocusDimDriver driver, uint foregroundPid = 0, nint foregroundHwnd = 0)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!driver.EnsureOverlay(AlphaByte))
        {
            IsEnabled = false;
            return false;
        }
        IsEnabled = true;
        ApplyForeground(foregroundPid, foregroundHwnd, driver);
        return true;
    }

    /// <summary>Disables Focus Dimmer and immediately destroys the overlay window.</summary>
    public void Disable(IFocusDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        IsEnabled = false;
        driver.DestroyOverlay();
    }

    /// <summary>Toggles Focus Dimmer on or off and returns the new enabled state.</summary>
    public bool Toggle(IFocusDimDriver driver, uint foregroundPid = 0, nint foregroundHwnd = 0)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (IsEnabled)
        {
            Disable(driver);
            return false;
        }
        return Enable(driver, foregroundPid, foregroundHwnd);
    }

    /// <summary>Sets opacity (clamped) and updates or enables the overlay when requested.</summary>
    public double SetOpacity(
        double targetOpacity,
        IFocusDimDriver driver,
        bool enableIfDisabled = false,
        uint foregroundPid = 0,
        nint foregroundHwnd = 0)
    {
        ArgumentNullException.ThrowIfNull(driver);
        Opacity = ClampOpacity(targetOpacity);
        if (!IsEnabled && enableIfDisabled)
        {
            _ = Enable(driver, foregroundPid, foregroundHwnd);
        }
        else if (IsEnabled)
        {
            _ = driver.UpdateAlpha(AlphaByte);
        }
        return Opacity;
    }

    /// <summary>Steps opacity by <paramref name="delta"/> and updates the active overlay if enabled.</summary>
    public double StepOpacity(double delta, IFocusDimDriver driver) =>
        SetOpacity(Opacity + delta, driver, enableIfDisabled: false);

    /// <summary>Reacts to a foreground window change by placing or hiding the overlay.</summary>
    public void OnForegroundChanged(uint foregroundPid, nint foregroundHwnd, IFocusDimDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!IsEnabled)
        {
            return;
        }
        ApplyForeground(foregroundPid, foregroundHwnd, driver);
    }

    /// <summary>Cleanly tears down the overlay on application shutdown.</summary>
    public void Shutdown(IFocusDimDriver driver) => Disable(driver);

    private void ApplyForeground(uint foregroundPid, nint foregroundHwnd, IFocusDimDriver driver)
    {
        if (ShouldDim(foregroundPid, foregroundHwnd))
        {
            _ = driver.EnsureOverlay(AlphaByte);
            _ = driver.PlaceBehindForeground(foregroundHwnd);
        }
        else
        {
            driver.HideOverlay();
        }
    }
}
