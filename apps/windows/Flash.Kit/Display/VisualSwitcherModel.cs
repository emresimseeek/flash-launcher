using System.Globalization;
using System.Text;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Snapshot of a top-level user window displayed in the Visual Window Switcher grid.</summary>
public sealed record VisualWindowCard(
    nint Hwnd,
    string Title,
    string ProcessName,
    bool IsMinimized,
    bool IsForeground,
    int MonitorIndex);

/// <summary>Target rectangle in overlay client pixels for a live DWM window thumbnail.</summary>
public sealed record ThumbnailPlacement(
    nint SourceHwnd,
    int Left,
    int Top,
    int Right,
    int Bottom);

/// <summary>Keyboard navigation direction inside the 2D card grid.</summary>
public enum VisualSwitcherDirection
{
    /// <summary>Move selection one card to the left.</summary>
    Left,

    /// <summary>Move selection one card to the right.</summary>
    Right,

    /// <summary>Move selection one row up.</summary>
    Up,

    /// <summary>Move selection one row down.</summary>
    Down,

    /// <summary>Advance to next card with wrap-around (Tab).</summary>
    Next,

    /// <summary>Move to previous card with wrap-around (Shift+Tab).</summary>
    Previous,
}

/// <summary>Actions exposed in the launcher Actions panel for the Visual Window Switcher.</summary>
public enum VisualSwitcherActionKind
{
    /// <summary>Toggle the Visual Window Switcher overlay.</summary>
    ToggleOverlay,

    /// <summary>Open the switcher and pre-select the previous window.</summary>
    NextWindow,
}

/// <summary>Layout constants for the Visual Window Switcher overlay.</summary>
public static class VisualSwitcherMetrics
{
    /// <summary>Number of card columns in the 2D switcher grid.</summary>
    public const int Columns = 3;

    /// <summary>Card width in DIPs.</summary>
    public const int CardWidth = 264;

    /// <summary>Card height in DIPs.</summary>
    public const int CardHeight = 186;

    /// <summary>Thumbnail preview area height inside a card in DIPs.</summary>
    public const int ThumbnailHeight = 128;

    /// <summary>Default overlay window width in DIPs.</summary>
    public const int OverlayWidth = 860;

    /// <summary>Default overlay window height in DIPs.</summary>
    public const int OverlayHeight = 560;
}

/// <summary>Native Win32 window enumeration, DWM thumbnail, and activation driver.</summary>
public interface IVisualSwitcherDriver
{
    /// <summary>Enumerates visible top-level user windows in Z-order, excluding <paramref name="excludeHwnd"/>.</summary>
    IReadOnlyList<VisualWindowCard> EnumerateWindows(nint excludeHwnd);

    /// <summary>Restores (if minimized) and activates <paramref name="card"/>.</summary>
    bool ActivateWindow(VisualWindowCard card);

    /// <summary>Synchronizes live DWM thumbnails for the currently visible cards, unregistering stale handles.</summary>
    void SyncThumbnails(nint hostHwnd, IReadOnlyList<ThumbnailPlacement> placements);

    /// <summary>Immediately unregisters all active DWM thumbnail handles.</summary>
    void ClearThumbnails();
}

/// <summary>Host callback for rendering updates to the Visual Window Switcher overlay.</summary>
public interface IVisualSwitcherHost
{
    /// <summary>Renders the latest model state to the overlay window if open.</summary>
    void RenderOverlay();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Visual Window Switcher.</summary>
public static class VisualSwitcherAction
{
    /// <summary>Icon key for toggling the Visual Window Switcher overlay.</summary>
    public const string ToggleIcon = "visual-switcher-toggle";

    /// <summary>Icon key for quick-switching to the previous window.</summary>
    public const string NextIcon = "visual-switcher-next";

    /// <summary>Global shortcut to toggle the Visual Window Switcher (Ctrl+Alt+X, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('X', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Visual Window Switcher.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Visual Window Switcher (AltTab Cards)",
            Footer: "Window Switcher",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Switch to Previous Window",
            Footer: "Previous Window",
            NamesFrontApp: false,
            Icon: NextIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="VisualSwitcherActionKind"/>.</summary>
    public static VisualSwitcherActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => VisualSwitcherActionKind.ToggleOverlay,
        NextIcon => VisualSwitcherActionKind.NextWindow,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Visual Window Switcher / AltTab Card Overlay.
/// Supports Alt-Tab 2nd-card default selection, Turkish case and diacritic-insensitive live search,
/// 2D arrow/Tab/1..9 grid navigation, and strictly privacy-safe count-only logging.
/// </summary>
public sealed class VisualSwitcherModel
{
    private List<VisualWindowCard> _allCards = [];
    private List<VisualWindowCard> _filteredCards = [];

