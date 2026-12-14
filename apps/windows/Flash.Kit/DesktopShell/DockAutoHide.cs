namespace Flash.Kit.DesktopShell;

/// <summary>How a dock window stands.</summary>
public enum DockPresence
{
    /// <summary>No dock window (off, or a game in front).</summary>
    Off,

    /// <summary>The pill shows.</summary>
    Shown,

    /// <summary>Slid away: only the reveal strip is left at the edge.</summary>
    Hidden,
}

/// <summary>What the dock's visibility depends on at one moment.</summary>
/// <param name="Enabled">The dock switch.</param>
/// <param name="GameMode">A fullscreen game is in front.</param>
/// <param name="Mode">The auto-hide mode.</param>
/// <param name="Overlapped">A window covers the dock's edge.</param>
/// <param name="PointerInside">The pointer is on the dock or its reveal strip (or just left it).</param>
/// <param name="Holding">A menu, preview or drag of the dock is open.</param>
public readonly record struct DockVisibilityInputs(bool Enabled, bool GameMode, DockAutoHideMode Mode, bool Overlapped, bool PointerInside, bool Holding);

/// <summary>
/// When the dock shows. A game in front always takes it away entirely; otherwise the pointer on it or an open menu
/// keeps it out, smart mode hides it only while a window covers its edge, and always-hide keeps it away until the
/// pointer reaches the edge.
/// </summary>
public static class DockVisibility
{
    /// <summary>How long the pointer may be away before an auto-hiding dock slides off.</summary>
    public static readonly TimeSpan LeaveGrace = TimeSpan.FromMilliseconds(700);

    /// <summary>How long window moves are gathered before the overlap is checked again.</summary>
    public static readonly TimeSpan SettleDelay = TimeSpan.FromMilliseconds(120);

    /// <summary>The presence for <paramref name="inputs"/>.</summary>
    public static DockPresence Decide(DockVisibilityInputs inputs)
    {
        if (!inputs.Enabled || inputs.GameMode)
        {
            return DockPresence.Off;
        }
        if (inputs.PointerInside || inputs.Holding)
        {
            return DockPresence.Shown;
        }
        return inputs.Mode switch
        {
            DockAutoHideMode.Smart => inputs.Overlapped ? DockPresence.Hidden : DockPresence.Shown,
            DockAutoHideMode.Always => DockPresence.Hidden,
            _ => DockPresence.Shown,
        };
    }

    /// <summary>Whether the dock reserves its strip: only an always-visible dock asked to, and never during a game.</summary>
    public static bool Reserves(DockSettings settings, bool gameMode)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return settings.Enabled && !gameMode && settings.ReserveSpace && settings.AutoHide == DockAutoHideMode.AlwaysVisible;
    }

    /// <summary>Whether the open windows need watching for overlap (smart mode only).</summary>
    public static bool WatchesOverlap(DockSettings settings, bool gameMode)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return settings.Enabled && !gameMode && settings.AutoHide == DockAutoHideMode.Smart;
    }

    /// <summary>Whether any of <paramref name="windows"/> (the visible, not minimized ones) reaches into
    /// <paramref name="band"/>, the strip between the dock and its edge.</summary>
    public static bool Overlaps(IEnumerable<ShellRect> windows, ShellRect band)
    {
        ArgumentNullException.ThrowIfNull(windows);
        if (band.Width <= 0 || band.Height <= 0)
        {
            return false;
        }
        foreach (var w in windows)
        {
            if (w.Width > 0 && w.Height > 0 && w.X < band.Right && band.X < w.Right && w.Y < band.Bottom && band.Y < w.Bottom)
            {
                return true;
            }
        }
        return false;
    }
}
