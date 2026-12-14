using System.Globalization;

namespace Flash.Kit.DesktopShell;

/// <summary>What the island shows now.</summary>
/// <param name="Visible">Whether the window is on screen.</param>
/// <param name="Activity">The activity it shows.</param>
/// <param name="Expanded">Whether it is expanded to reveal its controls.</param>
/// <param name="Primary">The main line (status, clock or title).</param>
/// <param name="Secondary">The second line (mode, artist), or empty.</param>
/// <param name="Detail">What the expanded view adds (the player's name), or empty.</param>
/// <param name="IsPaused">Whether the timer or the track is paused.</param>
public sealed record IslandView(
    bool Visible,
    IslandActivity Activity,
    bool Expanded,
    string Primary,
    string Secondary,
    string Detail,
    bool IsPaused)
{
    /// <summary>The island off screen.</summary>
    public static IslandView Hidden { get; } = new(false, IslandActivity.None, false, "", "", "", false);
}

/// <summary>
/// The island's state machine. It shows the live activity with the highest priority (Dictation, then Timer, then
/// Media) or, with nothing running, rests as a compact pill unless it hides itself; it hides while a fullscreen
/// game holds the foreground and comes back as it was afterwards. A pointer over an activity with controls
/// expands it; leaving collapses it only after <see cref="LeaveGraceMs"/>, so moving onto a button that sits
/// just past the pill's edge does not flicker. Nothing a source reports is ever logged, only the activity kind.
/// </summary>
public sealed class IslandModel
{
    /// <summary>How long the pointer may be outside before the expanded island collapses.</summary>
    public const long LeaveGraceMs = 300;

    /// <summary>What the idle pill reads.</summary>
    public const string IdleText = "Flash";

    /// <summary>What dictation reads while listening.</summary>
    public const string ListeningText = "Listening…";

    /// <summary>What dictation reads while transcribing.</summary>
    public const string TranscribingText = "Transcribing…";

    private long _collapseAt = -1;

    /// <summary>The inputs last applied.</summary>
    public ShellInputs Inputs { get; private set; } = ShellInputs.Off;

    /// <summary>Whether the pointer is over the island.</summary>
    public bool IsHovering { get; private set; }

    /// <summary>Whether the island is expanded.</summary>
    public bool IsExpanded { get; private set; }

    /// <summary>The view now.</summary>
    public IslandView View { get; private set; } = IslandView.Hidden;

    /// <summary>When a collapse is due (monotonic ms), or null.</summary>
    public long? CollapseDue => _collapseAt >= 0 ? _collapseAt : null;

    /// <summary>Whether an activity has controls to reveal (the timer's and the player's).</summary>
    public static bool CanExpand(IslandActivity activity) => activity is IslandActivity.Timer or IslandActivity.Media;

    /// <summary>Whether the island is on screen for <paramref name="inputs"/>.</summary>
    public static bool IsVisible(ShellInputs inputs)
    {
        ArgumentNullException.ThrowIfNull(inputs);
        if (!inputs.Enabled || inputs.GameMode)
        {
            return false;
        }
        return inputs.Activity != IslandActivity.None || !inputs.AutoHideIdle;
    }

    /// <summary>Applies new inputs; returns whether the view changed.</summary>
    public bool Update(ShellInputs inputs)
    {
        ArgumentNullException.ThrowIfNull(inputs);
        Inputs = inputs;
        if (!IsVisible(inputs) || !CanExpand(inputs.Activity))
        {
            // A hidden island, or one whose activity has nothing to reveal, starts collapsed when it returns.
            IsExpanded = false;
            _collapseAt = -1;
            if (!IsVisible(inputs))
            {
                IsHovering = false;
            }
        }
        return Rebuild();
    }

    /// <summary>The pointer came over the island; returns whether the view changed.</summary>
    public bool PointerEntered()
    {
        IsHovering = true;
        _collapseAt = -1;
        if (View.Visible && CanExpand(View.Activity))
        {
            IsExpanded = true;
        }
        return Rebuild();
    }

    /// <summary>The pointer left at <paramref name="nowMs"/>; returns how long to wait before calling
    /// <see cref="Tick"/>, or null when nothing is due.</summary>
    public long? PointerExited(long nowMs)
    {
        IsHovering = false;
        if (!IsExpanded)
        {
            return null;
        }
        _collapseAt = nowMs + LeaveGraceMs;
        return LeaveGraceMs;
    }

    /// <summary>Collapses once the grace after a leave has passed; returns whether the view changed.</summary>
    public bool Tick(long nowMs)
    {
        if (_collapseAt < 0 || IsHovering || nowMs < _collapseAt)
        {
            return false;
        }
        _collapseAt = -1;
        IsExpanded = false;
        return Rebuild();
    }

    /// <summary>A log line with the state only (the activity kind, never a title).</summary>
    public string LogLine() => string.Create(CultureInfo.InvariantCulture,
        $"flash_island visible={View.Visible} activity={View.Activity} expanded={View.Expanded}");

    private bool Rebuild()
    {
        var next = Build(Inputs, IsExpanded);
        if (next == View)
        {
            return false;
        }
        View = next;
        return true;
    }

    /// <summary>The view for <paramref name="inputs"/>.</summary>
    public static IslandView Build(ShellInputs inputs, bool expanded)
    {
        ArgumentNullException.ThrowIfNull(inputs);
        if (!IsVisible(inputs))
        {
            return IslandView.Hidden;
        }
        var activity = inputs.Activity;
        var open = expanded && CanExpand(activity);
        return activity switch
        {
            IslandActivity.Dictation => new IslandView(true, activity, false,
                inputs.Dictation == ShellDictationPhase.Transcribing ? TranscribingText : ListeningText, "", "", false),
            IslandActivity.Timer => new IslandView(true, activity, open,
                inputs.Timer.Text, ShellTimer.ModeLabel(inputs.Timer.Mode),
                inputs.Timer.IsRunning ? "" : "Paused", !inputs.Timer.IsRunning),
            IslandActivity.Media => new IslandView(true, activity, open,
                inputs.Media.Title, inputs.Media.Artist, inputs.Media.AppName, !inputs.Media.IsPlaying),
            _ => new IslandView(true, IslandActivity.None, false, IdleText, "", "", false),
        };
    }
}

/// <summary>The island's motion timings: plain durations, not design values.</summary>
public static class IslandMotion
{
    /// <summary>How many bars the playing equalizer has.</summary>
    public const int EqualizerBars = 4;

    /// <summary>The first bar's half swing, in ms.</summary>
    public const int EqualizerBaseMs = 420;

    /// <summary>How much slower each next bar swings, in ms.</summary>
    public const int EqualizerStepMs = 90;
}
