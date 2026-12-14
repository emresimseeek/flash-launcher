using System.Globalization;

namespace Flash.Kit.QuickCapture;

/// <summary>How one text recognition went.</summary>
public enum ScreenTextOutcome
{
    /// <summary>Text was found.</summary>
    Text,
    /// <summary>The recognizer ran and found nothing.</summary>
    NoText,
    /// <summary>No recognizer is installed for the user's languages.</summary>
    NoEngine,
    /// <summary>The recognizer failed.</summary>
    Failed,
}

/// <summary>The lines a recognition found, in reading order, and how it went.</summary>
public sealed record ScreenTextResult(ScreenTextOutcome Outcome, IReadOnlyList<string> Lines)
{
    /// <summary>A result with no lines.</summary>
    public static ScreenTextResult Of(ScreenTextOutcome outcome) => new(outcome, []);
}

/// <summary>Reads the text in an image, offline (the WinRT recognizer in the app, a fake in the tests).</summary>
public interface IScreenTextEngine
{
    /// <summary>Recognizes the text in <paramref name="image"/>; a failure is a result, never an exception.</summary>
    Task<ScreenTextResult> RecognizeAsync(CaptureImage image);
}

/// <summary>Screen OCR's pure parts: the image size the recognizer gets, the text that is copied and the status lines.</summary>
public static class ScreenOcr
{
    /// <summary>A selection shorter than this many pixels is enlarged before recognition: the recognizer
    /// reads small interface fonts poorly at their native size.</summary>
    public const int MinUsefulHeight = 48;

    /// <summary>The largest factor a small selection is enlarged by.</summary>
    public const int MaxUpscale = 4;

    /// <summary>The line while the recognizer runs.</summary>
    public const string ReadingText = "Reading text…";

    /// <summary>The line when nothing was recognized.</summary>
    public const string NoTextText = "No text found";

    /// <summary>The line when no recognizer is installed.</summary>
    public const string NoEngineText = "No text recognizer is installed for your languages.";

    /// <summary>The line when recognition failed.</summary>
    public const string FailedText = "Couldn't read text from the screen.";

    /// <summary>The line when the clipboard refused the text.</summary>
    public const string CopyFailedText = "Couldn't copy text.";

    /// <summary>
    /// The factor an image of <paramref name="width"/> × <paramref name="height"/> pixels is scaled by before
    /// recognition: below 1 when it is past the recognizer's <paramref name="maxDimension"/>, a whole number up
    /// to <see cref="MaxUpscale"/> when it is too short to read well, else 1.
    /// </summary>
    public static double FitScale(int width, int height, int maxDimension)
    {
        if (width <= 0 || height <= 0 || maxDimension <= 0)
        {
            return 1;
        }
        var largest = Math.Max(width, height);
        if (largest > maxDimension)
        {
            return (double)maxDimension / largest;
        }
        if (height >= MinUsefulHeight)
        {
            return 1;
        }
        var wanted = (int)Math.Ceiling((double)MinUsefulHeight / height);
        var room = maxDimension / largest;
        return Math.Max(1, Math.Min(Math.Min(wanted, MaxUpscale), room));
    }

    /// <summary>The size an image is scaled to by <paramref name="scale"/>, at least one pixel each way.</summary>
    public static (int Width, int Height) Scaled(int width, int height, double scale) =>
        (Math.Max(1, (int)Math.Round(width * scale)), Math.Max(1, (int)Math.Round(height * scale)));

    /// <summary>The copied text: the non-blank lines, trimmed at the end, one per line.</summary>
    public static string Join(IReadOnlyList<string> lines)
    {
        ArgumentNullException.ThrowIfNull(lines);
        return string.Join('\n', lines.Select(l => l.TrimEnd()).Where(l => l.Length > 0));
    }

    /// <summary>How many characters <paramref name="text"/> has as a person counts them (a surrogate pair or a
    /// combined accent is one), line breaks left out.</summary>
    public static int CountChars(string text)
    {
        ArgumentNullException.ThrowIfNull(text);
        var count = 0;
        var elements = StringInfo.GetTextElementEnumerator(text);
        while (elements.MoveNext())
        {
            if (elements.GetTextElement() is not ("\n" or "\r" or "\r\n"))
            {
                count++;
            }
        }
        return count;
    }

    /// <summary>"Copied N chars from screen".</summary>
    public static string CopiedText(int chars) =>
        string.Create(CultureInfo.InvariantCulture, $"Copied {chars} char{(chars == 1 ? "" : "s")} from screen");

    /// <summary>The line for a recognition that found no text to copy.</summary>
    public static string LineFor(ScreenTextOutcome outcome) => outcome switch
    {
        ScreenTextOutcome.NoEngine => NoEngineText,
        ScreenTextOutcome.Failed => FailedText,
        _ => NoTextText,
    };
}
