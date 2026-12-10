namespace Flash.Kit.Apps;

/// <summary>
/// Start-menu entries that are not apps: help and document links, uninstallers and documentation
/// shortcuts that installers drop next to the app. Each rule is one entry here; packaged apps are
/// never filtered, since their names come from their own manifests.
/// </summary>
public static class AppFilter
{
    private static readonly string[] _documentExtensions = [".chm", ".hlp", ".txt", ".rtf", ".pdf", ".htm", ".html", ".url"];
    private static readonly string[] _documentationNames = ["Read me", "Readme", "Help", "Documentation", "Website", "License"];

    /// <summary>One rule: its name for the drop counts, and the test.</summary>
    public sealed record Rule(string Name, Func<AppEntry, bool> Drops);

    /// <summary>Every rule, in the order they are tried.</summary>
    public static IReadOnlyList<Rule> Rules { get; } =
    [
        new("document", e => e.TargetPath is { } t && _documentExtensions.Contains(Path.GetExtension(t), StringComparer.OrdinalIgnoreCase)),
        new("uninstaller-target", e => e.TargetPath is { } t && Path.GetFileName(t).StartsWith("unins", StringComparison.OrdinalIgnoreCase)),
        new("uninstaller-name", e => e.Name.Contains("Uninstall", StringComparison.OrdinalIgnoreCase)),
        new("documentation", e => _documentationNames.Any(n => e.Name.StartsWith(n, StringComparison.OrdinalIgnoreCase))),
    ];

    /// <summary>The rule that drops <paramref name="entry"/>, or null when it is kept.</summary>
    public static Rule? DroppedBy(AppEntry entry)
    {
        if (entry.Kind == AppKind.Packaged)
        {
            return null;
        }
        foreach (var rule in Rules)
        {
            if (rule.Drops(entry))
            {
                return rule;
            }
        }
        return null;
    }
}
