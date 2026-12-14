using System.Globalization;

namespace Flash.Kit.DesktopShell;

/// <summary>System load as the stats chip shows it.</summary>
/// <param name="CpuPercent">Processor use, 0 to 100.</param>
/// <param name="MemoryPercent">Physical memory in use, 0 to 100.</param>
public readonly record struct ShellStats(double CpuPercent, double MemoryPercent);

/// <summary>The output device as the audio chip shows it.</summary>
/// <param name="Volume">The master volume, 0 to 1, or null without a device.</param>
/// <param name="IsMuted">Whether it is muted.</param>
public readonly record struct ShellAudio(float? Volume, bool IsMuted)
{
    /// <summary>No device read yet.</summary>
    public static ShellAudio Unknown => new(null, false);

    /// <summary>The chip's text: the volume as a percentage, or "Muted".</summary>
    public string Text => IsMuted ? "Muted" : Volume is { } v
        ? string.Create(CultureInfo.InvariantCulture, $"{Math.Round(Math.Clamp(v, 0f, 1f) * 100):0}%")
        : "";
}

/// <summary>Everything the bar decides from.</summary>
/// <param name="Settings">The desktop shell switches.</param>
/// <param name="GameMode">Whether a fullscreen game holds the foreground.</param>
/// <param name="AppName">The name of the app in front, or null before the first one.</param>
/// <param name="Timer">The floating timer.</param>
/// <param name="Media">The followed track.</param>
/// <param name="Island">What the island shows, so the bar never repeats it.</param>
/// <param name="Audio">The output device.</param>
/// <param name="Stats">The last system sample, or null before the first.</param>
/// <param name="Now">The local time the clock shows.</param>
public sealed record TopBarInputs(
    DesktopShellSettings Settings,
    bool GameMode,
    string? AppName,
    ShellTimer Timer,
    ShellMedia Media,
    IslandView Island,
    ShellAudio Audio,
    ShellStats? Stats,
    DateTimeOffset Now);

/// <summary>What the bar shows now.</summary>
public sealed record TopBarView
{
    /// <summary>The bar off screen.</summary>
    public static TopBarView Hidden { get; } = new();

    /// <summary>Whether the bar is on screen.</summary>
    public bool Visible { get; init; }

    /// <summary>The name of the app in front (left zone), or empty.</summary>
    public string AppName { get; init; } = "";

    /// <summary>Whether the menu items button shows (only with an app in front).</summary>
    public bool ShowMenuItems { get; init; }

    /// <summary>Whether the center media chip shows.</summary>
    public bool ShowMedia { get; init; }

    /// <summary>The media chip's text.</summary>
    public string MediaText { get; init; } = "";

    /// <summary>Whether the AI button shows.</summary>
    public bool ShowAi { get; init; }

    /// <summary>Whether the audio chip shows.</summary>
    public bool ShowAudio { get; init; }

    /// <summary>The audio chip's state.</summary>
    public ShellAudio Audio { get; init; }

    /// <summary>Whether the timer chip shows.</summary>
    public bool ShowTimer { get; init; }

    /// <summary>The timer chip's text.</summary>
    public string TimerText { get; init; } = "";

    /// <summary>Whether the stats chip shows.</summary>
    public bool ShowStats { get; init; }

    /// <summary>The stats chip's text.</summary>
    public string StatsText { get; init; } = "";

    /// <summary>Whether the clock shows.</summary>
    public bool ShowClock { get; init; }

    /// <summary>The time.</summary>
    public string ClockText { get; init; } = "";

    /// <summary>The date.</summary>
    public string DateText { get; init; } = "";
}

/// <summary>
/// The top bar's decisions: whether it shows (on and no game in front), whether it holds its screen strip, which
/// chips show, and how each reads. The center media chip and the timer chip step aside whenever the island already
/// shows that activity, so the two surfaces never say the same thing twice.
/// </summary>
public static class TopBarModel
{
    /// <summary>How often the stats chip samples, while it shows.</summary>
    public static readonly TimeSpan StatsInterval = TimeSpan.FromSeconds(3);

    /// <summary>Whether the bar is on screen.</summary>
    public static bool IsVisible(DesktopShellSettings settings, bool gameMode)
    {
        ArgumentNullException.ThrowIfNull(settings);
        return settings.TopBarEnabled && !gameMode;
    }

    /// <summary>Whether the bar holds its strip of the screen: only while it shows, so a game gets the full screen.</summary>
    public static bool WantsReservation(DesktopShellSettings settings, bool gameMode) =>
        IsVisible(settings, gameMode) && settings.TopBarReserveSpace;

    /// <summary>Whether the stats chip samples now: only while the bar and the chip show.</summary>
    public static bool SamplesStats(DesktopShellSettings settings, bool gameMode) =>
        IsVisible(settings, gameMode) && settings.ShowStatsChip;

    /// <summary>Whether the audio chip watches the output device now.</summary>
    public static bool WatchesAudio(DesktopShellSettings settings, bool gameMode) =>
        IsVisible(settings, gameMode) && settings.ShowAudioChip;

