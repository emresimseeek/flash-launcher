using System.Globalization;
using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.Kit.Windowing;

/// <summary>Shared bounds and stepping constants for Always On Top and Window Opacity.</summary>
public static class WindowPinOpacityMetrics
{
    /// <summary>Minimum allowed window opacity (30%).</summary>
    public const double MinOpacity = 0.30;

    /// <summary>Maximum allowed window opacity (100%).</summary>
    public const double MaxOpacity = 1.0;

    /// <summary>Default opaque state (100%).</summary>
    public const double DefaultOpacity = 1.0;

    /// <summary>Per-action opacity step (10%).</summary>
    public const double OpacityStep = 0.10;

    /// <summary>Minimum Win32 layered alpha byte corresponding to 30% opacity.</summary>
    public const byte MinAlphaByte = 77;

    /// <summary>Maximum Win32 layered alpha byte corresponding to 100% opacity.</summary>
    public const byte MaxAlphaByte = 255;

    /// <summary>Win32 <c>WS_EX_LAYERED</c> extended window style bit.</summary>
    public const long WsExLayered = 0x00080000L;
}

/// <summary>Kind of Windows-native Always On Top / Opacity row action.</summary>
public enum WindowPinOpacityActionKind
{
    /// <summary>Toggle the target window's <c>HWND_TOPMOST</c> state.</summary>
    ToggleAlwaysOnTop,

    /// <summary>Decrease the target window's opacity by 10%.</summary>
    DecreaseOpacity,

    /// <summary>Increase the target window's opacity by 10%.</summary>
    IncreaseOpacity,

    /// <summary>Reset the target window's opacity to 100%.</summary>
    ResetOpacity,
}

/// <summary>Shared identity for Windows-native Switch Windows pin and opacity actions.</summary>
public static class WindowPinOpacityAction
{
    /// <summary>Display title for toggling always-on-top.</summary>
    public const string ToggleAlwaysOnTopTitle = "Toggle Always On Top";

    /// <summary>Display title for decreasing window opacity.</summary>
    public const string DecreaseOpacityTitle = "Decrease Opacity (-10%)";

    /// <summary>Display title for increasing window opacity.</summary>
    public const string IncreaseOpacityTitle = "Increase Opacity (+10%)";

    /// <summary>Display title for resetting window opacity.</summary>
    public const string ResetOpacityTitle = "Reset Opacity (100%)";

    private const string ToggleIcon = "flash.window_pin.toggle";
    private const string DecreaseIcon = "flash.window_opacity.dec";
    private const string IncreaseIcon = "flash.window_opacity.inc";
    private const string ResetIcon = "flash.window_opacity.reset";

    /// <summary>Creates the synthetic actions-panel entries for an eligible Switch Windows row.</summary>
    public static RowAction[] CreateRowActions() =>
        new RowAction[]
        {
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: new Shortcut('T', Primary: true, Shift: true, Alt: false),
                Title: ToggleAlwaysOnTopTitle,
                Footer: ToggleAlwaysOnTopTitle,
                NamesFrontApp: false,
                Icon: ToggleIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: DecreaseOpacityTitle,
                Footer: DecreaseOpacityTitle,
                NamesFrontApp: false,
                Icon: DecreaseIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: IncreaseOpacityTitle,
                Footer: IncreaseOpacityTitle,
                NamesFrontApp: false,
                Icon: IncreaseIcon),
            new(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: null,
                Title: ResetOpacityTitle,
                Footer: ResetOpacityTitle,
                NamesFrontApp: false,
                Icon: ResetIcon),
        };

    /// <summary>Identifies a synthetic pin/opacity action, or returns null for other actions.</summary>
    public static WindowPinOpacityActionKind? Match(RowAction action) =>
        action.Icon switch
        {
            ToggleIcon when action.Title == ToggleAlwaysOnTopTitle => WindowPinOpacityActionKind.ToggleAlwaysOnTop,
            DecreaseIcon when action.Title == DecreaseOpacityTitle => WindowPinOpacityActionKind.DecreaseOpacity,
            IncreaseIcon when action.Title == IncreaseOpacityTitle => WindowPinOpacityActionKind.IncreaseOpacity,
            ResetIcon when action.Title == ResetOpacityTitle => WindowPinOpacityActionKind.ResetOpacity,
            _ => null,
        };

    /// <summary>Returns true when a launcher row belongs to Switch Windows.</summary>
    public static bool IsEligibleWindowRow(ushort kind, SearchScope scope) =>
        kind == RecordKinds.Window || scope == SearchScope.OpenWindows;

    /// <summary>Parses a hex window handle from a raw token or prefixed item key (e.g. <c>"open_windows:1a2b"</c>).</summary>
    public static bool TryParseHandle(string? itemKeyOrToken, out nint handle)
    {
        handle = 0;
        if (string.IsNullOrWhiteSpace(itemKeyOrToken))
        {
            return false;
        }
        var span = itemKeyOrToken.AsSpan().Trim();
        var sep = span.LastIndexOf(':');
        if (sep >= 0)
        {
            span = span[(sep + 1)..];
        }
        if (span.IsEmpty || !ulong.TryParse(span, NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture, out var raw) || raw == 0)
        {
            return false;
        }
        handle = unchecked((nint)raw);
        return handle != 0;
    }
}

