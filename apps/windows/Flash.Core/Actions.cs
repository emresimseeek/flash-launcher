using System.Runtime.InteropServices;
using System.Text;
using Flash.Core.Native;

namespace Flash.Core;

/// <summary>What one entry of a row's action list does; same numbers as the native <c>FlashRowActionKind</c>.</summary>
public enum RowActionKind : uint
{
    /// <summary>Activates the row with the entry's pick; the app performs the action that comes back.</summary>
    Activate = 1,
    /// <summary>Pins the row's item at the end of the pin list.</summary>
    Pin = 2,
    /// <summary>Unpins the row's item.</summary>
    Unpin = 3,
    /// <summary>Never suggests the row's item again.</summary>
    HideSuggestion = 4,
    /// <summary>Moves the pin past the nearest shown pin above.</summary>
    MoveUp = 5,
    /// <summary>Moves the pin past the nearest shown pin below.</summary>
    MoveDown = 6,
    /// <summary>Opens the item's entry on the settings page for aliases and hotkeys.</summary>
    AddAlias = 7,
    /// <summary>Opens the same page at the hotkey recorder.</summary>
    SetHotkey = 8,
    /// <summary>Opens the quicklink on the quicklinks settings page.</summary>
    EditQuicklink = 9,
    /// <summary>Copies the row's title.</summary>
    CopyName = 10,
    /// <summary>Deletes the clip; never an activation.</summary>
    DeleteClip = 11,
    /// <summary>Drops the release-notes row; the app keeps that state.</summary>
    DismissWhatsNew = 12,
    /// <summary>Shows a preview of the row's file; nothing reaches the core.</summary>
    QuickLook = 13,
    /// <summary>Copies the row's icon key, its absolute path.</summary>
    CopyPath = 14,
    /// <summary>Asks every running instance of the row's app to quit normally.</summary>
    QuitApp = 15,
    /// <summary>Ends every running instance of the row's app at once.</summary>
    ForceQuitApp = 16,
    /// <summary>Hides every running instance of the row's app.</summary>
    HideApp = 17,
    /// <summary>Asks every running instance to quit and opens the app again.</summary>
    RestartApp = 18,
    /// <summary>Copies the app's file path.</summary>
    CopyAppPath = 19,
    /// <summary>Copies the app's identifier.</summary>
    CopyAppId = 20,
    /// <summary>Opens the bundle's Contents folder (macOS).</summary>
    ShowPackageContents = 21,
    /// <summary>Opens the app elevated (Windows).</summary>
    RunAsAdmin = 22,
    /// <summary>Uninstalls the app or moves its bundle to Trash.</summary>
    UninstallApp = 23,
    /// <summary>Opens the item with a chosen application.</summary>
    OpenWith = 24,
    /// <summary>Moves the item to the Trash / Recycle Bin.</summary>
    MoveToTrash = 25,
    /// <summary>Opens a terminal window at the folder.</summary>
    OpenInTerminal = 26,
    /// <summary>Duplicates the item beside itself.</summary>
    Duplicate = 27,
    /// <summary>Shows the system share picker for the item.</summary>
    Share = 28,
    /// <summary>Adds the item's path to [files] exclude.</summary>
    ExcludeFromIndex = 29,
    /// <summary>Pins the clip to the top of clipboard history.</summary>
    PinClip = 30,
    /// <summary>Unpins the clip.</summary>
    UnpinClip = 31,
    /// <summary>Stops a running program for the row's item key.</summary>
    StopProgram = 32,
    /// <summary>Disables the row's item so root search and home omit it.</summary>
    DisableItem = 33,
    /// <summary>Resets the learned ranking of the row's item.</summary>
    ResetRanking = 34,
    /// <summary>Minimizes the row's open window.</summary>
    MinimizeWindow = 35,
    /// <summary>Presses the row's open window's full-screen button (macOS).</summary>
    FullScreenWindow = 36,
    /// <summary>Maximizes the row's open window (Windows).</summary>
    MaximizeWindow = 37,
    /// <summary>Asks the row's open window to close.</summary>
    CloseWindow = 38,
    /// <summary>Copies a <c>flash://</c> link for the row's item.</summary>
    CopyLink = 39,
    /// <summary>Deletes the calculator history entry named by the row's item key.</summary>
    DeleteCalcEntry = 40,
    /// <summary>Opens the Calculator History scope with an empty search field.</summary>
    ShowCalcHistory = 41,
    /// <summary>Opens the Quicklink editor pre-filled with the file or folder's path and name.</summary>
    SaveAsQuicklink = 42,
    /// <summary>Opens the inline rename field for the selected clipboard entry.</summary>
    RenameClip = 43,
    /// <summary>Opens the editable text view for the selected text clip.</summary>
    EditClip = 44,
    /// <summary>Opens the Snippet editor pre-filled with the selected text clip.</summary>
    SaveAsSnippet = 45,
    /// <summary>Opens the Delete Entries sub-list of recent time windows.</summary>
    DeleteRecentClips = 46,
    /// <summary>Decodes QR codes in the selected image clip and copies the payload text.</summary>
    CopyQrText = 47,
    /// <summary>Opens the Paste as sub-list using the following IsInSublist entries.</summary>
    PasteAs = 48,
    /// <summary>Shows the selected text clip's content as a QR code.</summary>
    ShowQrCode = 49,
    /// <summary>Opens Settings directly to the plugin's settings page.</summary>
    ConfigurePlugin = 50,
    /// <summary>macOS: Finder's info window for the item; Windows: item Properties.</summary>
    ShowInfo = 51,
    /// <summary>Toggles the plugin's menu-bar / tray item on or off.</summary>
    ToggleMenuBar = 52,
    /// <summary>Adds the browser tab page, with its title, to the browser's Reading List.</summary>
    AddToReadingList = 53,
    /// <summary>Skips that player to the next track.</summary>
    NextTrack = 54,
    /// <summary>Returns that player to the previous track.</summary>
    PreviousTrack = 55,
    /// <summary>Marks the track as a favorite, or removes it from favorites when favorited.</summary>
    FavoriteTrack = 56,
    /// <summary>Brings the player forward, revealing the track when supported.</summary>
    ShowTrackInApp = 57,
    /// <summary>Copies the row's icon key URL, or the open web panel's current address, as plain text.</summary>
    CopyUrl = 58,
    /// <summary>Navigates the web panel back one history entry.</summary>
    WebBack = 59,
    /// <summary>Navigates the web panel forward one history entry.</summary>
    WebForward = 60,
    /// <summary>Reloads the web panel's current page.</summary>
    WebReload = 61,
    /// <summary>Opens the web panel's current page (or a web history row's URL) in the system's default browser.</summary>
    OpenInBrowser = 62,
    /// <summary>Removes the selected web history entry through <see cref="Core.WebHistoryDelete"/>.</summary>
    DeleteWebPage = 63,
    /// <summary>Opens the native Edit Event / Edit This Event form for a calendar event row.</summary>
    CalendarEditEvent = 64,
    /// <summary>Opens the native Edit All Events form for a recurring calendar event row.</summary>
    CalendarEditAll = 65,
    /// <summary>Deletes a calendar event or opens Cancel Meeting confirmation.</summary>
    CalendarDeleteEvent = 66,
    /// <summary>Deletes a recurring calendar series or opens Cancel All Meetings confirmation.</summary>
    CalendarDeleteAll = 67,
    /// <summary>Accepts a received calendar meeting invitation.</summary>
    CalendarRespondAccept = 68,
    /// <summary>Tentatively accepts ("Maybe") a received calendar meeting invitation.</summary>
    CalendarRespondTentative = 69,
    /// <summary>Declines a received calendar meeting invitation.</summary>
    CalendarRespondDecline = 70,
}

