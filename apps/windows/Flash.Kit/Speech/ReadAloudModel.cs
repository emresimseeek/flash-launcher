using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Support;

namespace Flash.Kit.Speech;

/// <summary>Shared limits, rate bounds, and layout constants for Native OS Read Aloud.</summary>
public static class ReadAloudMetrics
{
    /// <summary>Maximum character count passed to the speech synthesizer.</summary>
    public const int MaxCharacters = 16_000;

    /// <summary>Minimum speaking rate multiplier.</summary>
    public const double MinRate = 0.85;

    /// <summary>Default speaking rate multiplier.</summary>
    public const double DefaultRate = 1.0;

    /// <summary>Maximum speaking rate multiplier.</summary>
    public const double MaxRate = 2.0;

    /// <summary>Default floating control pill width in effective pixels.</summary>
    public const double PillWidth = 340.0;

    /// <summary>Default floating control pill height in effective pixels.</summary>
    public const double PillHeight = 44.0;

    /// <summary>Margin kept inside the monitor work area when docking the pill.</summary>
    public const double ScreenMargin = 20.0;
}

/// <summary>Playback state of the Read Aloud engine.</summary>
public enum ReadAloudState
{
    /// <summary>Not currently speaking.</summary>
    Idle,

    /// <summary>Actively speaking sanitized text.</summary>
    Speaking,

    /// <summary>Playback paused mid-utterance.</summary>
    Paused,
}

/// <summary>Integer pixel rectangle representing a monitor work area or floating pill bounds.</summary>
public readonly record struct ReadAloudBounds(int X, int Y, int Width, int Height);

/// <summary>Shared identity for the Windows-side Read Aloud and Stop Reading row actions.</summary>
public static class ReadAloudAction
{
    /// <summary>Display title for starting Read Aloud.</summary>
    public const string ReadTitle = "Read Aloud";

    /// <summary>Display title for stopping Read Aloud.</summary>
    public const string StopTitle = "Stop Reading";

    private const string ReadIcon = "flash.read_aloud.speak";
    private const string StopIcon = "flash.read_aloud.stop";

    /// <summary>Creates the synthetic actions-panel entry for speaking text aloud.</summary>
    public static RowAction CreateReadRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('S', Primary: true, Shift: true, Alt: false),
            Title: ReadTitle,
            Footer: ReadTitle,
            NamesFrontApp: false,
            Icon: ReadIcon);

    /// <summary>Creates the synthetic actions-panel entry for stopping active speech.</summary>
    public static RowAction CreateStopRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: StopTitle,
            Footer: StopTitle,
            NamesFrontApp: false,
            Icon: StopIcon);

    /// <summary>Returns true when <paramref name="action"/> is the Read Aloud entry.</summary>
    public static bool IsReadMatch(RowAction action) =>
        action.Icon == ReadIcon && action.Title == ReadTitle;

    /// <summary>Returns true when <paramref name="action"/> is the Stop Reading entry.</summary>
    public static bool IsStopMatch(RowAction action) =>
        action.Icon == StopIcon && action.Title == StopTitle;

    /// <summary>Returns true when a launcher row carries speakable text.</summary>
    public static bool IsEligibleTextRow(ushort kind, SearchScope scope, string title) =>
        !string.IsNullOrWhiteSpace(title)
        && (kind is RecordKinds.Clip or RecordKinds.Snippet or RecordKinds.Note
            || scope is SearchScope.Clipboard or SearchScope.Snippets or SearchScope.Text or SearchScope.FlashNotes);
}

/// <summary>Platform driver seam for offline OS speech synthesis and playback.</summary>
public interface IReadAloudDriver : IDisposable
{
    /// <summary>Synthesizes and begins playing <paramref name="text"/> at <paramref name="rate"/>; invokes <paramref name="onCompleted"/> when done.</summary>
    Task<bool> SpeakAsync(string text, double rate, Action onCompleted);

    /// <summary>Pauses active playback.</summary>
    void Pause();

    /// <summary>Resumes paused playback.</summary>
    void Resume();

    /// <summary>Stops active playback and releases any open audio stream.</summary>
    void Stop();
}

/// <summary>Floating HUD pill seam for headless Read Aloud tests.</summary>
public interface IReadAloudHud
{
    /// <summary>Shows the floating HUD pill with status text and pause state.</summary>
    void Show(string statusText, bool isPaused);

    /// <summary>Updates the visible HUD pill.</summary>
    void Update(string statusText, bool isPaused);

    /// <summary>Hides the floating HUD pill.</summary>
    void Hide();
}

/// <summary>Pure C# state machine, text sanitizer, and rate controller for Read Aloud.</summary>
public sealed partial class ReadAloudModel
{
    private static readonly double[] _ratePresets = { 0.85, 1.0, 1.25, 1.5, 2.0 };
    private readonly LatestRequest _speech = new();