/// <summary>Tracked always-on-top and opacity state for one native window handle.</summary>
public sealed record WindowPinOpacityState(
    nint Handle,
    bool IsPinned,
    double Opacity,
    bool HadLayeredStyle,
    nint OriginalExStyle);

/// <summary>Platform driver abstraction for native window z-order and layered alpha operations.</summary>
public interface IWindowPinOpacityDriver
{
    /// <summary>Returns true if <paramref name="hwnd"/> still refers to an open window.</summary>
    bool IsWindowValid(nint hwnd);

    /// <summary>Reads the current <c>GWL_EXSTYLE</c> bitmask of <paramref name="hwnd"/>.</summary>
    bool TryGetExStyle(nint hwnd, out nint exStyle);

    /// <summary>Sets or clears <c>HWND_TOPMOST</c> on <paramref name="hwnd"/>.</summary>
    bool TrySetAlwaysOnTop(nint hwnd, bool alwaysOnTop);

    /// <summary>Applies layered alpha or restores the original extended style on <paramref name="hwnd"/>.</summary>
    bool TrySetOpacity(nint hwnd, nint originalExStyle, bool hadLayeredStyle, byte alphaByte, bool restoreOriginalStyle);
}

/// <summary>Pure C# state store for pinned windows and per-window opacity with safe cleanup and restoration.</summary>
public sealed class WindowPinOpacityModel
{
    private readonly HashSet<nint> _pinned = [];
    private readonly Dictionary<nint, WindowPinOpacityState> _states = [];

    /// <summary>Number of currently tracked windows with modified pin or opacity state.</summary>
    public int TrackedCount => _states.Count;

    /// <summary>Currently pinned always-on-top window handles.</summary>
    public IReadOnlyCollection<nint> PinnedHandles => _pinned;

    /// <summary>Clamps an opacity value into [<see cref="WindowPinOpacityMetrics.MinOpacity"/>, <see cref="WindowPinOpacityMetrics.MaxOpacity"/>].</summary>
    public static double ClampOpacity(double value)
    {
        if (!double.IsFinite(value))
        {
            return WindowPinOpacityMetrics.DefaultOpacity;
        }
        var clamped = Math.Clamp(value, WindowPinOpacityMetrics.MinOpacity, WindowPinOpacityMetrics.MaxOpacity);
        return Math.Round(clamped, 2, MidpointRounding.AwayFromZero);
    }

