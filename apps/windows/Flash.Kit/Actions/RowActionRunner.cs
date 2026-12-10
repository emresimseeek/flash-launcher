using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.NowPlaying;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.Kit.Actions;

/// <summary>The launcher side the entries of a row's action list need; the app implements it.</summary>
public interface IRowActionHost
{
    /// <summary>Closes the actions panel, when it is open.</summary>
    void ClosePanel();

    /// <summary>Copies a row's title: the panel hides first, as for any copy.</summary>
    void CopyName(string title);

    /// <summary>Copies arbitrary text (path, link, id): the panel hides first, as for any copy.</summary>
    void CopyText(string text) => CopyName(text);

    /// <summary>Switches the panel to a named non-root scope.</summary>
    void ShowScope(SearchScope scope)
    {
    }

    /// <summary>Hides the panel and opens the settings window at an item.</summary>
    void OpenSettingsAt(SettingsTarget target);

    /// <summary>Drops the release-notes row; the app keeps that state.</summary>
    void DismissWhatsNew();

    /// <summary>The line a failed entry leaves; null clears it.</summary>
    void SetActionStatus(string? line);

    /// <summary>Runs a Now Playing track entry on the player <paramref name="token"/> stands for.</summary>
    void PerformTrack(MediaCommand command, string token)
    {
    }

    /// <summary>Hides the panel and brings forward the player <paramref name="token"/> stands for.</summary>
    void ShowTrackInApp(string token)
    {
    }

    /// <summary>Asks the user to confirm an action that declares a confirmation prompt; returns true to proceed.</summary>
    bool ConfirmAction(RowAction action) => true;

    /// <summary>
    /// Optional asynchronous confirmation hook for UI frameworks (e.g. WinUI ContentDialog).
    /// Returns true when the host took ownership of presenting the dialog and will call <paramref name="onConfirmed"/>.
    /// </summary>
    bool ConfirmActionAsync(RowAction action, Action onConfirmed) => false;
}

/// <summary>
/// Runs an entry of the selected row's action list (UI thread), from the actions panel or by its
/// shortcut in the launcher. An activation runs exactly as Enter or Ctrl+Enter on the row would; every
/// other kind calls the core with the row's item key, never an activation, so nothing counts as a use.
/// </summary>
public sealed class RowActionRunner(ICoreClient core, SearchSession session, IRowActionHost host)
{
    /// <summary>The prefix of a clip's item key.</summary>
    public const string ClipKeyPrefix = "clipboard:";

    /// <summary>Runs the entry of the row's list whose shortcut is <paramref name="pressed"/>; false when
    /// the list has none. Every Ctrl or Alt key reaches here (copy, select all, AltGr text), so the list the
    /// footer read decides; only a match reads it again, as a pin since then has turned Pin into Unpin
    /// under the same shortcut.</summary>
    public bool RunShortcut(Shortcut pressed)
    {
        if (!session.SelectedActions().Any(a => a.Shortcut == pressed))
        {
            return false;
        }
        var entry = session.SelectedActions(fresh: true).FirstOrDefault(a => a.Shortcut == pressed);
        if (entry is null)
        {
            return false;
        }
        Run(entry);
        return true;
    }

    /// <summary>Runs one entry on the selected row.</summary>
    public void Run(RowAction entry)
    {
        if (session.SelectedRef is not { } at || session.Block is not { } block)
        {
            return;
        }
        host.ClosePanel();
        if (entry.ConfirmTitle.Length > 0)
        {
            if (host.ConfirmActionAsync(entry, () => RunConfirmed(entry)))
            {
                return;
            }
            if (!host.ConfirmAction(entry))
            {
                return;
            }
        }
        RunConfirmed(entry);
    }

    /// <summary>Runs one entry after any confirmation prompt has already been approved.</summary>
    public void RunConfirmed(RowAction entry)
    {
        if (session.SelectedRef is not { } at || session.Block is not { } block)
        {
            return;
        }
        switch (entry.Kind)
        {
            case RowActionKind.Activate:
                if (entry.ActionIndex is { } actionIndex)
                {
                    session.ActivatePluginAction(actionIndex);
                }
                else
                {
                    session.Activate(entry.Pick);
                }
                return;
            case RowActionKind.CopyName:
                host.CopyName(block.Record((int)at.Row).Title);
                return;
            case RowActionKind.CopyPath or RowActionKind.CopyAppPath:
                host.CopyText(block.Record((int)at.Row).IconKey);
                return;
            case RowActionKind.ShowCalcHistory:
                host.ShowScope(SearchScope.Calculator);
                return;
            case RowActionKind.DismissWhatsNew:
                host.DismissWhatsNew();
                return;
            default:
                break;
        }
        string key;
        try
        {
            key = core.RowItemKey(at.QueryNo, at.BlockNo, at.Row);
        }
        catch (FlashException e)
        {
            AppLog.Info($"row entry not run kind={e.Kind}");
            return;
        }
        RunOnItem(entry, key, block);
    }

