using System.Text.RegularExpressions;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Settings;

/// <summary>The lines a settings control shows when the core refuses a write. The user's text is never
/// logged; the log gets the error kind only.</summary>
public static partial class SettingErrors
{
    /// <summary>The pin cap line.</summary>
    public const string PinCapText = "You can pin up to 20 items. Unpin one first.";
    /// <summary>The write failure line.</summary>
    public const string IoText = "Flash could not save your settings.";
    /// <summary>The line every page shows without a core.</summary>
    public const string NoCoreText = "Flash could not start";

    /// <summary>The core's message when a hotkey write names a combo the launcher or another item holds.</summary>
    public const string ComboTakenMessage = "invalid argument: combo";

    /// <summary>The core's message when an alias write fails validation or conflicts with another item.</summary>
    public const string AliasRejectedMessage = "invalid argument: alias";

    /// <summary>The line shown when an alias is rejected by the core.</summary>
    public const string AliasRejectedText = "That alias is already in use or invalid.";

    /// <summary>The most pins the core keeps.</summary>
    public const int PinCap = 20;

    /// <summary>The line for <paramref name="e"/>: the core's own message, except the kinds Flash words itself.</summary>
    public static string Text(FlashException e)
    {
        AppLog.Info($"settings write failed kind={e.Kind}");
        return e.Kind switch
        {
            FlashErrorKind.ConfigInvalid => LineOf(e.Message) is { } line
                ? $"Your settings file has an error (line {line}). Fix it, then try again."
                : "Your settings file has an error. Fix it, then try again.",
            FlashErrorKind.Io => IoText,
            // The core's refusal of a combo another item holds; the pages check first, this is the backstop.
            FlashErrorKind.InvalidArgument when e.Message == ComboTakenMessage => ShortcutCheck.TakenText,
            FlashErrorKind.InvalidArgument when e.Message == AliasRejectedMessage => AliasRejectedText,
            _ => e.Message,
        };
    }

    /// <summary>Runs a core write; returns null or the line to show.</summary>
    public static string? Try(Action write)
    {
        try
        {
            write();
            return null;
        }
        catch (FlashException e)
        {
            return Text(e);
        }
    }

    // Only the line number is taken from the message, never the file's text.
    private static string? LineOf(string message) => Line().Match(message) is { Success: true } m ? m.Groups[1].Value : null;

    [GeneratedRegex(@"line (\d+)")]
    private static partial Regex Line();
}
