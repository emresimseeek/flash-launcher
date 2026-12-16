using Flash.Core;

namespace Flash.Kit.Actions;

/// <summary>Semantic leading glyph for one item in the Ctrl+K Action Panel.</summary>
public enum ActionIcon
{
    /// <summary>Default run / activate glyph.</summary>
    Go,
    /// <summary>Copy text, path, name, or URL.</summary>
    CopyText,
    /// <summary>Paste into the frontmost application.</summary>
    PasteText,
    /// <summary>Pin item to top or home.</summary>
    PinItem,
    /// <summary>Unpin item.</summary>
    UnpinItem,
    /// <summary>Delete or move to Recycle Bin.</summary>
    Remove,
    /// <summary>Dismiss, hide, disable, or close.</summary>
    Dismiss,
    /// <summary>Reveal in File Explorer or open folder.</summary>
    Folder,
    /// <summary>Release notes or document.</summary>
    Document,
    /// <summary>Link or quicklink.</summary>
    Link,
    /// <summary>Edit, rename, or alias.</summary>
    Edit,
    /// <summary>Keyboard shortcut / hotkey.</summary>
    Keyboard,
    /// <summary>Quick look, preview, or info.</summary>
    Preview,
    /// <summary>Configure or open settings.</summary>
    Settings,
    /// <summary>Open in browser or web.</summary>
    Globe,
    /// <summary>Share sheet.</summary>
    Share,
    /// <summary>Save snippet or item.</summary>
    Save,
    /// <summary>History or timer.</summary>
    Clock,
    /// <summary>QR code.</summary>
    Scan,
    /// <summary>Reload, restart, or reset.</summary>
    Refresh,
    /// <summary>Navigate back.</summary>
    Back,
    /// <summary>Navigate forward.</summary>
    Forward,
    /// <summary>Move up.</summary>
    Up,
    /// <summary>Move down.</summary>
    Down,
    /// <summary>Play or run.</summary>
    Play,
    /// <summary>Next track.</summary>
    Next,
    /// <summary>Previous track.</summary>
    Previous,
    /// <summary>Favorite / star.</summary>
    Favorite,
    /// <summary>Reading list / bookmarks.</summary>
    Bookmarks,
    /// <summary>Accept / check.</summary>
    Accept,
    /// <summary>Tentative / help.</summary>
    Help,
    /// <summary>Install / download.</summary>
    Download,
    /// <summary>Search / find.</summary>
    Find,
    /// <summary>Run as administrator / security.</summary>
    Permissions,
    /// <summary>Open with / external app.</summary>
    OpenWith,
    /// <summary>Add / create.</summary>
    Add,
}