    /// <summary>The bar for <paramref name="inputs"/>.</summary>
    public static TopBarView Build(TopBarInputs inputs)
    {
        ArgumentNullException.ThrowIfNull(inputs);
        var s = inputs.Settings;
        if (!IsVisible(s, inputs.GameMode))
        {
            return TopBarView.Hidden;
        }
        var culture = CultureInfo.CurrentCulture;
        var app = inputs.AppName ?? "";
        var media = inputs.Media is { HasTrack: true, IsPlaying: true } && inputs.Island.Activity != IslandActivity.Media;
        return new TopBarView
        {
            Visible = true,
            AppName = app,
            ShowMenuItems = app.Length > 0,
            ShowMedia = media,
            MediaText = media ? MediaText(inputs.Media) : "",
            ShowAi = s.ShowAiChip,
            ShowAudio = s.ShowAudioChip,
            Audio = inputs.Audio,
            ShowTimer = s.ShowTimerChip && inputs.Timer.IsActive && inputs.Island.Activity != IslandActivity.Timer,
            TimerText = inputs.Timer.IsActive ? TimerText(inputs.Timer) : "",
            ShowStats = s.ShowStatsChip,
            StatsText = inputs.Stats is { } stats ? StatsText(stats) : "",
            ShowClock = s.ShowClockChip,
            ClockText = ClockText(inputs.Now, culture),
            DateText = DateText(inputs.Now, culture),
        };
    }

    /// <summary>The media chip: title and artist.</summary>
    public static string MediaText(ShellMedia media)
    {
        ArgumentNullException.ThrowIfNull(media);
        return media.Artist.Length > 0 ? $"{media.Title} · {media.Artist}" : media.Title;
    }

    /// <summary>The timer chip: the kind, then the clock, marked when paused.</summary>
    public static string TimerText(ShellTimer timer) =>
        $"{ShellTimer.ModeLabel(timer.Mode)} {timer.Text}{(timer.IsRunning ? "" : " ‖")}";

    /// <summary>The stats chip: rounded CPU and memory use.</summary>
    public static string StatsText(ShellStats stats) => string.Create(CultureInfo.InvariantCulture,
        $"CPU {Math.Round(Math.Clamp(stats.CpuPercent, 0, 100)):0}%  RAM {Math.Round(Math.Clamp(stats.MemoryPercent, 0, 100)):0}%");

    /// <summary>The time in the user's short time format.</summary>
    public static string ClockText(DateTimeOffset now, CultureInfo culture)
    {
        ArgumentNullException.ThrowIfNull(culture);
        return now.ToString("t", culture);
    }

    /// <summary>The date as the user's locale writes a weekday and a day of the month.</summary>
    public static string DateText(DateTimeOffset now, CultureInfo culture)
    {
        ArgumentNullException.ThrowIfNull(culture);
        var format = culture.DateTimeFormat;
        return $"{format.GetAbbreviatedDayName(now.DayOfWeek)} {now.ToString(format.MonthDayPattern, culture)}";
    }

    /// <summary>How long until the clock's next minute, so the bar redraws once a minute and never in between.</summary>
    public static TimeSpan UntilNextMinute(DateTimeOffset now)
    {
        var next = new DateTimeOffset(now.Year, now.Month, now.Day, now.Hour, now.Minute, 0, now.Offset).AddMinutes(1);
        return next - now;
    }
}

/// <summary>
/// The app in front, as the bar names it. It follows foreground changes only (no polling); Flash's own windows,
/// the bar among them, and windows with no app behind them (the desktop, the taskbar) keep the previous name, so
/// clicking the bar never blanks it. Names are shown, never logged.
/// </summary>
public sealed class ForegroundAppTracker(uint ownProcessId)
{
    /// <summary>The name shown now, or null before the first app.</summary>
    public string? AppName { get; private set; }

    /// <summary>The process of that app.</summary>
    public uint ProcessId { get; private set; }

    /// <summary>A window of process <paramref name="processId"/> came to the front; returns whether the name changed.</summary>
    public bool Foreground(uint processId, string? name)
    {
        if (processId == 0 || processId == ownProcessId || string.IsNullOrWhiteSpace(name))
        {
            return false;
        }
        ProcessId = processId;
        var trimmed = name.Trim();
        if (trimmed == AppName)
        {
            return false;
        }
        AppName = trimmed;
        return true;
    }

    /// <summary>The name for an app: its catalog name when known, else its program's file name without
    /// the extension; null when neither is known.</summary>
    public static string? DisplayName(string? catalogName, string? exeName)
    {
        if (!string.IsNullOrWhiteSpace(catalogName))
        {
            return catalogName.Trim();
        }
        if (string.IsNullOrWhiteSpace(exeName))
        {
            return null;
        }
        var file = Path.GetFileName(exeName.Trim());
        return file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? file[..^4] : file;
    }
}
