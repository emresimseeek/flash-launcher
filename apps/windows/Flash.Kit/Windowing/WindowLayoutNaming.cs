using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Windowing;

/// <summary>Names and messages for layouts saved from the <c>windows.save_layout</c> command, as on the Mac.</summary>
public static class WindowLayoutNaming
{
    /// <summary>The name prefix.</summary>
    public const string Prefix = "Saved Layout ";

    /// <summary>The line when nothing could be captured.</summary>
    public const string NothingText = "No windows to save";

    /// <summary>The line when the core refused the layout without a message of its own.</summary>
    public const string FailedText = "Could not save the layout";

    /// <summary>"Saved Layout N" with N one past the highest number already used.</summary>
    public static string NextName(IEnumerable<string> existing)
    {
        ArgumentNullException.ThrowIfNull(existing);
        var max = 0;
        foreach (var name in existing)
        {
            if (name.StartsWith(Prefix, StringComparison.Ordinal)
                && int.TryParse(name.AsSpan(Prefix.Length), NumberStyles.None, CultureInfo.InvariantCulture, out var n)
                && n > max)
            {
                max = n;
            }
        }
        return Prefix + (max + 1).ToString(CultureInfo.InvariantCulture);
    }

    /// <summary>The HUD line after a save.</summary>
    public static string SavedMessage(int windows) => $"Saved layout with {windows} window{(windows == 1 ? "" : "s")}";
}

/// <summary>One visible top-level window as the capture found it.</summary>
/// <param name="AppId">The app id (AUMID, else the lower-case exe name).</param>
/// <param name="Frame">The window's frame in desktop coordinates.</param>
/// <param name="IsMinimized">Whether it is minimized (left out).</param>
public readonly record struct CapturedWindow(string AppId, WindowRect Frame, bool IsMinimized = false);

/// <summary>Turns a capture into the draft the core saves.</summary>
public static class WindowLayoutCapture
{
    /// <summary>The draft for <paramref name="windows"/> on <paramref name="screens"/>, or null when nothing is left to
    /// save: minimized, empty and Flash's own windows are dropped.</summary>
    public static WindowLayoutDraft? Draft(string name, IReadOnlyList<WindowScreen> screens, IEnumerable<CapturedWindow> windows, string? ownAppId)
    {
        ArgumentNullException.ThrowIfNull(screens);
        ArgumentNullException.ThrowIfNull(windows);
        var kept = windows
            .Where(w => !w.IsMinimized && w.AppId.Length > 0 && w.Frame.Width > 0 && w.Frame.Height > 0
                && (ownAppId is null || !string.Equals(w.AppId, ownAppId, StringComparison.OrdinalIgnoreCase)))
            .Select(w => new WindowLayoutDraftWindow(w.AppId, w.Frame))
            .ToList();
        return kept.Count == 0 || screens.Count == 0 ? null : new WindowLayoutDraft(name, screens, kept);
    }
}
