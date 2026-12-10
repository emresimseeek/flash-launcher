using Flash.Core;

namespace Flash.Kit.Audio;

/// <summary>Shared layout and timing constants for the Global Mic Mute floating LED indicator.</summary>
public static class MicMuteMetrics
{
    /// <summary>Default floating LED pill width in effective pixels.</summary>
    public const double PillWidth = 220.0;

    /// <summary>Default floating LED pill height in effective pixels.</summary>
    public const double PillHeight = 40.0;

    /// <summary>Margin kept inside the monitor work area when docking the pill.</summary>
    public const double ScreenMargin = 20.0;

    /// <summary>Duration in milliseconds to display the transient <c>MIC LIVE</c> confirmation pill before auto-hiding.</summary>
    public const int LiveDismissDelayMs = 1500;

    /// <summary>
    /// How often the real mute state is re-read while the muted LED is shown, so a change made in Settings,
    /// a headset button or a call app clears the LED within about a second.
    /// </summary>
    public const int PollIntervalMs = 1000;
}

/// <summary>Integer pixel rectangle representing a monitor work area or floating LED pill bounds.</summary>
public readonly record struct MicMuteBounds(int X, int Y, int Width, int Height);

/// <summary>Shared identity for the Windows-side Global Mic Mute toggle action.</summary>
public static class MicMuteAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Toggle Microphone Mute";

    private const string SentinelIcon = "flash.mic_mute";

    /// <summary>Creates the synthetic actions-panel entry for toggling global microphone mute.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('M', Primary: true, Shift: true, Alt: false),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Toggle Microphone Mute entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;
}

/// <summary>Floating LED indicator seam for headless unit tests.</summary>
public interface IMicMuteIndicator
{
    /// <summary>Shows the persistent muted LED pill.</summary>
    void ShowMuted(string label);

    /// <summary>Shows a brief live confirmation pill that auto-hides.</summary>
    void ShowLiveTransient(string label);

    /// <summary>Hides the floating LED indicator.</summary>
    void Hide();
}

/// <summary>
/// UI-thread state for Global Mic Mute: what the last read showed, which endpoints Flash muted, and what the
/// LED shows. The light only says muted when every active microphone reads muted.
/// </summary>
public sealed class MicMuteModel
{
    private HashSet<string> _owned = new(StringComparer.Ordinal);

    /// <summary>True when the last read found at least one active microphone.</summary>
    public bool HasDevice { get; private set; }

    /// <summary>True when the last read found every active microphone muted.</summary>
    public bool IsMuted { get; private set; }

    /// <summary>Number of active microphones in the last read.</summary>
    public int ActiveCount { get; private set; }

    /// <summary>Number of active microphones in the last read that are not muted.</summary>
    public int LiveCount { get; private set; }

    /// <summary>True when Flash muted at least one microphone it has not restored yet.</summary>
    public bool DidFlashMute => _owned.Count > 0;

    /// <summary>Last error message when no microphone was found or a mute call failed, or null.</summary>
    public string? LastError { get; private set; }

    /// <summary>Compact LED badge text (<c>"MIC MUTED"</c> or <c>"MIC LIVE"</c>).</summary>
    public string StatusLabel => IsMuted ? "MIC MUTED" : "MIC LIVE";

    /// <summary>An immutable copy of the endpoints Flash owns, for a worker pass.</summary>
    public IReadOnlySet<string> OwnedSnapshot() => _owned.ToHashSet(StringComparer.Ordinal);

    /// <summary>Formats a human-readable summary for the launcher status line.</summary>
    public string FormatSummary()
    {
        if (!HasDevice)
        {
            return LastError ?? "No microphone detected";
        }
        var prefix = IsMuted ? "Mic Muted" : "Mic Live";
        return $"{prefix} \u00B7 {LastError ?? DeviceSummary()}";
    }

    /// <summary>
    /// Applies a worker pass. A user toggle always updates the LED. A re-read only runs while the muted LED is
    /// shown, so it touches the LED only when the microphones are no longer all muted: re-showing the muted
    /// LED would bring it to the foreground in the middle of the user's typing. Returns whether a toggle
    /// fully succeeded, or for a re-read whether the LED or the status line has something new to say.
    /// </summary>
    public bool Apply(MicMuteResult result, IMicMuteIndicator? indicator)
    {
        ArgumentNullException.ThrowIfNull(result);
        _owned = result.Owned.ToHashSet(StringComparer.Ordinal);
        var userOp = result.Op != MicMuteOp.Poll;
        var wasMuted = IsMuted;
        var hadDevice = HasDevice;
        var snapshot = result.Snapshot;
        if (snapshot is null || snapshot.Endpoints.Count == 0)
        {
            HasDevice = false;
            IsMuted = false;
            ActiveCount = 0;
            LiveCount = 0;
            LastError = snapshot is null ? "Could not read microphone state" : "No microphone detected";
            if (userOp || hadDevice)
            {
                indicator?.Hide();
            }
            return !userOp && hadDevice;
        }

        HasDevice = true;
        ActiveCount = snapshot.Endpoints.Count;
        LiveCount = snapshot.LiveCount;
        IsMuted = snapshot.AllMuted;
        LastError = result.Failed == 0
            ? null
            : result.Op == MicMuteOp.Unmute ? "Could not unmute every microphone" : "Could not mute every microphone";
        if (!userOp)
        {
            if (IsMuted)
            {
                return !(wasMuted && hadDevice);
            }
            indicator?.ShowLiveTransient(StatusLabel);
            return true;
        }

        if (IsMuted)
        {
            indicator?.ShowMuted(StatusLabel);
        }
        else
        {
            indicator?.ShowLiveTransient(StatusLabel);
        }
        return result.Failed == 0 && result.Op != MicMuteOp.None && (result.Op != MicMuteOp.Mute || IsMuted);
    }

    /// <summary>Runs a toggle pass on the calling thread and applies it.</summary>
    public bool Toggle(IMicMuteDriver driver, IMicMuteIndicator? indicator = null) =>
        Apply(MicMuteOps.Toggle(driver, OwnedSnapshot()), indicator);

    /// <summary>Runs a poll pass on the calling thread and applies it.</summary>
    public bool Poll(IMicMuteDriver driver, IMicMuteIndicator? indicator = null) =>
        Apply(MicMuteOps.Poll(driver, OwnedSnapshot()), indicator);

    /// <summary>Hides the floating indicator cleanly on shutdown.</summary>
    public void Shutdown(IMicMuteIndicator? indicator) => indicator?.Hide();

    private string DeviceSummary()
    {
        if (IsMuted)
        {
            return ActiveCount == 1 ? "1 microphone" : $"all {ActiveCount} microphones";
        }
        if (LiveCount < ActiveCount)
        {
            return $"{LiveCount} of {ActiveCount} microphones live";
        }
        return ActiveCount == 1 ? "1 microphone" : $"{ActiveCount} microphones";
    }


    /// <summary>Computes a top-center docked rectangle inside <paramref name="workArea"/>.</summary>
    public static MicMuteBounds TopCenterBounds(MicMuteBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = MicMuteMetrics.ScreenMargin * s;
        var width = Math.Min(MicMuteMetrics.PillWidth * s, Math.Max(workArea.Width - margin, 140.0));
        var height = Math.Min(MicMuteMetrics.PillHeight * s, Math.Max(workArea.Height - margin, 32.0));
        var x = Math.Max(workArea.X, workArea.X + ((workArea.Width - width) / 2.0));
        var y = Math.Max(workArea.Y, workArea.Y + margin);
        return new MicMuteBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }
}
