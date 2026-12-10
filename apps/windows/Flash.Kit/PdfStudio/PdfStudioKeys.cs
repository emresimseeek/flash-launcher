namespace Flash.Kit.PdfStudio;

/// <summary>What the studio can do, from a key, the tools menu or a toolbar button.</summary>
public enum PdfStudioCommand
{
    /// <summary>Opens the selected recent PDF.</summary>
    OpenSelected,
    /// <summary>Picks a PDF to open.</summary>
    Browse,
    /// <summary>Picks PDFs to merge; with a document open, they are appended to it.</summary>
    Merge,
    /// <summary>Scans the recent PDFs again.</summary>
    RefreshRecents,
    /// <summary>Saves the document under a picked name.</summary>
    Save,
    /// <summary>Turns the current page 90° clockwise.</summary>
    RotateClockwise,
    /// <summary>Turns the current page 90° counter-clockwise.</summary>
    RotateCounterClockwise,
    /// <summary>Opens the split drawer to extract a page range.</summary>
    SplitRange,
    /// <summary>Opens the stamp drawer.</summary>
    Stamp,
    /// <summary>Opens the metadata drawer.</summary>
    Metadata,
    /// <summary>Inserts a copy of the current page after it.</summary>
    DuplicatePage,
    /// <summary>Moves the current page one place towards the start.</summary>
    MovePageUp,
    /// <summary>Moves the current page one place towards the end.</summary>
    MovePageDown,
    /// <summary>Removes the current page.</summary>
    DeletePage,
    /// <summary>Shows or hides the thumbnail rail.</summary>
    ToggleSidebar,
    /// <summary>Opens the go-to-page drawer.</summary>
    GoToPage,
    /// <summary>Copies the current page's text.</summary>
    CopyPageText,
    /// <summary>Copies the whole document's text.</summary>
    CopyAllText,
    /// <summary>Saves the current page as a PNG picture.</summary>
    ExportPng,
    /// <summary>Shows the original file in File Explorer.</summary>
    RevealOriginal,
    /// <summary>Opens the original file in the app Windows uses for PDFs.</summary>
    OpenInDefaultApp,
    /// <summary>Closes the document and goes back to the recents.</summary>
    CloseDocument,
    /// <summary>Shows the whole page.</summary>
    ZoomFit,
    /// <summary>One zoom step in.</summary>
    ZoomIn,
    /// <summary>One zoom step out.</summary>
    ZoomOut,
    /// <summary>Opens the tools menu.</summary>
    Tools,
    /// <summary>The previous page.</summary>
    PreviousPage,
    /// <summary>The next page.</summary>
    NextPage,
    /// <summary>The previous search match.</summary>
    PreviousMatch,
    /// <summary>The next search match.</summary>
    NextMatch,
    /// <summary>The recent above the selected one.</summary>
    RecentUp,
    /// <summary>The recent below the selected one.</summary>
    RecentDown,
    /// <summary>Esc: see <see cref="PdfStudioKeys.EscapeStep"/>.</summary>
    Escape,
}

/// <summary>What Esc does now, the first that applies in this order.</summary>
public enum PdfEscapeStep
{
    /// <summary>Closes the open drawer.</summary>
    CloseDrawer,
    /// <summary>Clears the search or filter text.</summary>
    ClearText,
    /// <summary>Closes the document and shows the recents.</summary>
    CloseDocument,
    /// <summary>Leaves the plugin's scope, as Esc does on any plugin.</summary>
    LeaveScope,
}

/// <summary>Where a key the studio has no command for goes.</summary>
public enum PdfKeyRoute
{
    /// <summary>The search field edits with it (typing, caret moves, clipboard keys).</summary>
    Field,
    /// <summary>Nobody: the launcher would act on the hidden tool rows with it.</summary>
    Swallow,
    /// <summary>The launcher, as on any plugin (Backspace on an empty field leaves the scope, Ctrl+, opens the settings).</summary>
    Launcher,
}