/// <summary>Maps any <see cref="PanelAction"/> to a semantic <see cref="ActionIcon"/>.</summary>
public static class ActionGlyphs
{
    /// <summary>Chooses a crisp leading icon from V3 icon metadata, action kind, and title cues.</summary>
    public static ActionIcon For(PanelAction item)
    {
        ArgumentNullException.ThrowIfNull(item);
        if (FromSemanticName(item.Icon) is { } named)
        {
            return named;
        }
        return item.Kind switch
        {
            RowActionKind.Pin or RowActionKind.PinClip => ActionIcon.PinItem,
            RowActionKind.Unpin or RowActionKind.UnpinClip => ActionIcon.UnpinItem,
            RowActionKind.CopyName or RowActionKind.CopyPath or RowActionKind.CopyAppPath
                or RowActionKind.CopyAppId or RowActionKind.CopyQrText or RowActionKind.CopyUrl
                or RowActionKind.Duplicate => ActionIcon.CopyText,
            RowActionKind.CopyLink or RowActionKind.SaveAsQuicklink => ActionIcon.Link,
            RowActionKind.DeleteClip or RowActionKind.MoveToTrash or RowActionKind.UninstallApp
                or RowActionKind.DeleteCalcEntry or RowActionKind.DeleteRecentClips
                or RowActionKind.DeleteWebPage or RowActionKind.CalendarDeleteEvent
                or RowActionKind.CalendarDeleteAll => ActionIcon.Remove,
            RowActionKind.DismissWhatsNew or RowActionKind.HideSuggestion or RowActionKind.DisableItem
                or RowActionKind.CloseWindow or RowActionKind.QuitApp or RowActionKind.ForceQuitApp
                or RowActionKind.StopProgram or RowActionKind.HideApp or RowActionKind.MinimizeWindow
                or RowActionKind.ExcludeFromIndex or RowActionKind.CalendarRespondDecline => ActionIcon.Dismiss,
            RowActionKind.AddAlias or RowActionKind.EditQuicklink or RowActionKind.RenameClip
                or RowActionKind.EditClip or RowActionKind.CalendarEditEvent
                or RowActionKind.CalendarEditAll => ActionIcon.Edit,
            RowActionKind.SetHotkey => ActionIcon.Keyboard,
            RowActionKind.QuickLook or RowActionKind.ShowInfo => ActionIcon.Preview,
            RowActionKind.ConfigurePlugin or RowActionKind.ToggleMenuBar => ActionIcon.Settings,
            RowActionKind.OpenInBrowser => ActionIcon.Globe,
            RowActionKind.OpenWith or RowActionKind.ShowPackageContents or RowActionKind.ShowTrackInApp
                or RowActionKind.MaximizeWindow or RowActionKind.FullScreenWindow => ActionIcon.OpenWith,
            RowActionKind.RunAsAdmin => ActionIcon.Permissions,
            RowActionKind.Share => ActionIcon.Share,
            RowActionKind.SaveAsSnippet => ActionIcon.Save,
            RowActionKind.ShowCalcHistory => ActionIcon.Clock,
            RowActionKind.ShowQrCode => ActionIcon.Scan,
            RowActionKind.PasteAs => ActionIcon.PasteText,
            RowActionKind.MoveUp => ActionIcon.Up,
            RowActionKind.MoveDown => ActionIcon.Down,
            RowActionKind.RestartApp or RowActionKind.WebReload or RowActionKind.ResetRanking => ActionIcon.Refresh,
            RowActionKind.WebBack => ActionIcon.Back,
            RowActionKind.WebForward => ActionIcon.Forward,
            RowActionKind.NextTrack => ActionIcon.Next,
            RowActionKind.PreviousTrack => ActionIcon.Previous,
            RowActionKind.FavoriteTrack => ActionIcon.Favorite,
            RowActionKind.AddToReadingList => ActionIcon.Bookmarks,
            RowActionKind.CalendarRespondAccept => ActionIcon.Accept,
            RowActionKind.CalendarRespondTentative => ActionIcon.Help,
            RowActionKind.OpenInTerminal => ActionIcon.Go,
            RowActionKind.Activate => FromTitle(item.Title),
            _ => ActionIcon.Go,
        };
    }

