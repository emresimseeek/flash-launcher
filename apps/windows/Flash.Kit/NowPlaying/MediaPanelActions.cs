using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.Kit.NowPlaying;

/// <summary>What the Media Controller's actions panel titles follow.</summary>
/// <param name="IsPlaying">Whether the shown track plays, so the first entry pauses.</param>
/// <param name="ShowsLyrics">Whether the lyrics pane shows, so its entry hides it.</param>
/// <param name="IsTrayEnabled">Whether the notification-area player is on, so its entry hides it.</param>
public readonly record struct MediaPanelState(bool IsPlaying, bool ShowsLyrics, bool IsTrayEnabled);

/// <summary>
/// The actions panel while the Media Controller shows: the Mac's own list for the controller, in its order,
/// in place of the track row's entries. Each entry names a key the controller already answers with the panel
/// closed; the tray player stands for the Mac's menu bar widget.
/// </summary>
public static class MediaPanelActions
{
    /// <summary>The play entry's title while the track is paused.</summary>
    public const string PlayTitle = "Play";

    /// <summary>The play entry's title while the track plays.</summary>
    public const string PauseTitle = "Pause";

    /// <summary>The next entry's title.</summary>
    public const string NextTitle = "Next Track";

    /// <summary>The previous entry's title.</summary>
    public const string PreviousTitle = "Previous Track";

    /// <summary>The lyrics entry's title while the pane is hidden.</summary>
    public const string ShowLyricsTitle = "Show Synced Lyrics";

    /// <summary>The lyrics entry's title while the pane shows.</summary>
    public const string HideLyricsTitle = "Hide Synced Lyrics";

    /// <summary>The mute entry's title.</summary>
    public const string ToggleMuteTitle = "Toggle Mute";

    /// <summary>The player entry's title.</summary>
    public const string OpenPlayerTitle = "Open Player App";

    /// <summary>The tray player entry's title while it is off.</summary>
    public const string ShowTrayTitle = "Show Tray Player";

    /// <summary>The tray player entry's title while it is on.</summary>
    public const string HideTrayTitle = "Hide Tray Player";

    /// <summary>The refresh entry's title.</summary>
    public const string RefreshTitle = "Refresh Now Playing";

    // The named keys' numbers, as the core numbers its shortcut keys.
    private const uint LeftKey = 5;
    private const uint RightKey = 6;

    // A marker on each entry's icon, so these entries never collide with the core's or another overlay's;
    // the titles change with the state, the markers never do.
    private static readonly (string Sentinel, MediaKeyIntent Intent, Shortcut Key)[] _entries =
    [
        ("flash.media_play", MediaKeyIntent.TogglePlay, new Shortcut(RowActionText.EnterKey, Primary: false, Shift: false, Alt: false)),
        ("flash.media_next", MediaKeyIntent.Next, new Shortcut(RightKey, Primary: false, Shift: false, Alt: false)),
        ("flash.media_previous", MediaKeyIntent.Previous, new Shortcut(LeftKey, Primary: false, Shift: false, Alt: false)),
        ("flash.media_lyrics", MediaKeyIntent.ToggleLyrics, Control('L')),
        ("flash.media_mute", MediaKeyIntent.ToggleMute, Control('M')),
        ("flash.media_open_player", MediaKeyIntent.ShowInPlayer, Control('O')),
        ("flash.media_tray", MediaKeyIntent.ToggleTrayPlayer, Control('B')),
        ("flash.media_refresh", MediaKeyIntent.Refresh, Control('R')),
    ];

    /// <summary>The panel's list while the controller shows, its titles following <paramref name="state"/>.</summary>
    public static List<RowAction> For(MediaPanelState state)
    {
        string[] titles =
        [
            state.IsPlaying ? PauseTitle : PlayTitle,
            NextTitle,
            PreviousTitle,
            state.ShowsLyrics ? HideLyricsTitle : ShowLyricsTitle,
            ToggleMuteTitle,
            OpenPlayerTitle,
            state.IsTrayEnabled ? HideTrayTitle : ShowTrayTitle,
            RefreshTitle,
        ];
        var list = new List<RowAction>(_entries.Length);
        for (var i = 0; i < _entries.Length; i++)
        {
            list.Add(new RowAction(
                Kind: RowActionKind.Activate,
                Pick: Pick.Action8,
                Shortcut: _entries[i].Key,
                Title: titles[i],
                Footer: titles[i],
                NamesFrontApp: false,
                Icon: _entries[i].Sentinel));
        }
        return list;
    }

    /// <summary>What <paramref name="action"/> asks the controller to do; none for any other entry.</summary>
    public static MediaKeyIntent IntentOf(RowAction action)
    {
        ArgumentNullException.ThrowIfNull(action);
        foreach (var entry in _entries)
        {
            if (action.Icon == entry.Sentinel && action.Kind == RowActionKind.Activate)
            {
                return entry.Intent;
            }
        }
        return MediaKeyIntent.None;
    }

    /// <summary>What <paramref name="shortcut"/> asks the controller to do while the panel is open. Only the
    /// Ctrl entries answer there: Enter and the arrows belong to the panel's own list.</summary>
    public static MediaKeyIntent PanelIntentOf(Shortcut shortcut)
    {
        foreach (var entry in _entries)
        {
            if (entry.Key.Primary && entry.Key == shortcut)
            {
                return entry.Intent;
            }
        }
        return MediaKeyIntent.None;
    }

    private static Shortcut Control(char key) => new(key, Primary: true, Shift: false, Alt: false);
}