/// <summary>A key with its modifiers. <paramref name="Key"/> is the native <c>FlashShortcutKey</c> number
/// (Enter 1, Backspace 2, Up 3, Down 4) or 65-90 for the letters A-Z.</summary>
/// <param name="Key">The key's number.</param>
/// <param name="Primary">The platform's command key: Ctrl on Windows, Command on macOS.</param>
/// <param name="Shift">Shift.</param>
/// <param name="Alt">Alt on Windows, Option on macOS.</param>
/// <param name="Control">Control on macOS; never set on Windows.</param>
public readonly record struct Shortcut(uint Key, bool Primary, bool Shift, bool Alt, bool Control = false)
{
    /// <summary>The letter of a letter key, or null for a named key.</summary>
    public char? Letter => Key is >= 'A' and <= 'Z' ? (char)Key : null;
}

/// <summary>One entry of a row's action list, as the core lists it.</summary>
/// <param name="Kind">What it does.</param>
/// <param name="Pick">The pick an <see cref="RowActionKind.Activate"/> entry activates with; Primary for every
/// other kind.</param>
/// <param name="Shortcut">Its shortcut, or null.</param>
/// <param name="Title">The list's name for it.</param>
/// <param name="Footer">The footer's words for it; empty when the footer does not name it.</param>
/// <param name="NamesFrontApp">The app may put the front app's name into the title and the footer.</param>
/// <param name="Destructive">The entry removes data that cannot be brought back; drawn in the danger colour.</param>
/// <param name="TitleWithApp">With <paramref name="NamesFrontApp"/>: the title with <c>{app}</c> once where the
/// name goes; empty otherwise.</param>
/// <param name="FooterWithApp">The same for the footer; empty when the footer names nothing.</param>
/// <param name="WhileRunning">Show and answer this entry only while the row's app runs.</param>
/// <param name="IsTertiary">Whether the tertiary action key runs this entry.</param>
/// <param name="IsInSublist">Whether this entry belongs inside the preceding sub-list parent.</param>
/// <param name="ActionIndex">Optional 0-based plugin action index (supports up to 20 actions in V3 records).</param>
/// <param name="Section">Optional action menu section heading (V3 records).</param>
/// <param name="Icon">Optional semantic token icon name (V3 records).</param>
/// <param name="ConfirmTitle">Optional confirmation dialog heading (V3 records).</param>
/// <param name="ConfirmMessage">Optional confirmation dialog body (V3 records).</param>
/// <param name="ConfirmPrimary">Optional confirmation primary button label (V3 records).</param>
public sealed record RowAction(
    RowActionKind Kind,
    Pick Pick,
    Shortcut? Shortcut,
    string Title,
    string Footer,
    bool NamesFrontApp,
    bool Destructive = false,
    string TitleWithApp = "",
    string FooterWithApp = "",
    bool WhileRunning = false,
    bool IsTertiary = false,
    bool IsInSublist = false,
    uint? ActionIndex = null,
    string Section = "",
    string Icon = "",
    string ConfirmTitle = "",
    string ConfirmMessage = "",
    string ConfirmPrimary = "")
{
    /// <summary>Where a template names the front app.</summary>
    public const string FrontAppPlaceholder = "{app}";

    /// <summary>The title to show over <paramref name="frontApp"/>: the core's template with the name put in,
    /// or the plain title when there is no name or no template.</summary>
    public string TitleFor(string? frontApp) => Fill(TitleWithApp, Title, frontApp);

    /// <summary>The footer words to show over <paramref name="frontApp"/>, under the rule of
    /// <see cref="TitleFor"/>.</summary>
    public string FooterFor(string? frontApp) => Fill(FooterWithApp, Footer, frontApp);

    // The one placeholder is replaced once and verbatim, so a name that itself holds it is never expanded.
    private string Fill(string template, string plain, string? frontApp)
    {
        var at = template.IndexOf(FrontAppPlaceholder, StringComparison.Ordinal);
        if (!NamesFrontApp || frontApp is null || at < 0)
        {
            return plain;
        }
        return string.Concat(template.AsSpan(0, at), frontApp, template.AsSpan(at + FrontAppPlaceholder.Length));
    }
}

