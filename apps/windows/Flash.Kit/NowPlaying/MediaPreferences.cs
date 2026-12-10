using Flash.Kit.Support;

namespace Flash.Kit.NowPlaying;

/// <summary>
/// The Media Controller's two switches, kept by the app like the Mac's own (they are app chrome, not core
/// settings): the lyrics pane and the notification-area player. Both start on, as on the Mac. Every change
/// is written at once and raises <see cref="Changed"/>; UI thread.
/// </summary>
public sealed class MediaPreferences(IKeyValueStore store)
{
    /// <summary>The store key of the lyrics switch.</summary>
    public const string ShowLyricsKey = "media.showLyrics";

    /// <summary>The store key of the notification-area switch.</summary>
    public const string TrayEnabledKey = "media.trayEnabled";

    private const string On = "on";
    private const string Off = "off";

    /// <summary>Raised after either switch changed.</summary>
    public event Action? Changed;

    /// <summary>Whether the lyrics pane shows beside the player, and lyrics are looked up.</summary>
    public bool ShowsLyrics
    {
        get => Read(ShowLyricsKey);
        set => Write(ShowLyricsKey, value);
    }

    /// <summary>Whether the playing track gets its own notification-area icon and flyout.</summary>
    public bool IsTrayEnabled
    {
        get => Read(TrayEnabledKey);
        set => Write(TrayEnabledKey, value);
    }

    // Anything but "off" reads as on: a missing or damaged value falls back to the default.
    private bool Read(string key) => store.Get(key) != Off;

    private void Write(string key, bool value)
    {
        if (Read(key) == value)
        {
            return;
        }
        store.Set(key, value ? On : Off);
        Changed?.Invoke();
    }
}