    /// <summary>Supported speaking rate presets.</summary>
    public static IReadOnlyList<double> RatePresets => _ratePresets;

    /// <summary>Current playback state.</summary>
    public ReadAloudState State { get; private set; } = ReadAloudState.Idle;

    /// <summary>Current speaking rate multiplier clamped to <c>[0.85, 2.0]</c>.</summary>
    public double Rate { get; private set; } = ReadAloudMetrics.DefaultRate;

    /// <summary>Word count of the active utterance.</summary>
    public int WordCount { get; private set; }

    /// <summary>Most recent sanitized text being spoken.</summary>
    public string CurrentText { get; private set; } = string.Empty;

    /// <summary>Last error message when synthesis could not start, or null.</summary>
    public string? LastError { get; private set; }

    /// <summary>True when actively speaking or paused.</summary>
    public bool IsActive => State is ReadAloudState.Speaking or ReadAloudState.Paused;

    /// <summary>Clamps a rate multiplier into [<see cref="ReadAloudMetrics.MinRate"/>, <see cref="ReadAloudMetrics.MaxRate"/>].</summary>
    public static double ClampRate(double value) =>
        double.IsFinite(value)
            ? Math.Round(Math.Clamp(value, ReadAloudMetrics.MinRate, ReadAloudMetrics.MaxRate), 2, MidpointRounding.AwayFromZero)
            : ReadAloudMetrics.DefaultRate;

    /// <summary>Formats a rate multiplier (e.g. <c>"1x"</c>, <c>"1.25x"</c>).</summary>
    public static string FormatRate(double rate)
    {
        var clamped = ClampRate(rate);
        var whole = Math.Round(clamped);
        return Math.Abs(clamped - whole) < 1e-9
            ? $"{((int)whole).ToString(CultureInfo.InvariantCulture)}x"
            : $"{clamped.ToString("0.##", CultureInfo.InvariantCulture)}x";
    }

    /// <summary>Cleans markdown, fenced code blocks, URLs, and excess whitespace for natural TTS playback, capped at 16,000 chars.</summary>
    public static string SanitizeForSpeech(string? raw)
    {
        if (string.IsNullOrWhiteSpace(raw))
        {
            return string.Empty;
        }

        var text = FencedCodeRegex().Replace(raw, " code block ");
        text = UrlRegex().Replace(text, match =>
        {
            if (Uri.TryCreate(match.Value, UriKind.Absolute, out var uri) && !string.IsNullOrWhiteSpace(uri.Host))
            {
                return $" link to {uri.Host} ";
            }
            return " link ";
        });
        text = MarkdownDecorRegex().Replace(text, " ");
        text = CollapseWhitespace(text);

        if (text.Length > ReadAloudMetrics.MaxCharacters)
        {
            var cut = text.LastIndexOf(' ', ReadAloudMetrics.MaxCharacters);
            text = cut > ReadAloudMetrics.MaxCharacters / 2
                ? text[..cut].TrimEnd()
                : text[..ReadAloudMetrics.MaxCharacters].TrimEnd();
        }
        return text;
    }

    /// <summary>Formats a concise status line (e.g. <c>"Reading · 1.25x · 42 words"</c>).</summary>
    public string FormatStatus()
    {
        if (State == ReadAloudState.Idle)
        {
            return LastError ?? "Idle";
        }
        var prefix = State == ReadAloudState.Paused ? "Paused" : "Reading";
        var noun = WordCount == 1 ? "word" : "words";
        return $"{prefix} \u00B7 {FormatRate(Rate)} \u00B7 {WordCount.ToString(CultureInfo.InvariantCulture)} {noun}";
    }

    /// <summary>
    /// Sanitizes <paramref name="rawText"/> and starts offline playback through <paramref name="driver"/>.
    /// False when nothing started, including when a Stop or a newer call replaced this one while it was
    /// still synthesizing; a replaced call leaves the state to whoever replaced it.
    /// </summary>
    public async Task<bool> SpeakAsync(string? rawText, IReadAloudDriver driver, IReadAloudHud? hud = null)
    {
        ArgumentNullException.ThrowIfNull(driver);
        var clean = SanitizeForSpeech(rawText);
        if (clean.Length == 0)
        {
            _speech.Cancel();
            driver.Stop();
            LastError = "Nothing to read";
            State = ReadAloudState.Idle;
            hud?.Hide();
            return false;
        }

        driver.Stop();
        var ticket = _speech.Begin();
        CurrentText = clean;
        WordCount = CountWords(clean);
        LastError = null;
        State = ReadAloudState.Speaking;
        hud?.Show(FormatStatus(), isPaused: false);

        var started = await driver.SpeakAsync(clean, Rate, () => OnPlaybackCompleted(ticket, hud)).ConfigureAwait(false);
        if (!_speech.IsCurrent(ticket))
        {
            return false;
        }
        if (!started)
        {
            State = ReadAloudState.Idle;
            LastError = "Speech synthesis unavailable";
            hud?.Hide();
            return false;
        }
        return true;
    }