/// <summary>One shortcut the row-action lists use, with the combo text the hotkey store would keep for it.</summary>
/// <param name="Shortcut">The keys.</param>
/// <param name="Combo">The canonical combo ("ctrl+shift+KeyP" on Windows), byte-equal to a saved hotkey on the same
/// keys.</param>
public readonly record struct RowShortcut(Shortcut Shortcut, string Combo);

/// <summary>One built-in command as a list of commands shows it.</summary>
/// <param name="ItemKey"><c>commands:&lt;stable id&gt;</c>.</param>
/// <param name="Title">This OS's title for a list of commands.</param>
/// <param name="IconKey">The stable id, as on the command's result row.</param>
/// <param name="Accessory">The right-side hint; may be empty.</param>
public readonly record struct CommandEntry(string ItemKey, string Title, string IconKey, string Accessory);

/// <summary>One entry of the fallback list (<c>[fallbacks]</c>).</summary>
/// <param name="ItemKey"><c>commands:files.search</c>, <c>commands:clipboard.history</c> or <c>quicklinks:&lt;id&gt;</c>.</param>
/// <param name="Title">What its row shows.</param>
/// <param name="Kind">The <c>FlashRecordKind</c> number: <c>COMMAND</c> or <c>QUICKLINK</c>.</param>
/// <param name="Hidden">True when <c>[fallbacks] hidden</c> keeps it out of the rows.</param>
public readonly record struct FallbackEntry(string ItemKey, string Title, ushort Kind, bool Hidden);