    // The entries that act on the row's item key.
    private void RunOnItem(RowAction entry, string key, IRowBlock block)
    {
        switch (entry.Kind)
        {
            case RowActionKind.Pin:
                Report(entry.Kind, () => core.SetPin(key));
                break;
            case RowActionKind.Unpin:
                Report(entry.Kind, () => core.RemovePin(key));
                break;
            case RowActionKind.HideSuggestion:
                Report(entry.Kind, () => core.HideSuggestion(key));
                break;
            case RowActionKind.MoveUp or RowActionKind.MoveDown:
                Move(key, entry.Kind == RowActionKind.MoveUp, block);
                break;
            case RowActionKind.AddAlias:
                host.OpenSettingsAt(new SettingsTarget(SettingsTarget.CommandsPage, key, SettingsFocus.Alias));
                break;
            case RowActionKind.SetHotkey:
                host.OpenSettingsAt(new SettingsTarget(SettingsTarget.CommandsPage, key, SettingsFocus.Hotkey));
                break;
            case RowActionKind.EditQuicklink:
                host.OpenSettingsAt(new SettingsTarget(SettingsTarget.QuicklinksPage, key, SettingsFocus.Quicklink));
                break;
            case RowActionKind.DeleteClip:
                if (ClipId(key) is { } id)
                {
                    Report(entry.Kind, () => core.DeleteClip(id));
                }
                break;
            case RowActionKind.PinClip or RowActionKind.UnpinClip:
                if (ClipId(key) is { } clipId)
                {
                    Report(entry.Kind, () => core.SetClipPinned(clipId, entry.Kind == RowActionKind.PinClip));
                }
                break;
            case RowActionKind.DisableItem:
                Report(entry.Kind, () => core.DisableItem(key));
                break;
            case RowActionKind.ResetRanking:
                Report(entry.Kind, () => core.ForgetRanking(key));
                break;
            case RowActionKind.DeleteCalcEntry:
                Report(entry.Kind, () => core.DeleteCalcHistoryEntry(key));
                break;
            case RowActionKind.CopyLink:
                Report(entry.Kind, () => host.CopyText(core.LinkFor(key)));
                break;
            case RowActionKind.CopyAppId:
                host.CopyText(key);
                break;
            case RowActionKind.NextTrack or RowActionKind.PreviousTrack:
                if (NowPlayingTracks.TokenFromItemKey(key) is { } token)
                {
                    host.PerformTrack(entry.Kind == RowActionKind.NextTrack ? MediaCommand.Next : MediaCommand.Previous, token);
                }
                break;
            case RowActionKind.ShowTrackInApp:
                if (NowPlayingTracks.TokenFromItemKey(key) is { } shown)
                {
                    host.ShowTrackInApp(shown);
                }
                break;
            default:
                if (CalendarOp(entry.Kind) is { } op)
                {
                    Report(entry.Kind, () => core.CalendarEventAction(key, op));
                }
                else
                {
                    AppLog.Info($"row entry kind={(uint)entry.Kind} not run");
                }
                break;
        }
    }

    // The core's write op for each calendar entry, or null for any other entry; an edit, or a delete that cancels a meeting, comes back
    // as a form page for the panel.
    private static string? CalendarOp(RowActionKind kind) => kind switch
    {
        RowActionKind.CalendarEditEvent => "edit",
        RowActionKind.CalendarEditAll => "edit-all",
        RowActionKind.CalendarDeleteEvent => "delete",
        RowActionKind.CalendarDeleteAll => "delete-all",
        RowActionKind.CalendarRespondAccept => "accept",
        RowActionKind.CalendarRespondTentative => "tentative",
        RowActionKind.CalendarRespondDecline => "decline",
        _ => null,
    };

    /// <summary>The clip id inside a clip row's item key, or null for any other key.</summary>
    public static string? ClipId(string itemKey) =>
        itemKey.StartsWith(ClipKeyPrefix, StringComparison.Ordinal) && itemKey.Length > ClipKeyPrefix.Length ? itemKey[ClipKeyPrefix.Length..] : null;

    // A pin moves past the nearest neighbour the empty window shows: pins of missing items are stepped
    // over, and at an edge nothing changes. The position is the index in the list without the moved key:
    // above, the neighbour's own index; below, the neighbour sits one lower once the key is out, so one
    // past it is its old index again.
    private void Move(string key, bool up, IRowBlock block)
    {
        if (session.Sections is not { } sections)
        {
            return;
        }
        IReadOnlyList<string> pins;
        var shown = new HashSet<string>(StringComparer.Ordinal);
        try
        {
            pins = core.Pins();
            for (var row = sections.FlashRows; row < sections.FlashRows + sections.Pinned; row++)
            {
                shown.Add(core.RowItemKey(block.QueryNo, block.BlockNo, (uint)row));
            }
        }
        catch (FlashException e)
        {
            AppLog.Info($"pin move not read kind={e.Kind}");
            return;
        }
        var index = pins.ToList().IndexOf(key);
        if (index < 0)
        {
            return;
        }
        var neighbours = up ? Enumerable.Range(0, index).Reverse() : Enumerable.Range(index + 1, pins.Count - index - 1);
        foreach (var neighbour in neighbours)
        {
            if (shown.Contains(pins[neighbour]))
            {
                Report(up ? RowActionKind.MoveUp : RowActionKind.MoveDown, () => core.SetPin(key, (uint)neighbour));
                return;
            }
        }
    }

    private void Report(RowActionKind kind, Action call)
    {
        try
        {
            call();
            host.SetActionStatus(null);
        }
        catch (FlashException e)
        {
            // The core refuses a pin past its cap with an invalid argument; its own words name no fix.
            host.SetActionStatus(kind == RowActionKind.Pin && e.Kind == FlashErrorKind.InvalidArgument ? SettingErrors.PinCapText : SettingErrors.Text(e));
        }
    }
}