    /// <summary>Converts an opacity fraction (<c>0.30..=1.0</c>) to a Win32 alpha byte (<c>77..=255</c>).</summary>
    public static byte ToAlphaByte(double opacity)
    {
        var clamped = ClampOpacity(opacity);
        var scaled = (int)Math.Round(clamped * WindowPinOpacityMetrics.MaxAlphaByte, MidpointRounding.AwayFromZero);
        return (byte)Math.Clamp(scaled, WindowPinOpacityMetrics.MinAlphaByte, WindowPinOpacityMetrics.MaxAlphaByte);
    }

    /// <summary>Returns true when <paramref name="hwnd"/> is currently marked always-on-top.</summary>
    public bool IsPinned(nint hwnd) => _pinned.Contains(hwnd);

    /// <summary>Returns the current opacity of <paramref name="hwnd"/> (defaults to 1.0).</summary>
    public double GetOpacity(nint hwnd) =>
        _states.TryGetValue(hwnd, out var state) ? state.Opacity : WindowPinOpacityMetrics.DefaultOpacity;

    /// <summary>Formats a compact badge summarizing pin and translucency state (e.g. <c>"Pinned · 80%"</c>).</summary>
    public string FormatBadge(nint hwnd)
    {
        var pinned = IsPinned(hwnd);
        var opacityPct = (int)Math.Round(GetOpacity(hwnd) * 100.0, MidpointRounding.AwayFromZero);
        var translucent = opacityPct < 100;
        if (pinned && translucent)
        {
            return $"Pinned \u00B7 {opacityPct.ToString(CultureInfo.InvariantCulture)}%";
        }
        if (pinned)
        {
            return "Pinned";
        }
        return translucent ? $"{opacityPct.ToString(CultureInfo.InvariantCulture)}%" : string.Empty;
    }

    /// <summary>Toggles always-on-top for <paramref name="hwnd"/>; returns false safely if the OS call fails.</summary>
    public (bool Success, bool IsPinned) ToggleAlwaysOnTop(nint hwnd, IWindowPinOpacityDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (hwnd == 0 || !driver.IsWindowValid(hwnd))
        {
            return (false, false);
        }

        var nextPinned = !_pinned.Contains(hwnd);
        if (!driver.TrySetAlwaysOnTop(hwnd, nextPinned))
        {
            return (false, _pinned.Contains(hwnd));
        }

        if (!_states.TryGetValue(hwnd, out var existing))
        {
            var hasStyle = driver.TryGetExStyle(hwnd, out var exStyle);
            var hadLayered = hasStyle && (((long)exStyle & WindowPinOpacityMetrics.WsExLayered) != 0);
            existing = new WindowPinOpacityState(
                hwnd,
                IsPinned: false,
                Opacity: WindowPinOpacityMetrics.DefaultOpacity,
                HadLayeredStyle: hadLayered,
                OriginalExStyle: exStyle);
        }

        var updated = existing with { IsPinned = nextPinned };
        if (nextPinned)
        {
            _pinned.Add(hwnd);
        }
        else
        {
            _pinned.Remove(hwnd);
        }
        StoreOrDrop(updated);
        return (true, nextPinned);
    }

    /// <summary>Steps opacity for <paramref name="hwnd"/> by <paramref name="delta"/> and applies it via <paramref name="driver"/>.</summary>
    public (bool Success, double Opacity) StepOpacity(nint hwnd, double delta, IWindowPinOpacityDriver driver)
    {
        var current = GetOpacity(hwnd);
        return SetOpacity(hwnd, current + delta, driver);
    }