    /// <summary>Whether the switcher overlay is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Active live-search query text.</summary>
    public string Query { get; private set; } = string.Empty;

    /// <summary>Currently selected index inside <see cref="FilteredCards"/> (-1 when empty).</summary>
    public int SelectedIndex { get; private set; } = -1;

    /// <summary>Whether the most recent close resulted from activating a window.</summary>
    public bool LastActivated { get; private set; }

    /// <summary>All enumerated top-level windows.</summary>
    public IReadOnlyList<VisualWindowCard> AllCards => _allCards;

    /// <summary>Windows matching the active <see cref="Query"/>.</summary>
    public IReadOnlyList<VisualWindowCard> FilteredCards => _filteredCards;

    /// <summary>Currently selected card, or null if none.</summary>
    public VisualWindowCard? SelectedCard =>
        SelectedIndex >= 0 && SelectedIndex < _filteredCards.Count
            ? _filteredCards[SelectedIndex]
            : null;

    /// <summary>
    /// Normalizes text for Turkish case and diacritic-insensitive matching:
    /// maps İ/ı/I/i -> i, Ç/ç -> c, Ğ/ğ -> g, Ö/ö -> o, Ş/ş -> s, Ü/ü -> u and strips combining marks.
    /// </summary>
    public static string NormalizeForSearch(string? text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return string.Empty;
        }

        var sb = new StringBuilder(text.Length);
        var decomposed = text.Normalize(NormalizationForm.FormD);
        for (var i = 0; i < decomposed.Length; i++)
        {
            var ch = decomposed[i];
            if (CharUnicodeInfo.GetUnicodeCategory(ch) == UnicodeCategory.NonSpacingMark)
            {
                continue;
            }
            sb.Append(FoldTurkishChar(ch));
        }
        return sb.ToString();
    }

    /// <summary>Opens the switcher, enumerates windows, and selects the 2nd card when >= 2 windows exist.</summary>
    public void Open(
        IVisualSwitcherDriver driver,
        nint excludeHwnd = 0,
        IVisualSwitcherHost? host = null)
    {
        LastActivated = false;
        Query = string.Empty;
        _allCards = driver.EnumerateWindows(excludeHwnd).ToList();
        _filteredCards = _allCards.ToList();
        SelectedIndex = _filteredCards.Count >= 2 ? 1 : (_filteredCards.Count == 1 ? 0 : -1);
        IsVisible = true;
        host?.RenderOverlay();
    }

    /// <summary>Updates the live-search filter using Turkish case and diacritic-insensitive token matching.</summary>
    public void SetQuery(string? query, IVisualSwitcherHost? host = null)
    {
        Query = query ?? string.Empty;
        var normQuery = NormalizeForSearch(Query);
        if (string.IsNullOrWhiteSpace(normQuery))
        {
            _filteredCards = _allCards.ToList();
            SelectedIndex = _filteredCards.Count >= 2 ? 1 : (_filteredCards.Count == 1 ? 0 : -1);
        }
        else
        {
            var tokens = normQuery.Split(' ', StringSplitOptions.RemoveEmptyEntries);
            _filteredCards = _allCards
                .Where(card => MatchesTokens(card, tokens))
                .ToList();
            SelectedIndex = _filteredCards.Count > 0 ? 0 : -1;
        }
        host?.RenderOverlay();
    }

