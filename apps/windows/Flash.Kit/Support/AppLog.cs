using Flash.Core;

namespace Flash.Kit.Support;

/// <summary>
/// The app's log lines, written through the core so both share one file and one timeline. Lines carry
/// counts, durations, kinds and error numbers only: never names, ids, paths, queries or combos. A
/// line before the log starts is dropped by the core.
/// </summary>
public static class AppLog
{
    /// <summary>An informational line.</summary>
    public static void Info(string text) => Write(LogLevel.Info, text);

    /// <summary>A warning.</summary>
    public static void Warn(string text) => Write(LogLevel.Warn, text);

    /// <summary>An error.</summary>
    public static void Error(string text) => Write(LogLevel.Error, text);

    /// <summary>Sees every line before the core does; the privacy tests read it.</summary>
    internal static Action<string>? Spy { get; set; }

    private static void Write(LogLevel level, string text)
    {
        Spy?.Invoke(text);
        try
        {
            Log.Write(level, text);
        }
        catch (FlashException)
        {
            // Logging never takes the app down.
        }
        catch (DllNotFoundException)
        {
            // The core is missing; the app reports that through its status line, not here.
        }
    }
}