    /// <summary>Sets opacity for <paramref name="hwnd"/> to <paramref name="targetOpacity"/> (clamped to 30%..100%).</summary>
    public (bool Success, double Opacity) SetOpacity(nint hwnd, double targetOpacity, IWindowPinOpacityDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (hwnd == 0 || !driver.IsWindowValid(hwnd))
        {
            return (false, GetOpacity(hwnd));
        }

        var clamped = ClampOpacity(targetOpacity);
        if (!_states.TryGetValue(hwnd, out var existing))
        {
            if (!driver.TryGetExStyle(hwnd, out var exStyle))
            {
                return (false, WindowPinOpacityMetrics.DefaultOpacity);
            }
            var hadLayered = ((long)exStyle & WindowPinOpacityMetrics.WsExLayered) != 0;
            existing = new WindowPinOpacityState(
                hwnd,
                IsPinned: _pinned.Contains(hwnd),
                Opacity: WindowPinOpacityMetrics.DefaultOpacity,
                HadLayeredStyle: hadLayered,
                OriginalExStyle: exStyle);
        }

        var restoreStyle = clamped >= WindowPinOpacityMetrics.MaxOpacity;
        var alpha = ToAlphaByte(clamped);
        if (!driver.TrySetOpacity(hwnd, existing.OriginalExStyle, existing.HadLayeredStyle, alpha, restoreStyle))
        {
            return (false, existing.Opacity);
        }

        var updated = existing with { Opacity = clamped };
        StoreOrDrop(updated);
        return (true, clamped);
    }

    /// <summary>Resets opacity for <paramref name="hwnd"/> to 100%, preserving pin state.</summary>
    public bool ResetOpacity(nint hwnd, IWindowPinOpacityDriver driver) =>
        SetOpacity(hwnd, WindowPinOpacityMetrics.DefaultOpacity, driver).Success;

    /// <summary>Restores both always-on-top and opacity defaults for <paramref name="hwnd"/>.</summary>
    public bool Reset(nint hwnd, IWindowPinOpacityDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (!_states.TryGetValue(hwnd, out var state))
        {
            return false;
        }
        var ok = true;
        if (driver.IsWindowValid(hwnd))
        {
            if (state.IsPinned)
            {
                ok &= driver.TrySetAlwaysOnTop(hwnd, alwaysOnTop: false);
            }
            if (state.Opacity < WindowPinOpacityMetrics.MaxOpacity)
            {
                ok &= driver.TrySetOpacity(
                    hwnd,
                    state.OriginalExStyle,
                    state.HadLayeredStyle,
                    WindowPinOpacityMetrics.MaxAlphaByte,
                    restoreOriginalStyle: true);
            }
        }
        _pinned.Remove(hwnd);
        _states.Remove(hwnd);
        return ok;
    }

    /// <summary>Removes entries for windows that have been closed; returns how many were pruned.</summary>
    public int PruneClosed(Func<nint, bool> isWindowValid)
    {
        ArgumentNullException.ThrowIfNull(isWindowValid);
        var stale = new List<nint>();
        foreach (var hwnd in _states.Keys)
        {
            if (!isWindowValid(hwnd))
            {
                stale.Add(hwnd);
            }
        }
        foreach (var hwnd in stale)
        {
            _pinned.Remove(hwnd);
            _states.Remove(hwnd);
        }
        return stale.Count;
    }

    /// <summary>Restores always-on-top and opacity for every tracked live window and clears all tracking state.</summary>
    public int RestoreAll(IWindowPinOpacityDriver driver)
    {
        ArgumentNullException.ThrowIfNull(driver);
        var snapshot = _states.Values.ToArray();
        var restored = 0;
        foreach (var state in snapshot)
        {
            if (driver.IsWindowValid(state.Handle))
            {
                if (state.IsPinned)
                {
                    _ = driver.TrySetAlwaysOnTop(state.Handle, alwaysOnTop: false);
                }
                if (state.Opacity < WindowPinOpacityMetrics.MaxOpacity)
                {
                    _ = driver.TrySetOpacity(
                        state.Handle,
                        state.OriginalExStyle,
                        state.HadLayeredStyle,
                        WindowPinOpacityMetrics.MaxAlphaByte,
                        restoreOriginalStyle: true);
                }
                restored++;
            }
        }
        _pinned.Clear();
        _states.Clear();
        return restored;
    }

    private void StoreOrDrop(WindowPinOpacityState state)
    {
        if (!state.IsPinned && state.Opacity >= WindowPinOpacityMetrics.MaxOpacity)
        {
            _states.Remove(state.Handle);
        }
        else
        {
            _states[state.Handle] = state;
        }
    }
}
