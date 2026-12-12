using System.Globalization;

namespace Flash.Kit.Settings.Pages;

/// <summary>One retention window the Clipboard page offers.</summary>
/// <param name="Days">Days a clip is kept; 0 keeps every clip.</param>
/// <param name="Label">The picker's words for it.</param>
public sealed record RetentionChoice(int Days, string Label);

/// <summary>The <c>[clipboard_history]</c> part of the Clipboard page, as on the Mac: how long clips are kept,
/// encryption at rest, and the per-app auto-tags. Every write goes through the core, which validates it; a refused
/// write keeps the old value and shows the core's line under its control.</summary>
public sealed partial class ClipboardPageModel
{
    /// <summary>The retention windows the core accepts, in picker order; 0 keeps everything.</summary>
    public static IReadOnlyList<RetentionChoice> RetentionChoices { get; } =
    [
        new(1, "1 Day"), new(7, "7 Days"), new(30, "30 Days"), new(90, "90 Days"),
        new(180, "6 Months"), new(365, "1 Year"), new(0, "Unlimited"),
    ];

    /// <summary>The core's default retention.</summary>
    public const int DefaultRetentionDays = 90;

    /// <summary>The line under the encryption switch.</summary>
    public const string EncryptNote =
        "Encrypts clipboard text, metadata, and side files on disk using Windows Credential Manager. Disables disk-only full-text index while enabled.";

    /// <summary>The line above the auto-tag rules.</summary>
    public const string AppTagsNote = "Copies from these apps get the tags. Valid JSON copies are tagged json as well.";

    /// <summary>The line when a rule is added without an app id.</summary>
    public const string MissingAppIdText = "Enter an app id";

    /// <summary>The line when a rule is added without a tag.</summary>
    public const string MissingTagsText = "Enter at least one tag";

    /// <summary>The line when a retention outside <see cref="RetentionChoices"/> is picked.</summary>
    public const string UnknownRetentionText = "Choose one of the listed retention periods";

    /// <summary>The settings sections whose change reloads this page.</summary>
    public static IReadOnlyList<string> Sections { get; } = ["clipboard", "clipboard_history"];

    /// <summary>Days an unpinned clip is kept; 0 keeps every clip.</summary>
    public int RetentionDays { get; private set; } = DefaultRetentionDays;

    /// <summary>Whether clips are encrypted on disk.</summary>
    public bool EncryptAtRest { get; private set; }

    /// <summary>Per-app auto-tag rules (app id, comma-separated tags), sorted by app id.</summary>
    public IReadOnlyList<AppRule> AppTagRules { get; private set; } = [];

    /// <summary>The picker's words for <paramref name="days"/>; a hand-edited value outside the list reads as days.</summary>
    public static string RetentionLabel(int days) =>
        RetentionChoices.FirstOrDefault(c => c.Days == days)?.Label ?? $"{days.ToString(CultureInfo.InvariantCulture)} Days";

    /// <summary>Sets the retention window.</summary>
    public void SetRetentionDays(int days)
    {
        if (days == RetentionDays)
        {
            return;
        }
        if (!RetentionChoices.Any(c => c.Days == days))
        {
            SetError("retention", UnknownRetentionText);
            RaiseChanged();
            return;
        }
        _ = Write("retention", () => Core.SetSetting("clipboard_history.retention_days", days.ToString(CultureInfo.InvariantCulture)));
    }

    /// <summary>Turns encryption at rest on or off. The core rewrites every stored clip before it answers and refuses
    /// when the Credential Manager key cannot be read or made; the switch then stays where it was.</summary>
    public void SetEncryptAtRest(bool on)
    {
        if (on == EncryptAtRest)
        {
            return;
        }
        _ = Write("encrypt", () => Core.SetSetting("clipboard_history.encrypt_at_rest", on ? "true" : "false"));
    }

    /// <summary>Adds or replaces the rule for <paramref name="appId"/>; false keeps the fields with a line.</summary>
    public bool SetAppTagRule(string appId, string tags)
    {
        var id = appId.Trim();
        if (id.Length == 0)
        {
            SetError("appTags", MissingAppIdText);
            RaiseChanged();
            return false;
        }
        var normalized = NormalizedTags(tags);
        if (normalized.Length == 0)
        {
            SetError("appTags", MissingTagsText);
            RaiseChanged();
            return false;
        }
        // The core matches app ids case-insensitively, so a rule typed with other casing replaces the old one.
        var map = AppTagRules
            .Where(r => !string.Equals(r.AppId, id, StringComparison.OrdinalIgnoreCase))
            .ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        map[id] = normalized;
        return Write("appTags", () => Core.SetSetting("clipboard_history.app_tags", Toml.Map(map)));
    }

    /// <summary>Removes the rule for <paramref name="appId"/>.</summary>
    public void RemoveAppTagRule(string appId)
    {
        var map = AppTagRules
            .Where(r => !string.Equals(r.AppId, appId, StringComparison.Ordinal))
            .ToDictionary(r => r.AppId, r => r.Value, StringComparer.Ordinal);
        _ = Write("appTags", () => Core.SetSetting("clipboard_history.app_tags", Toml.Map(map)));
    }

    /// <summary><c>"code,  dev,,Code"</c> becomes <c>"code, dev"</c>: trimmed, empty parts dropped and
    /// case-insensitive duplicates removed, as the core matches tags.</summary>
    public static string NormalizedTags(string raw)
    {
        ArgumentNullException.ThrowIfNull(raw);
        var tags = new List<string>();
        foreach (var part in raw.Split(','))
        {
            var tag = part.Trim();
            if (tag.Length > 0 && !tags.Contains(tag, StringComparer.OrdinalIgnoreCase))
            {
                tags.Add(tag);
            }
        }
        return string.Join(", ", tags);
    }

    private void ReloadHistory()
    {
        RetentionDays = Read("clipboard_history.retention_days") is { } r && Toml.Int(r) is { } days and >= 0 and <= int.MaxValue
            ? (int)days
            : DefaultRetentionDays;
        EncryptAtRest = Read("clipboard_history.encrypt_at_rest") is { } e && Toml.Bool(e) == true;
        AppTagRules = (Read("clipboard_history.app_tags") is { } t ? Toml.StringMap(t) : null)?
            .Select(p => new AppRule(p.Key, p.Value))
            .OrderBy(r => r.AppId, StringComparer.OrdinalIgnoreCase)
            .ToList() ?? [];
    }
}