    private static ActionIcon? FromSemanticName(string icon)
    {
        if (icon.Length == 0)
        {
            return null;
        }
        var key = icon.Trim().ToLowerInvariant();
        if (key.Contains("copy", StringComparison.Ordinal))
        {
            return ActionIcon.CopyText;
        }
        if (key.Contains("paste", StringComparison.Ordinal))
        {
            return ActionIcon.PasteText;
        }
        if (key.Contains("trash", StringComparison.Ordinal) || key.Contains("delete", StringComparison.Ordinal))
        {
            return ActionIcon.Remove;
        }
        if (key.Contains("pin", StringComparison.Ordinal))
        {
            return ActionIcon.PinItem;
        }
        if (key.Contains("folder", StringComparison.Ordinal))
        {
            return ActionIcon.Folder;
        }
        if (key.Contains("link", StringComparison.Ordinal))
        {
            return ActionIcon.Link;
        }
        if (key.Contains("edit", StringComparison.Ordinal) || key.Contains("pencil", StringComparison.Ordinal))
        {
            return ActionIcon.Edit;
        }
        if (key.Contains("gear", StringComparison.Ordinal) || key.Contains("setting", StringComparison.Ordinal))
        {
            return ActionIcon.Settings;
        }
        if (key.Contains("globe", StringComparison.Ordinal) || key.Contains("browser", StringComparison.Ordinal))
        {
            return ActionIcon.Globe;
        }
        if (key.Contains("eye", StringComparison.Ordinal) || key.Contains("preview", StringComparison.Ordinal))
        {
            return ActionIcon.Preview;
        }
        if (key.Contains("share", StringComparison.Ordinal))
        {
            return ActionIcon.Share;
        }
        if (key.Contains("refresh", StringComparison.Ordinal) || key.Contains("reload", StringComparison.Ordinal))
        {
            return ActionIcon.Refresh;
        }
        if (key.Contains("star", StringComparison.Ordinal) || key.Contains("heart", StringComparison.Ordinal))
        {
            return ActionIcon.Favorite;
        }
        if (key.Contains("plus", StringComparison.Ordinal) || key.Contains("add", StringComparison.Ordinal))
        {
            return ActionIcon.Add;
        }
        if (key.Contains("download", StringComparison.Ordinal))
        {
            return ActionIcon.Download;
        }
        if (key.Contains("search", StringComparison.Ordinal) || key.Contains("magnifying", StringComparison.Ordinal))
        {
            return ActionIcon.Find;
        }
        return null;
    }

    private static ActionIcon FromTitle(string title)
    {
        var lower = title.ToLowerInvariant();
        if (lower.Contains("copy", StringComparison.Ordinal))
        {
            return ActionIcon.CopyText;
        }
        if (lower.Contains("paste", StringComparison.Ordinal))
        {
            return ActionIcon.PasteText;
        }
        if (lower.Contains("explorer", StringComparison.Ordinal) || lower.Contains("reveal", StringComparison.Ordinal) || lower.Contains("folder", StringComparison.Ordinal))
        {
            return ActionIcon.Folder;
        }
        if (lower.Contains("release", StringComparison.Ordinal) || lower.Contains("notes", StringComparison.Ordinal))
        {
            return ActionIcon.Document;
        }
        if (lower.Contains("browser", StringComparison.Ordinal) || lower.Contains("url", StringComparison.Ordinal) || lower.Contains("web", StringComparison.Ordinal))
        {
            return ActionIcon.Globe;
        }
        if (lower.Contains("link", StringComparison.Ordinal))
        {
            return ActionIcon.Link;
        }
        if (lower.Contains("install", StringComparison.Ordinal) || lower.Contains("download", StringComparison.Ordinal))
        {
            return ActionIcon.Download;
        }
        if (lower.Contains("search", StringComparison.Ordinal) || lower.Contains("find", StringComparison.Ordinal))
        {
            return ActionIcon.Find;
        }
        if (lower.Contains("delete", StringComparison.Ordinal) || lower.Contains("remove", StringComparison.Ordinal) || lower.Contains("clear", StringComparison.Ordinal))
        {
            return ActionIcon.Remove;
        }
        if (lower.Contains("dismiss", StringComparison.Ordinal) || lower.Contains("close", StringComparison.Ordinal))
        {
            return ActionIcon.Dismiss;
        }
        if (lower.Contains("setting", StringComparison.Ordinal) || lower.Contains("configure", StringComparison.Ordinal))
        {
            return ActionIcon.Settings;
        }
        if (lower.Contains("edit", StringComparison.Ordinal) || lower.Contains("rename", StringComparison.Ordinal))
        {
            return ActionIcon.Edit;
        }
        if (lower.Contains("pin", StringComparison.Ordinal))
        {
            return ActionIcon.PinItem;
        }
        if (lower.Contains("share", StringComparison.Ordinal))
        {
            return ActionIcon.Share;
        }
        if (lower.Contains("play", StringComparison.Ordinal))
        {
            return ActionIcon.Play;
        }
        if (lower.Contains("open", StringComparison.Ordinal))
        {
            return ActionIcon.OpenWith;
        }
        return ActionIcon.Go;
    }
}