/// <summary>A key pressed while the studio is shown.</summary>
/// <param name="VirtualKey">The Windows virtual-key code.</param>
/// <param name="IsControlDown">Ctrl is held, and it is not AltGr typing a character.</param>
/// <param name="IsShiftDown">Shift is held.</param>
/// <param name="IsAltDown">Alt is held.</param>
/// <param name="FieldHasText">The search field holds text.</param>
/// <param name="HasDocument">A document is open.</param>
/// <param name="IsRepeat">The key is held down and this press is the keyboard's auto-repeat.</param>
public readonly record struct PdfStudioKey(int VirtualKey, bool IsControlDown, bool IsShiftDown, bool IsAltDown, bool FieldHasText, bool HasDocument, bool IsRepeat = false);

/// <summary>One entry of the tools menu.</summary>
/// <param name="Command">What it runs.</param>
/// <param name="Title">Its words.</param>
/// <param name="Shortcut">The key that runs it, such as <c>Ctrl+Shift+R</c>, or empty.</param>
/// <param name="IsEnabled">Whether it can run on this document.</param>
public sealed record PdfStudioMenuItem(PdfStudioCommand Command, string Title, string Shortcut, bool IsEnabled = true);

/// <summary>
/// The studio's keys: the Mac studio's Command shortcuts with Ctrl. Ctrl+Backspace deletes a word while the
/// field holds text, so it deletes the page only from an empty field, as row shortcuts do in the launcher.
/// </summary>
public static class PdfStudioKeys
{
    private const int Back = 0x08;
    private const int Tab = 0x09;
    private const int Comma = 0xBC;
    private const int End = 0x23;
    private const int Home = 0x24;
    private const int Insert = 0x2D;
    private const int Delete = 0x2E;
    private const int Enter = 0x0D;
    private const int Esc = 0x1B;
    private const int PageUp = 0x21;
    private const int PageDown = 0x22;
    private const int Left = 0x25;
    private const int Up = 0x26;
    private const int Right = 0x27;
    private const int Down = 0x28;
    private const int Digit0 = 0x30;
    private const int Numpad0 = 0x60;
    private const int Add = 0x6B;
    private const int Subtract = 0x6D;
    private const int OemPlus = 0xBB;
    private const int OemMinus = 0xBD;

    // The Ctrl keys a text field edits with: select all, the clipboard, undo and redo, and word moves and deletes.
    private static readonly HashSet<int> _fieldEditKeys = ['A', 'C', 'V', 'X', 'Z', 'Y', Left, Right, Home, End, Back, Delete, Insert];

    /// <summary>The command <paramref name="key"/> runs, or null when the key belongs to the field.</summary>
    public static PdfStudioCommand? Map(PdfStudioKey key)
    {
        if (key.IsAltDown)
        {
            return null;
        }
        var command = key.IsControlDown ? WithControl(key) : Plain(key);
        // A held key repeats. Moving through pages, matches, zoom steps and the recents may follow it; every other
        // step (an edit, a picker, a close, a confirm's second press) must take a press of its own.
        return key.IsRepeat && !IsRepeatable(command) ? null : command;
    }

    /// <summary>
    /// Where a key with no studio command goes. The tool rows under the studio are hidden, so Enter, Tab, the
    /// arrows and row shortcuts must not reach them; the field keeps its editing keys; and Backspace leaves the
    /// scope only while no document would be lost by it.
    /// </summary>
    public static PdfKeyRoute RouteUnmapped(PdfStudioKey key)
    {
        if (key.IsRepeat && (key.VirtualKey == Esc || (key.VirtualKey == Back && key.IsControlDown && key.HasDocument && !key.FieldHasText)))
        {
            return PdfKeyRoute.Swallow;
        }
        if (key.IsControlDown && key.VirtualKey == Comma)
        {
            return PdfKeyRoute.Launcher;
        }
        if (key.VirtualKey == Back && !key.FieldHasText && !key.IsControlDown)
        {
            return key.HasDocument ? PdfKeyRoute.Swallow : PdfKeyRoute.Launcher;
        }
        if (key.VirtualKey is Enter or Tab or Up or Down or PageUp or PageDown)
        {
            return PdfKeyRoute.Swallow;
        }
        if (key.IsControlDown && !_fieldEditKeys.Contains(key.VirtualKey))
        {
            return PdfKeyRoute.Swallow;
        }
        return PdfKeyRoute.Field;
    }

