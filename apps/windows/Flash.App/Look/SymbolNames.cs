using Microsoft.UI.Xaml.Controls;

namespace Flash.App;

/// <summary>
/// The Symbol a name from Flash.Kit stands for (the settings tiles and the row symbols). A switch, not a
/// parse of the enum's names: the compiler then proves every member exists, and nothing depends on enum
/// metadata under NativeAOT.
/// </summary>
internal static class SymbolNames
{
    /// <summary>The Symbol for <paramref name="name"/>, or null for a name this map does not hold.</summary>
    public static Symbol? Of(string name) => name switch
    {
        "Setting" => Symbol.Setting,
        "Keyboard" => Symbol.Keyboard,
        "Link" => Symbol.Link,
        "Paste" => Symbol.Paste,
        "Font" => Symbol.Font,
        "Repair" => Symbol.Repair,
        "Folder" => Symbol.Folder,
        "Document" => Symbol.Document,
        "Calculator" => Symbol.Calculator,
        "Permissions" => Symbol.Permissions,
        "Clock" => Symbol.Clock,
        "Contact" => Symbol.Contact,
        "Delete" => Symbol.Delete,
        "Refresh" => Symbol.Refresh,
        "Stop" => Symbol.Stop,
        "LeaveChat" => Symbol.LeaveChat,
        "SlideShow" => Symbol.SlideShow,
        "Preview" => Symbol.Preview,
        "DisconnectDrive" => Symbol.DisconnectDrive,
        "Favorite" => Symbol.Favorite,
        "Cancel" => Symbol.Cancel,
        "Sync" => Symbol.Sync,
        "Go" => Symbol.Go,
        "Share" => Symbol.Share,
        "Volume" => Symbol.Volume,
        "Mute" => Symbol.Mute,
        "Play" => Symbol.Play,
        "Next" => Symbol.Next,
        "Previous" => Symbol.Previous,
        "AllApps" => Symbol.AllApps,
        "View" => Symbol.View,
        "Scan" => Symbol.Scan,
        "Emoji2" => Symbol.Emoji2,
        "Download" => Symbol.Download,
        "Globe" => Symbol.Globe,
        "Microphone" => Symbol.Microphone,
        "SwitchApps" => Symbol.SwitchApps,
        "Audio" => Symbol.Audio,
        "Edit" => Symbol.Edit,
        "Library" => Symbol.Library,
        "Shop" => Symbol.Shop,
        "Add" => Symbol.Add,
        "Bookmarks" => Symbol.Bookmarks,
        "Camera" => Symbol.Camera,
        "Calendar" => Symbol.Calendar,
        "List" => Symbol.List,
        "SelectAll" => Symbol.SelectAll,
        "Save" => Symbol.Save,
        "Target" => Symbol.Target,
        "Pause" => Symbol.Pause,
        "Accept" => Symbol.Accept,
        "Memo" => Symbol.Memo,
        "Comment" => Symbol.Comment,
        "Message" => Symbol.Message,
        "AlignLeft" => Symbol.AlignLeft,
        "Help" => Symbol.Help,
        "Find" => Symbol.Find,
        "ViewAll" => Symbol.ViewAll,
        "SaveLocal" => Symbol.SaveLocal,
        "SyncFolder" => Symbol.SyncFolder,
        "Import" => Symbol.Import,
        _ => null,
    };
}