/// <summary>What <see cref="Core.EditFallback"/> does to one fallback entry; same numbers as the native
/// <c>FlashFallbackEdit</c>.</summary>
public enum FallbackEdit : uint
{
    /// <summary>To a place in the shown list, counted without the entry itself.</summary>
    Move = 0,
    /// <summary>Out of <c>[fallbacks] order</c> and into <c>hidden</c>.</summary>
    Remove = 1,
    /// <summary>Out of <c>hidden</c>, back at its default place.</summary>
    Add = 2,
}

/// <summary>The lists the app reads instead of keeping its own tables: which commands exist and what a row
/// offers.</summary>
public sealed partial class Core
{
    /// <summary>Every built-in command in the core's table order. It changes no search state.</summary>
    public unsafe IReadOnlyList<CommandEntry> CommandList()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_command_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Commands,
            sizeof(FlashCommandRecord),
            static (record, bytes, textOffset) => new CommandEntry(
                ListBlock.Text(record, 0, bytes, textOffset),
                ListBlock.Text(record, 8, bytes, textOffset),
                ListBlock.Text(record, 16, bytes, textOffset),
                ListBlock.Text(record, 24, bytes, textOffset)));
    }

    /// <summary>Moves, removes or adds back the fallback entry <paramref name="itemKey"/>. A move puts a shown entry
    /// at <paramref name="position"/> in the shown list counted without itself (<see cref="uint.MaxValue"/>
    /// appends); <paramref name="position"/> is read only for a move. The core keeps <c>[fallbacks] order</c> the
    /// shortest list that shows the result and writes both lists in one edit. A key no entry has throws NotFound,
    /// as does a move of an entry that is not shown.</summary>
    public unsafe void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue)
    {
        ArgumentNullException.ThrowIfNull(itemKey);
        var bytes = Encoding.UTF8.GetBytes(itemKey);
        FlashError* error = null;
        FlashStatus status;
        fixed (byte* ptr = bytes)
        {
            using var lease = Acquire();
            status = NativeMethods.flash_fallback_edit(lease.Raw, ptr, (nuint)bytes.Length, (uint)edit, position, &error);
        }
        FlashException.Check(status, error);
    }

    /// <summary>Every eligible fallback entry once: the shown ones in shown order, then the hidden ones. It works
    /// whether or not the core makes fallback rows, and it holds every quicklink edit that has returned.</summary>
    public unsafe IReadOnlyList<FallbackEntry> FallbackList()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_fallback_list(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        return ListBlock.Read(
            block,
            FlashListKind.Fallbacks,
            sizeof(FlashFallbackRecord),
            static (record, bytes, textOffset) => new FallbackEntry(
                ListBlock.Text(record, 0, bytes, textOffset),
                ListBlock.Text(record, 8, bytes, textOffset),
                (ushort)MemoryMarshal.Read<uint>(record[16..]),
                (MemoryMarshal.Read<uint>(record[20..]) & NativeMethods.FLASH_FALLBACK_FLAG_HIDDEN) != 0));
    }

    /// <summary>The action list of <paramref name="row"/> of block <paramref name="blockNo"/> of
    /// <paramref name="queryNo"/>, in display order, resolved as <see cref="Activate"/> resolves it; it records
    /// nothing. Entries of a kind or pick this app does not know are left out, and a key it does not know gives
    /// no shortcut, so a newer core never breaks it.</summary>
    public unsafe IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row)
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_row_actions(lease.Raw, queryNo, blockNo, row, &block, &error);
        }
        FlashException.Check(status, error);
        var all = ListBlock.Read(block, FlashListKind.RowActions, sizeof(FlashRowActionRecord), Decode);
        return all.OfType<RowAction>().ToList();
    }

    /// <summary>Every shortcut the row-action lists use that carries a modifier, once each, sorted by combo: the
    /// hotkey recorders refuse these. The lists are fixed, so it works before any search and records nothing. A key
    /// this app does not know is left out.</summary>
    public unsafe IReadOnlyList<RowShortcut> RowActionShortcuts()
    {
        FlashListHeader* block = null;
        FlashError* error = null;
        FlashStatus status;
        using (var lease = Acquire())
        {
            status = NativeMethods.flash_row_action_shortcuts(lease.Raw, &block, &error);
        }
        FlashException.Check(status, error);
        var all = ListBlock.Read(
            block,
            FlashListKind.Shortcuts,
            sizeof(FlashShortcutRecord),
            static (record, bytes, textOffset) =>
            {
                var key = MemoryMarshal.Read<uint>(record);
                var modifiers = MemoryMarshal.Read<uint>(record[4..]);
                if (!KnownKey(key))
                {
                    return (RowShortcut?)null;
                }
                return new RowShortcut(ShortcutOf(key, modifiers), ListBlock.Text(record, 8, bytes, textOffset));
            });
        return all.OfType<RowShortcut>().ToList();
    }

    private static bool KnownKey(uint key) =>
        key is >= (uint)FlashShortcutKey.Enter and <= (uint)FlashShortcutKey.Space
            or >= 'A' and <= 'Z'
            or >= '0' and <= '9'
            or >= NativeMethods.FLASH_SHORTCUT_KEY_F1 and <= NativeMethods.FLASH_SHORTCUT_KEY_F1 + 11;

    private static Shortcut ShortcutOf(uint key, uint modifiers) => new(
        key,
        (modifiers & NativeMethods.FLASH_SHORTCUT_MOD_PRIMARY) != 0,
        (modifiers & NativeMethods.FLASH_SHORTCUT_MOD_SHIFT) != 0,
        (modifiers & NativeMethods.FLASH_SHORTCUT_MOD_ALT) != 0,
        (modifiers & NativeMethods.FLASH_SHORTCUT_MOD_CONTROL) != 0);

    private static unsafe RowAction? Decode(ReadOnlySpan<byte> record, ReadOnlySpan<byte> bytes, uint textOffset)
    {
        var kind = MemoryMarshal.Read<uint>(record);
        var pick = MemoryMarshal.Read<uint>(record[4..]);
        var key = MemoryMarshal.Read<uint>(record[8..]);
        var modifiers = MemoryMarshal.Read<uint>(record[12..]);
        var flags = MemoryMarshal.Read<uint>(record[16..]);
        if (!Enum.IsDefined((RowActionKind)kind))
        {
            return null;
        }
        var known = (RowActionKind)kind;
        if (known == RowActionKind.Activate && !Enum.IsDefined((Pick)pick))
        {
            return null;
        }
        Shortcut? shortcut = KnownKey(key) ? ShortcutOf(key, modifiers) : null;
        // An older core writes 36-byte records without the templates; V3 adds 96-byte rich metadata.
        var templates = record.Length >= sizeof(FlashRowActionRecordV2);
        var hasV3 = record.Length >= sizeof(FlashRowActionRecordV3);
        uint? actionIndex = null;
        if (hasV3)
        {
            var rawIndex = MemoryMarshal.Read<uint>(record[52..]);
            if (rawIndex != uint.MaxValue)
            {
                actionIndex = rawIndex;
            }
        }
        return new RowAction(
            known,
            known == RowActionKind.Activate ? (Pick)pick : Pick.Primary,
            shortcut,
            ListBlock.Text(record, 20, bytes, textOffset),
            ListBlock.Text(record, 28, bytes, textOffset),
            (flags & NativeMethods.FLASH_ROW_ACTION_FLAG_NAMES_FRONT_APP) != 0,
            (flags & NativeMethods.FLASH_ROW_ACTION_FLAG_DESTRUCTIVE) != 0,
            templates ? ListBlock.Text(record, 36, bytes, textOffset) : "",
            templates ? ListBlock.Text(record, 44, bytes, textOffset) : "",
            (flags & NativeMethods.FLASH_ROW_ACTION_FLAG_WHILE_RUNNING) != 0,
            (flags & NativeMethods.FLASH_ROW_ACTION_FLAG_TERTIARY) != 0,
            (flags & NativeMethods.FLASH_ROW_ACTION_FLAG_IN_SUBLIST) != 0,
            actionIndex,
            hasV3 ? ListBlock.Text(record, 56, bytes, textOffset) : "",
            hasV3 ? ListBlock.Text(record, 64, bytes, textOffset) : "",
            hasV3 ? ListBlock.Text(record, 72, bytes, textOffset) : "",
            hasV3 ? ListBlock.Text(record, 80, bytes, textOffset) : "",
            hasV3 ? ListBlock.Text(record, 88, bytes, textOffset) : "");
    }
}