    /// <summary>What Esc does now.</summary>
    public static PdfEscapeStep EscapeStep(bool isDrawerOpen, bool fieldHasText, bool hasDocument) =>
        isDrawerOpen ? PdfEscapeStep.CloseDrawer
        : fieldHasText ? PdfEscapeStep.ClearText
        : hasDocument ? PdfEscapeStep.CloseDocument
        : PdfEscapeStep.LeaveScope;

    /// <summary>The tools menu, in the Mac studio's order; with <paramref name="canEdit"/> false the entries that run
    /// through the plugin are shown but disabled.</summary>
    public static IReadOnlyList<PdfStudioMenuItem> Menu(bool hasDocument, bool hasSelectedRecent, bool canEdit)
    {
        if (!hasDocument)
        {
            var home = new List<PdfStudioMenuItem>();
            if (hasSelectedRecent)
            {
                home.Add(Item(PdfStudioCommand.OpenSelected, "Open Selected PDF", "Enter"));
            }
            home.Add(Item(PdfStudioCommand.Browse, "Browse PDF…", "Ctrl+O"));
            home.Add(Item(PdfStudioCommand.Merge, "Merge Multiple PDFs…", "Ctrl+M"));
            home.Add(Item(PdfStudioCommand.RefreshRecents, "Refresh Recent PDFs", "Ctrl+R"));
            return home;
        }
        PdfStudioMenuItem[] items =
        [
            Item(PdfStudioCommand.Save, "Save As…", "Ctrl+S"),
            Item(PdfStudioCommand.RotateClockwise, "Rotate Page +90°", "Ctrl+R"),
            Item(PdfStudioCommand.RotateCounterClockwise, "Rotate Page -90°", "Ctrl+Shift+R"),
            Item(PdfStudioCommand.SplitRange, "Split / Extract Page Range…", "Ctrl+E"),
            Item(PdfStudioCommand.Stamp, "Add Watermark / Stamp…", "Ctrl+T"),
            Item(PdfStudioCommand.Metadata, "Edit PDF Metadata…", "Ctrl+I"),
            Item(PdfStudioCommand.Merge, "Append / Merge PDF…", "Ctrl+M"),
            Item(PdfStudioCommand.DuplicatePage, "Duplicate Current Page", "Ctrl+D"),
            Item(PdfStudioCommand.MovePageUp, "Move Page Up", "Ctrl+Shift+Up"),
            Item(PdfStudioCommand.MovePageDown, "Move Page Down", "Ctrl+Shift+Down"),
            Item(PdfStudioCommand.ToggleSidebar, "Toggle Thumbnail Sidebar", "Ctrl+B"),
            Item(PdfStudioCommand.GoToPage, "Go to Page…", "Ctrl+G"),
            Item(PdfStudioCommand.ZoomIn, "Zoom In", "Ctrl+="),
            Item(PdfStudioCommand.ZoomOut, "Zoom Out", "Ctrl+-"),
            Item(PdfStudioCommand.ZoomFit, "Fit Page", "Ctrl+0"),
            Item(PdfStudioCommand.CopyPageText, "Copy Current Page Text", "Ctrl+Shift+C"),
            Item(PdfStudioCommand.CopyAllText, "Copy All Document Text", ""),
            Item(PdfStudioCommand.ExportPng, "Export Current Page as PNG…", "Ctrl+Shift+E"),
            Item(PdfStudioCommand.RevealOriginal, "Show Original in File Explorer", ""),
            Item(PdfStudioCommand.OpenInDefaultApp, "Open in Default PDF App", ""),
            Item(PdfStudioCommand.Browse, "Open Another PDF…", "Ctrl+O"),
            Item(PdfStudioCommand.CloseDocument, "Close PDF (Back to Recents)", "Esc"),
            Item(PdfStudioCommand.DeletePage, "Delete Current Page", "Ctrl+Backspace"),
        ];
        // Appending a PDF is a plugin merge too, so it is off with the plugin's other edits.
        return [.. items.Select(item => canEdit || !(PdfStudioLimits.NeedsPlugin(item.Command) || item.Command == PdfStudioCommand.Merge)
            ? item
            : item with { IsEnabled = false })];
    }