    /// <summary>Moves selection inside the 2D card grid using arrows or Tab/Shift+Tab.</summary>
    public void MoveSelection(
        VisualSwitcherDirection direction,
        int columns = VisualSwitcherMetrics.Columns,
        IVisualSwitcherHost? host = null)
    {
        var count = _filteredCards.Count;
        if (count == 0)
        {
            SelectedIndex = -1;
            return;
        }

        var cols = Math.Max(1, columns);
        var current = Math.Clamp(SelectedIndex < 0 ? 0 : SelectedIndex, 0, count - 1);

        SelectedIndex = direction switch
        {
            VisualSwitcherDirection.Next => (current + 1) % count,
            VisualSwitcherDirection.Previous => (current - 1 + count) % count,
            VisualSwitcherDirection.Right => Math.Min(count - 1, current + 1),
            VisualSwitcherDirection.Left => Math.Max(0, current - 1),
            VisualSwitcherDirection.Down => current + cols < count
                ? current + cols
                : Math.Min(count - 1, current),
            VisualSwitcherDirection.Up => current - cols >= 0
                ? current - cols
                : current,
            _ => current,
        };
        host?.RenderOverlay();
    }

    /// <summary>Selects a 1..9 quick-jump card index if present in <see cref="FilteredCards"/>.</summary>
    public bool SelectQuickDigit(int oneBasedDigit, IVisualSwitcherHost? host = null)
    {
        if (oneBasedDigit < 1 || oneBasedDigit > 9)
        {
            return false;
        }
        var idx = oneBasedDigit - 1;
        if (idx >= _filteredCards.Count)
        {
            return false;
        }
        SelectedIndex = idx;
        host?.RenderOverlay();
        return true;
    }

    /// <summary>Activates the currently selected card and closes the overlay cleanly.</summary>
    public bool ActivateSelected(IVisualSwitcherDriver driver, IVisualSwitcherHost? host = null) =>
        ActivateAt(SelectedIndex, driver, host);

    /// <summary>Activates the card at <paramref name="index"/> and closes the overlay cleanly.</summary>
    public bool ActivateAt(int index, IVisualSwitcherDriver driver, IVisualSwitcherHost? host = null)
    {
        if (index < 0 || index >= _filteredCards.Count)
        {
            Close(driver, host);
            return false;
        }

        var target = _filteredCards[index];
        var ok = false;
        try
        {
            ok = driver.ActivateWindow(target);
        }
        catch
        {
            ok = false;
        }

        LastActivated = ok;
        Close(driver, host);
        return ok;
    }

    /// <summary>Closes the overlay and immediately clears all DWM thumbnail handles.</summary>
    public void Close(IVisualSwitcherDriver driver, IVisualSwitcherHost? host = null)
    {
        IsVisible = false;
        Query = string.Empty;
        try
        {
            driver.ClearThumbnails();
        }
        catch
        {
            // Ignore teardown errors on close.
        }
        host?.RenderOverlay();
    }

    /// <summary>Shuts down the switcher cleanly, releasing all thumbnail handles.</summary>
    public void Shutdown(IVisualSwitcherDriver driver)
    {
        IsVisible = false;
        Query = string.Empty;
        _allCards = [];
        _filteredCards = [];
        SelectedIndex = -1;
        try
        {
            driver.ClearThumbnails();
        }
        catch
        {
            // Ignore teardown errors on shutdown.
        }
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts only; zero titles or process names).</summary>
    public string FormatSummary() => IsVisible
        ? string.Format(CultureInfo.InvariantCulture, "Visual Switcher: {0} windows", _filteredCards.Count)
        : (LastActivated ? "Visual Switcher: Activated" : "Visual Switcher: Closed");

    /// <summary>Formats a strictly privacy-safe log line (counts/flags only; never titles, process names, or paths).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "visual_switcher shown={0} total={1} filtered={2} activated={3}",
        IsVisible,
        _allCards.Count,
        _filteredCards.Count,
        LastActivated);

    private static bool MatchesTokens(VisualWindowCard card, string[] tokens)
    {
        var haystack = string.Concat(
            NormalizeForSearch(card.Title),
            " ",
            NormalizeForSearch(card.ProcessName));
        for (var i = 0; i < tokens.Length; i++)
        {
            if (!haystack.Contains(tokens[i], StringComparison.Ordinal))
            {
                return false;
            }
        }
        return true;
    }

    private static char FoldTurkishChar(char ch) => ch switch
    {
        'İ' or 'I' or 'ı' or 'i' => 'i',
        'Ç' or 'ç' => 'c',
        'Ğ' or 'ğ' => 'g',
        'Ö' or 'ö' => 'o',
        'Ş' or 'ş' => 's',
        'Ü' or 'ü' => 'u',
        _ => char.ToLowerInvariant(ch),
    };
}
