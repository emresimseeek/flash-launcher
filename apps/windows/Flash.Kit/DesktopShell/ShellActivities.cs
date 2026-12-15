using System.Globalization;
using Flash.Core;
using Flash.Kit.Display;
using Flash.Kit.NowPlaying;

namespace Flash.Kit.DesktopShell;

/// <summary>A live activity the island can show, in rising priority order: a higher one always wins.</summary>
public enum IslandActivity
{
    /// <summary>Nothing runs: the island rests as a compact pill or hides.</summary>
    None = 0,

    /// <summary>A track plays.</summary>
    Media = 1,

    /// <summary>A timer or a Pomodoro session counts.</summary>
    Timer = 2,

    /// <summary>Dictation listens or transcribes.</summary>
    Dictation = 3,
}

/// <summary>Where dictation is, as the island shows it.</summary>
public enum ShellDictationPhase
{
    /// <summary>No dictation runs.</summary>
    Idle,

    /// <summary>The microphone is open.</summary>
    Listening,

    /// <summary>The recording is being turned into text.</summary>
    Transcribing,
}

/// <summary>What kind of countdown runs, read from the timer's preset.</summary>
public enum ShellTimerMode
{
    /// <summary>A focus (work) session.</summary>
    Focus,

    /// <summary>A break.</summary>
    Break,

    /// <summary>A plain countdown.</summary>
    Timer,

    /// <summary>A stopwatch counting up.</summary>
    Stopwatch,
}

/// <summary>The floating timer as the shell surfaces see it.</summary>
/// <param name="IsActive">Whether a timer was started and has not finished or been reset.</param>
/// <param name="IsRunning">Whether it counts now (false while paused).</param>
/// <param name="ShownMs">The time it shows: what is left of a countdown, or what a stopwatch counted.</param>
/// <param name="Mode">The kind of timer.</param>
/// <param name="TotalMs">A countdown's whole length (0 for a stopwatch or when unknown), for the island's ring.</param>
public readonly record struct ShellTimer(bool IsActive, bool IsRunning, long ShownMs, ShellTimerMode Mode, long TotalMs = 0)
{
    /// <summary>No timer.</summary>
    public static ShellTimer None => default;

    /// <summary>The timer the floating timer model holds now.</summary>
    public static ShellTimer From(FloatingTimerModel model)
    {
        ArgumentNullException.ThrowIfNull(model);
        var active = model.State is FloatingTimerState.Running or FloatingTimerState.Paused;
        if (!active)
        {
            return None;
        }
        var shown = model.Mode == FloatingTimerMode.Stopwatch ? model.ElapsedMs : model.RemainingMs;
        var total = model.Mode == FloatingTimerMode.Stopwatch ? 0 : model.TargetMs;
        return new ShellTimer(true, model.State == FloatingTimerState.Running, shown, ModeOf(model.Mode, model.Label), total);
    }

    /// <summary>The kind of timer a preset label names: the work presets are Focus, a break is Break.</summary>
    public static ShellTimerMode ModeOf(FloatingTimerMode mode, string? label)
    {
        if (mode == FloatingTimerMode.Stopwatch)
        {
            return ShellTimerMode.Stopwatch;
        }
        var text = label ?? "";
        if (text.StartsWith("Break", StringComparison.OrdinalIgnoreCase))
        {
            return ShellTimerMode.Break;
        }
        return text.StartsWith("Focus", StringComparison.OrdinalIgnoreCase)
            || text.StartsWith("Deep", StringComparison.OrdinalIgnoreCase)
            || text.StartsWith("Sprint", StringComparison.OrdinalIgnoreCase)
            ? ShellTimerMode.Focus
            : ShellTimerMode.Timer;
    }

    /// <summary>The label of a timer kind.</summary>
    public static string ModeLabel(ShellTimerMode mode) => mode switch
    {
        ShellTimerMode.Focus => "Focus",
        ShellTimerMode.Break => "Break",
        ShellTimerMode.Stopwatch => "Stopwatch",
        _ => "Timer",
    };

    /// <summary>The clock as the island reads it: <c>MM:SS</c>, with hours in front past the hour.</summary>
    public static string Clock(long ms)
    {
        // A countdown shows a second as long as any part of it is left; a stopwatch shows whole seconds counted.
        var seconds = Math.Max(0L, ms) / 1_000L;
        var hours = seconds / 3_600L;
        var minutes = seconds / 60L % 60L;
        var rest = seconds % 60L;
        return hours > 0
            ? string.Create(CultureInfo.InvariantCulture, $"{hours}:{minutes:00}:{rest:00}")
            : string.Create(CultureInfo.InvariantCulture, $"{minutes:00}:{rest:00}");
    }

    /// <summary>The text the shell shows for this timer: the clock and whether it is paused.</summary>
    public string Text => Clock(ShownMs);

    /// <summary>Whether two snapshots read the same on screen (a 100 ms tick inside one second changes nothing).</summary>
    public bool ReadsLike(ShellTimer other) =>
        IsActive == other.IsActive && IsRunning == other.IsRunning && Mode == other.Mode && Text == other.Text;
}

/// <summary>The track the shell shows. Titles are shown, never logged.</summary>
/// <param name="HasTrack">Whether a player has a track.</param>
/// <param name="IsPlaying">Whether it plays now.</param>
/// <param name="Title">The track title.</param>
/// <param name="Artist">The artist.</param>
/// <param name="AppName">The player's display name.</param>
/// <param name="Token">The token commands for this track go to, or null.</param>
/// <param name="ArtKey">The key of its cover art.</param>
public sealed record ShellMedia(bool HasTrack, bool IsPlaying, string Title, string Artist, string AppName, string? Token, string ArtKey)
{
    /// <summary>No track.</summary>
    public static ShellMedia None { get; } = new(false, false, "", "", "", null, "");

    /// <summary>The first track of a feed read (players that play come first), or none.</summary>
    public static ShellMedia From(IReadOnlyList<NowPlayingEntry> entries)
    {
        ArgumentNullException.ThrowIfNull(entries);
        if (entries.Count == 0)
        {
            return None;
        }
        var entry = entries[0];
        var r = entry.Record;
        var title = r.Title.Length > 0 ? r.Title : MediaControllerModel.UnknownTitle;
        return new ShellMedia(true, r.Flags.HasFlag(TrackFlags.Playing), title, r.Artist, r.AppName, r.Token, NowPlayingTracks.ArtKey(entry));
    }
}

/// <summary>Everything the island decides from, gathered by the app from each source's own change event.</summary>
/// <param name="Enabled">The island switch.</param>
/// <param name="AutoHideIdle">Whether it hides with nothing to show.</param>
/// <param name="GameMode">Whether a fullscreen game holds the foreground.</param>
/// <param name="Dictation">Where dictation is.</param>
/// <param name="Timer">The floating timer.</param>
/// <param name="Media">The followed track.</param>
public sealed record ShellInputs(bool Enabled, bool AutoHideIdle, bool GameMode, ShellDictationPhase Dictation, ShellTimer Timer, ShellMedia Media)
{
    /// <summary>The island off, nothing running.</summary>
    public static ShellInputs Off { get; } = new(false, true, false, ShellDictationPhase.Idle, ShellTimer.None, ShellMedia.None);

    /// <summary>The live activity with the highest priority: Dictation, then Timer, then Media.</summary>
    public IslandActivity Activity =>
        Dictation != ShellDictationPhase.Idle ? IslandActivity.Dictation
        : Timer.IsActive ? IslandActivity.Timer
        : Media is { HasTrack: true, IsPlaying: true } ? IslandActivity.Media
        : IslandActivity.None;
}