    private static bool IsRepeatable(PdfStudioCommand? command) => command is PdfStudioCommand.PreviousPage
        or PdfStudioCommand.NextPage or PdfStudioCommand.PreviousMatch or PdfStudioCommand.NextMatch
        or PdfStudioCommand.ZoomIn or PdfStudioCommand.ZoomOut or PdfStudioCommand.RecentUp or PdfStudioCommand.RecentDown;

    private static PdfStudioMenuItem Item(PdfStudioCommand command, string title, string shortcut) => new(command, title, shortcut);

    private static PdfStudioCommand? WithControl(PdfStudioKey key)
    {
        var doc = key.HasDocument;
        return key.VirtualKey switch
        {
            'O' => PdfStudioCommand.Browse,
            'M' => PdfStudioCommand.Merge,
            'K' => PdfStudioCommand.Tools,
            'R' when !doc => PdfStudioCommand.RefreshRecents,
            'R' => key.IsShiftDown ? PdfStudioCommand.RotateCounterClockwise : PdfStudioCommand.RotateClockwise,
            'S' when doc => PdfStudioCommand.Save,
            'E' when doc => key.IsShiftDown ? PdfStudioCommand.ExportPng : PdfStudioCommand.SplitRange,
            'T' when doc => PdfStudioCommand.Stamp,
            'I' when doc => PdfStudioCommand.Metadata,
            'D' when doc => PdfStudioCommand.DuplicatePage,
            'B' when doc => PdfStudioCommand.ToggleSidebar,
            'G' when doc => PdfStudioCommand.GoToPage,
            'C' when doc && key.IsShiftDown => PdfStudioCommand.CopyPageText,
            Up when doc && key.IsShiftDown => PdfStudioCommand.MovePageUp,
            Down when doc && key.IsShiftDown => PdfStudioCommand.MovePageDown,
            Back when doc && !key.FieldHasText => PdfStudioCommand.DeletePage,
            Digit0 or Numpad0 when doc => PdfStudioCommand.ZoomFit,
            OemPlus or Add when doc => PdfStudioCommand.ZoomIn,
            OemMinus or Subtract when doc => PdfStudioCommand.ZoomOut,
            _ => null,
        };
    }

    private static PdfStudioCommand? Plain(PdfStudioKey key)
    {
        var doc = key.HasDocument;
        var searching = doc && key.FieldHasText;
        return key.VirtualKey switch
        {
            Esc => PdfStudioCommand.Escape,
            Enter when !doc => PdfStudioCommand.OpenSelected,
            Enter when searching => key.IsShiftDown ? PdfStudioCommand.PreviousMatch : PdfStudioCommand.NextMatch,
            Up when !doc => PdfStudioCommand.RecentUp,
            Down when !doc => PdfStudioCommand.RecentDown,
            Up => searching ? PdfStudioCommand.PreviousMatch : PdfStudioCommand.PreviousPage,
            Down => searching ? PdfStudioCommand.NextMatch : PdfStudioCommand.NextPage,
            Left when doc && !key.FieldHasText => PdfStudioCommand.PreviousPage,
            Right when doc && !key.FieldHasText => PdfStudioCommand.NextPage,
            PageUp when doc => PdfStudioCommand.PreviousPage,
            PageDown when doc => PdfStudioCommand.NextPage,
            _ => null,
        };
    }
}
