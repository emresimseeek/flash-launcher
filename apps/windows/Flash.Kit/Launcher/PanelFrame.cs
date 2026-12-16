using Flash.Core;
using L = Flash.Design.FlashTokens.Launcher;
using LS = Flash.Design.FlashTokens.LauncherSize;

namespace Flash.Kit.Launcher;

/// <summary>User <c>[ui] window_size</c> preference multiplier applied on top of monitor-responsive sizing.</summary>
public enum LauncherWindowSize
{
    /// <summary>88% of the display-proportional base size.</summary>
    Compact,
    /// <summary>100% of the display-proportional base size.</summary>
    Default,
    /// <summary>115% of the display-proportional base size.</summary>
    Large,
}

/// <summary>Parses <c>[ui] window_size</c> TOML string values.</summary>
public static class LauncherWindowSizeParser
{
    /// <summary>Parses a setting string; unknown or null values default to <see cref="LauncherWindowSize.Default"/>.</summary>
    public static LauncherWindowSize Parse(string? value) => value?.Trim().ToLowerInvariant() switch
    {
        "compact" => LauncherWindowSize.Compact,
        "large" => LauncherWindowSize.Large,
        _ => LauncherWindowSize.Default,
    };

    /// <summary>Scale multiplier applied to the display-proportional base size.</summary>
    public static double ScaleFactor(LauncherWindowSize size) => size switch
    {
        LauncherWindowSize.Compact => 0.88,
        LauncherWindowSize.Large => 1.15,
        _ => 1.0,
    };
}

/// <summary>A logical size in effective pixels (DIPs).</summary>
public readonly record struct LogicalSize(double Width, double Height);

/// <summary>A rectangle in physical pixels.</summary>
public readonly record struct PixelRect(int X, int Y, int Width, int Height)
{
    /// <summary>Whether the point lies inside.</summary>
    public bool Contains(int x, int y) => x >= X && x < X + Width && y >= Y && y < Y + Height;

    /// <summary>One past the last column.</summary>
    public int Right => X + Width;

    /// <summary>One past the last row.</summary>
    public int Bottom => Y + Height;

    /// <summary>Whether it covers no pixel.</summary>
    public bool IsEmpty => Width <= 0 || Height <= 0;
}

/// <summary>One monitor: its work area in physical pixels and its scale (physical pixels per epx).</summary>
public readonly record struct MonitorArea(PixelRect WorkArea, double Scale);

/// <summary>What the panel shows, which fixes its height.</summary>
public abstract record PanelContent
{
    /// <summary>The search row alone.</summary>
    public sealed record SearchOnly : PanelContent;

    /// <summary>A list of <paramref name="Count"/> rows under a section header.</summary>
    public sealed record Rows(int Count) : PanelContent;

    /// <summary>One message line and the footer, no header.</summary>
    public sealed record Message : PanelContent;

    /// <summary>The empty query's home: <paramref name="RowCount"/> rows under <paramref name="Headers"/> section
    /// headers, <paramref name="Gaps"/> of them with a section gap above, the cold-start hint line, and a
    /// status line under the list (a failed action's line while the query is empty).</summary>
    public sealed record Home(int RowCount, int Headers, int Gaps, bool Hint, bool Status = false) : PanelContent;
}

/// <summary>Where the panel goes, as a pure function: it never calls Windows.</summary>
public static class PanelFrame
{
    /// <summary>The size preset the panel takes: the browser's while the web panel draws, else its scope's.</summary>
    public static WindowPreset PresetFor(bool isWebPanelShown, WindowPreset scopePreset) =>
        isWebPanelShown ? WindowPreset.Browser : scopePreset;

    /// <summary>Whether the panel must be framed again. The preset counts as much as the content: closing the web
    /// panel onto a list of the same height still has to leave the browser size.</summary>
    public static bool NeedsReframe(PanelContent shown, PanelContent now, WindowPreset applied, WindowPreset wanted) =>
        shown != now || applied != wanted;

    /// <summary>Everything a panel of rows draws above and below its list: the search row, the two dividers,
    /// the list's top padding and header, its bottom padding, and the footer.</summary>
    public const double ListChrome = L.SearchHeight + L.DividerWidth + L.ListTopPadding + L.SectionHeaderHeight
        + LauncherLayout.ListBottomPadding + L.DividerWidth + L.FooterHeight;

    /// <summary>The panel height in epx for <paramref name="content"/>.</summary>
    public static double Height(PanelContent content) => content switch
    {
        PanelContent.Rows r => L.SearchHeight + L.DividerWidth + L.ListTopPadding + L.SectionHeaderHeight
            + (Math.Min(Math.Max(r.Count, 0), L.MaxVisibleRows) * L.RowHeight)
            + LauncherLayout.ListBottomPadding + L.DividerWidth + L.FooterHeight,
        PanelContent.Home h => L.SearchHeight + L.DividerWidth + L.ListTopPadding + HomeLayout.ListHeight(h) + (h.Status ? L.RowHeight : 0)
            + LauncherLayout.ListBottomPadding + L.DividerWidth + L.FooterHeight,
        PanelContent.Message => L.SearchHeight + L.DividerWidth + L.ListTopPadding + L.RowHeight
            + LauncherLayout.ListBottomPadding + L.DividerWidth + L.FooterHeight,
        _ => L.SearchHeight,
    };

    /// <summary>The monitor under the cursor, or the nearest one when the cursor is on none.</summary>
    public static MonitorArea MonitorFor(IReadOnlyList<MonitorArea> monitors, int cursorX, int cursorY)
    {
        if (monitors.Count == 0)
        {
            throw new ArgumentException("no monitor", nameof(monitors));
        }
        foreach (var m in monitors)
        {
            if (m.WorkArea.Contains(cursorX, cursorY))
            {
                return m;
            }
        }
        return monitors.MinBy(m => Distance(m.WorkArea, cursorX, cursorY));
    }

