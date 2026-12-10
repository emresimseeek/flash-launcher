using System.Runtime.InteropServices;

namespace Flash.Kit.Apps;

/// <summary>
/// A forward-only view of a package manifest's elements. The parser lives in the app (it is COM), so the
/// manifest rules here run against the same parser in the tests and in the app.
/// </summary>
public interface IManifestElements : IDisposable
{
    /// <summary>
    /// Moves to the next element; false at the end of the document. A document that is not well-formed,
    /// has a DTD or cannot be read throws <see cref="COMException"/> with the parser's HRESULT.
    /// </summary>
    bool Next();

    /// <summary>The current element's nesting depth; the root element is 0.</summary>
    int Depth { get; }

    /// <summary>Whether the current element has this local name, whatever its prefix or namespace.</summary>
    bool Is(string localName);

    /// <summary>The value of the current element's attribute with this name and no namespace; null when absent.</summary>
    string? Attribute(string name);
}

/// <summary>The two things the app list needs from a package's AppxManifest.xml: its listed apps and
/// where their display names come from.</summary>
public static class PackageManifest
{
    private const string ResourceScheme = "ms-resource:";

    /// <summary>
    /// Each listed app: Application/@Id and the DisplayName of the VisualElements directly under it, in
    /// manifest order, once per id. AppListEntry="none" is dropped, since Start does not list it although
    /// the id resolves. The document is read to its end, so a broken one fails as a whole and never as a
    /// partial list.
    /// </summary>
    public static IReadOnlyList<(string AppId, string DisplayName)> ListedApps(IManifestElements manifest)
    {
        var apps = new List<(string, string)>();
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        string? app = null;
        while (manifest.Next())
        {
            // By local name, so the uap: form and the older namespaces match alike.
            if (manifest.Depth <= 2)
            {
                // Any other element at the Application level ends the one before it, so a VisualElements
                // counts only under its own Application.
                app = manifest.Depth == 2 && manifest.Is("Application") ? manifest.Attribute("Id") : null;
            }
            else if (manifest.Depth == 3 && app is not null && manifest.Is("VisualElements"))
            {
                var listed = !string.Equals(manifest.Attribute("AppListEntry"), "none", StringComparison.OrdinalIgnoreCase);
                if (listed && manifest.Attribute("DisplayName") is { Length: > 0 } name && app.Length > 0 && seen.Add(app))
                {
                    apps.Add((app, name));
                }
                app = null;
            }
        }
        return apps;
    }

    /// <summary>
    /// One family's entries from its main package's manifest, or the family with a problem: Io (with the
    /// HRESULT) when the manifest cannot be opened or parsed, Name when a listed app's name does not
    /// resolve. <paramref name="resolve"/> takes one "@{...}" indirect string and gives null when it does
    /// not resolve. Never throws for a bad manifest, so the caller turns any problem into the full scan.
    /// </summary>
    public static FamilyRead Read(string family, Func<IManifestElements> open, string packageName, string packageFullName,
        long modifiedMs, string version, Func<string, string?> resolve)
    {
        IReadOnlyList<(string AppId, string DisplayName)> listed;
        try
        {
            using var manifest = open();
            listed = ListedApps(manifest);
        }
        catch (Exception e) when (e is COMException or IOException or UnauthorizedAccessException)
        {
            return new FamilyRead(family, [], FamilyProblem.Io, e.HResult);
        }
        var entries = new List<AppEntry>(listed.Count);
        foreach (var (appId, displayName) in listed)
        {
            if (Resolve(NameSources(displayName, packageName, packageFullName), resolve) is not { } name)
            {
                return new FamilyRead(family, [], FamilyProblem.Name);
            }
            entries.Add(new AppEntry($"{family}!{appId}", name, AppKind.Packaged, null, modifiedMs, version));
        }
        return new FamilyRead(family, entries);
    }

    /// <summary>
    /// The indirect strings to try, in order, for a DisplayName. A plain name is its own only candidate.
    /// An ms-resource name follows the launchers' order: "//..." as it is, "/..." under the package's own
    /// map, a key that names "resources" under the package, otherwise the Resources subtree first and
    /// the package root second. After those, the same paths with an empty authority ("///..."): some
    /// packages keep their strings in a resource map that is not named after the package, and only
    /// that form finds them. Each is wrapped in the "@{PackageFullName? resource}" form.
    /// </summary>
    public static IReadOnlyList<string> NameSources(string displayName, string packageName, string packageFullName)
    {
        if (!displayName.StartsWith(ResourceScheme, StringComparison.OrdinalIgnoreCase))
        {
            return [displayName];
        }
        var key = displayName[ResourceScheme.Length..];
        string[] resources = key.StartsWith("//", StringComparison.Ordinal) ? [ResourceScheme + key]
            : key.StartsWith('/') ? [$"{ResourceScheme}//{packageName}{key}", $"{ResourceScheme}//{key}"]
            : key.Contains("resources", StringComparison.OrdinalIgnoreCase) ? [$"{ResourceScheme}//{packageName}/{key}", $"{ResourceScheme}///{key}"]
            : [$"{ResourceScheme}//{packageName}/resources/{key}", $"{ResourceScheme}//{packageName}/{key}",
                $"{ResourceScheme}///resources/{key}", $"{ResourceScheme}///{key}"];
        return [.. resources.Select(r => $"@{{{packageFullName}? {r}}}")];
    }

    // The first candidate that resolves to a non-empty name; a plain name is its own answer, which is
    // what SHLoadIndirectString would copy back for it anyway.
    private static string? Resolve(IReadOnlyList<string> candidates, Func<string, string?> resolve)
    {
        foreach (var candidate in candidates)
        {
            if (!candidate.StartsWith('@'))
            {
                return candidate.Length > 0 ? candidate : null;
            }
            if (resolve(candidate) is { Length: > 0 } name)
            {
                return name;
            }
        }
        return null;
    }
}