    /// <summary>Toggles between speaking and paused states when active.</summary>
    public void TogglePause(IReadAloudDriver driver, IReadAloudHud? hud = null)
    {
        ArgumentNullException.ThrowIfNull(driver);
        if (State == ReadAloudState.Speaking)
        {
            driver.Pause();
            State = ReadAloudState.Paused;
            hud?.Update(FormatStatus(), isPaused: true);
        }
        else if (State == ReadAloudState.Paused)
        {
            driver.Resume();
            State = ReadAloudState.Speaking;
            hud?.Update(FormatStatus(), isPaused: false);
        }
    }

    /// <summary>Stops playback immediately and hides the HUD.</summary>
    public void Stop(IReadAloudDriver driver, IReadAloudHud? hud = null)
    {
        ArgumentNullException.ThrowIfNull(driver);
        _speech.Cancel();
        driver.Stop();
        State = ReadAloudState.Idle;
        LastError = null;
        hud?.Hide();
    }

    /// <summary>Sets the speaking rate (clamped) and updates the HUD if active.</summary>
    public double SetRate(double rate, IReadAloudHud? hud = null)
    {
        Rate = ClampRate(rate);
        if (IsActive)
        {
            hud?.Update(FormatStatus(), isPaused: State == ReadAloudState.Paused);
        }
        return Rate;
    }

    /// <summary>Cycles to the next speaking rate preset (<c>0.85x → 1x → 1.25x → 1.5x → 2x</c>).</summary>
    public double CycleRate(IReadAloudHud? hud = null)
    {
        var idx = 0;
        for (var i = 0; i < _ratePresets.Length; i++)
        {
            if (Math.Abs(_ratePresets[i] - Rate) < 0.01)
            {
                idx = (i + 1) % _ratePresets.Length;
                break;
            }
        }
        return SetRate(_ratePresets[idx], hud);
    }

    /// <summary>Handles natural end of utterance from the driver.</summary>
    public void OnPlaybackCompleted(IReadAloudHud? hud = null)
    {
        State = ReadAloudState.Idle;
        hud?.Hide();
    }

    // The end of a replaced utterance must not idle the one that replaced it.
    private void OnPlaybackCompleted(long ticket, IReadAloudHud? hud)
    {
        if (_speech.IsCurrent(ticket))
        {
            OnPlaybackCompleted(hud);
        }
    }

    /// <summary>Computes a top-center docked rectangle inside <paramref name="workArea"/>.</summary>
    public static ReadAloudBounds TopCenterBounds(ReadAloudBounds workArea, double scale = 1.0)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var margin = ReadAloudMetrics.ScreenMargin * s;
        var width = Math.Min(ReadAloudMetrics.PillWidth * s, Math.Max(workArea.Width - margin, 180.0));
        var height = Math.Min(ReadAloudMetrics.PillHeight * s, Math.Max(workArea.Height - margin, 36.0));
        var x = Math.Max(workArea.X, workArea.X + ((workArea.Width - width) / 2.0));
        var y = Math.Max(workArea.Y, workArea.Y + margin);
        return new ReadAloudBounds(
            (int)Math.Round(x),
            (int)Math.Round(y),
            (int)Math.Round(width),
            (int)Math.Round(height));
    }

    private static string CollapseWhitespace(string input)
    {
        var sb = new StringBuilder(Math.Min(input.Length, ReadAloudMetrics.MaxCharacters));
        var inSpace = true;
        foreach (var ch in input)
        {
            if (char.IsWhiteSpace(ch))
            {
                if (!inSpace)
                {
                    sb.Append(' ');
                    inSpace = true;
                }
            }
            else
            {
                sb.Append(ch);
                inSpace = false;
            }
        }
        if (sb.Length > 0 && sb[^1] == ' ')
        {
            sb.Length--;
        }
        return sb.ToString();
    }

    private static int CountWords(string text)
    {
        var count = 0;
        var inWord = false;
        foreach (var ch in text)
        {
            if (char.IsWhiteSpace(ch))
            {
                inWord = false;
            }
            else if (!inWord)
            {
                inWord = true;
                count++;
            }
        }
        return count;
    }

    [GeneratedRegex("```[\\s\\S]*?```", RegexOptions.CultureInvariant)]
    private static partial Regex FencedCodeRegex();

    [GeneratedRegex("https?://[^\\s)\\]>]+", RegexOptions.IgnoreCase | RegexOptions.CultureInvariant)]
    private static partial Regex UrlRegex();

    [GeneratedRegex("[`*_~#>]+", RegexOptions.CultureInvariant)]
    private static partial Regex MarkdownDecorRegex();
}