    /// <summary>The panel rectangle on <paramref name="monitor"/>: the top edge fixed at the token fraction
    /// of the work area, centred, width and height clamped to the work area.</summary>
    public static PixelRect Compute(MonitorArea monitor, PanelContent content)
    {
        var area = monitor.WorkArea;
        var scale = monitor.Scale;
        var width = Math.Min(L.Width * scale, area.Width - (2 * L.ContentInset * scale));
        var top = area.Y + (int)Math.Round(L.TopFraction * area.Height);
        var height = Math.Min(Height(content) * scale, area.Y + area.Height - top);
        var w = (int)Math.Round(Math.Max(width, 0));
        return new PixelRect(area.X + ((area.Width - w) / 2), top, w, (int)Math.Round(Math.Max(height, 0)));
    }

    /// <summary>The monitor under the cursor, then the rectangle there.</summary>
    public static PixelRect Compute(IReadOnlyList<MonitorArea> monitors, int cursorX, int cursorY, PanelContent content) =>
        Compute(MonitorFor(monitors, cursorX, cursorY), content);

    /// <summary>Base launcher size in logical DIPs from the <c>launcherSize</c> design tokens, gently capped for small displays.</summary>
    public static LogicalSize BaseSize(double workWidthDip, double workHeightDip, LauncherWindowSize size = LauncherWindowSize.Default)
    {
        var (w, h) = size switch
        {
            LauncherWindowSize.Compact => (LS.CompactWidth, LS.CompactHeight),
            LauncherWindowSize.Large => (LS.LargeWidth, LS.LargeHeight),
            _ => (LS.StandardWidth, LS.StandardHeight),
        };
        var clampedW = workWidthDip > 0 ? Math.Min(w, Math.Floor(workWidthDip * 0.90)) : w;
        var clampedH = workHeightDip > 0 ? Math.Min(h, Math.Floor(workHeightDip * 0.90)) : h;
        return new LogicalSize(clampedW, clampedH);
    }

    /// <summary>Effective logical DIP size for <paramref name="preset"/> capped at 90% of the work area.</summary>
    public static LogicalSize PresetSize(
        double workWidthDip,
        double workHeightDip,
        LauncherWindowSize size = LauncherWindowSize.Default,
        WindowPreset preset = WindowPreset.Default)
    {
        var baseSize = BaseSize(workWidthDip, workHeightDip, size);
        double targetW;
        double targetH;
        switch (preset)
        {
            case WindowPreset.Studio:
                targetW = Math.Max(baseSize.Width, Math.Clamp(Math.Round(workWidthDip * 0.56, MidpointRounding.AwayFromZero), 880, 1180));
                targetH = Math.Max(baseSize.Height, Math.Clamp(Math.Round(workHeightDip * 0.64, MidpointRounding.AwayFromZero), 560, 760));
                break;
            case WindowPreset.Browser:
                targetW = Math.Max(baseSize.Width, Math.Clamp(Math.Round(workWidthDip * 0.62, MidpointRounding.AwayFromZero), 960, 1280));
                targetH = Math.Max(baseSize.Height, Math.Clamp(Math.Round(workHeightDip * 0.70, MidpointRounding.AwayFromZero), 620, 820));
                break;
            default:
                targetW = baseSize.Width;
                targetH = baseSize.Height;
                break;
        }
        var capW = Math.Min(Math.Floor(workWidthDip * 0.90), Math.Max(workWidthDip - (2 * L.ContentInset), 0));
        var capH = Math.Floor(workHeightDip * 0.90);
        return new LogicalSize(Math.Min(targetW, capW), Math.Min(targetH, capH));
    }

    /// <summary>Full visible list rows for a responsive panel height in logical DIPs.</summary>
    public static int VisibleRows(double panelHeightDip)
    {
        var available = Math.Max(panelHeightDip - ListChrome, L.RowHeight);
        return Math.Max(1, (int)Math.Floor(available / L.RowHeight));
    }

    /// <summary>Monitor-responsive panel rectangle in physical pixels, centered with a fixed top anchor.</summary>
    public static PixelRect ComputeResponsive(
        MonitorArea monitor,
        PanelContent content,
        LauncherWindowSize size = LauncherWindowSize.Default,
        WindowPreset preset = WindowPreset.Default)
    {
        var area = monitor.WorkArea;
        var scale = monitor.Scale > 0 ? monitor.Scale : 1.0;
        var workW = area.Width / scale;
        var workH = area.Height / scale;
        var effective = PresetSize(workW, workH, size, preset);
        var heightDip = content is PanelContent.SearchOnly && preset == WindowPreset.Default
            ? L.SearchHeight
            : effective.Height;
        var w = (int)Math.Round(Math.Max(effective.Width * scale, 0));
        var h = (int)Math.Round(Math.Max(Math.Min(heightDip * scale, area.Height), 0));
        var top = area.Y + (int)Math.Round(L.TopFraction * area.Height);
        var bottomOverflow = (top + h) - (area.Y + area.Height);
        if (bottomOverflow > 0)
        {
            top = Math.Max(area.Y, top - bottomOverflow);
        }
        return new PixelRect(area.X + ((area.Width - w) / 2), top, w, h);
    }

    private static long Distance(PixelRect r, int x, int y)
    {
        long dx = x < r.X ? r.X - x : x >= r.X + r.Width ? x - (r.X + r.Width - 1) : 0;
        long dy = y < r.Y ? r.Y - y : y >= r.Y + r.Height ? y - (r.Y + r.Height - 1) : 0;
        return (dx * dx) + (dy * dy);
    }
}
