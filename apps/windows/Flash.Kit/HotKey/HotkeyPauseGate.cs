namespace Flash.Kit.HotKey;

/// <summary>
/// Holds every global hotkey off while at least one reason asks for it. The shortcut recorder and the Game
/// Mode Guard each pause the hotkeys on their own schedule; a single flag would let the recorder finishing
/// register the hotkeys again in the middle of a game.
/// </summary>
/// <param name="pause">Unregisters the hotkeys; runs when the first reason arrives.</param>
/// <param name="resume">Registers them again; runs when the last reason goes.</param>
public sealed class HotkeyPauseGate(Action pause, Action resume)
{
    /// <summary>The reason the shortcut recorder holds while it listens.</summary>
    public const string Recorder = "recorder";

    /// <summary>The reason the Game Mode Guard holds while a fullscreen game is in front.</summary>
    public const string GameMode = "game-mode";

    private readonly HashSet<string> _reasons = new(StringComparer.Ordinal);

    /// <summary>Whether the hotkeys are held off now.</summary>
    public bool IsPaused => _reasons.Count > 0;

    /// <summary>Whether <paramref name="reason"/> is one of the reasons held now.</summary>
    public bool Holds(string reason) => _reasons.Contains(reason);

    /// <summary>Adds <paramref name="reason"/>; the hotkeys pause if it is the first one.</summary>
    public void Hold(string reason)
    {
        if (_reasons.Add(reason) && _reasons.Count == 1)
        {
            pause();
        }
    }

    /// <summary>Drops <paramref name="reason"/>; the hotkeys come back if it was the last one.</summary>
    public void Release(string reason)
    {
        if (_reasons.Remove(reason) && _reasons.Count == 0)
        {
            resume();
        }
    }

    /// <summary>Holds or releases <paramref name="reason"/>.</summary>
    public void Set(string reason, bool held)
    {
        if (held)
        {
            Hold(reason);
        }
        else
        {
            Release(reason);
        }
    }
}
