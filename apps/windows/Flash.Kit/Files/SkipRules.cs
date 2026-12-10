namespace Flash.Kit.Files;

/// <summary>
/// Which folders the core's walk never enters, read from the core's own settings: the app watches
/// exactly what the walk enters, so these are the walk's rules and nothing of the app's.
/// </summary>
/// <param name="Names">Folder names compared ignoring ASCII case only.</param>
/// <param name="SkipHidden">Folders whose name starts with a dot are skipped too.</param>
public sealed record SkipRules(IReadOnlyList<string> Names, bool SkipHidden)
{
    /// <summary>Folder extensions the walk lists as leaves and never enters (macOS documents and apps).</summary>
    public static readonly IReadOnlyList<string> PackageExtensions =
    [
        "app", "bundle", "framework", "plugin", "kext", "xpc", "appex", "photoslibrary", "musiclibrary", "tvlibrary",
        "xcodeproj", "xcworkspace", "playground", "rtfd", "pages", "numbers", "key", "scptd", "pkg", "mpkg",
    ];

    /// <summary>The core's settings fragments for <c>files.skip</c> and <c>files.skip_hidden</c>; a fragment
    /// that cannot be read leaves that part empty (no names; dot-folders skipped, the core's default).</summary>
    public static SkipRules FromSettings(string? skip, string? skipHidden) => new(
        skip is not null && Settings.Toml.StringArray(skip) is { } names ? names : [],
        skipHidden is null || Settings.Toml.Bool(skipHidden) != false);

    /// <summary>A folder with this name is never entered: a skip name, or a dot-folder when hidden ones are skipped.</summary>
    public bool SkipsDir(string name) =>
        (SkipHidden && name.StartsWith('.')) || Names.Any(n => EqualsIgnoringAsciiCase(n, name));

    /// <summary>The walk enters a folder with this name: not skipped and not a package leaf.</summary>
    public bool Enters(string name) => !SkipsDir(name) && !IsPackage(name);

    /// <summary>A folder with this name is a package leaf: its extension (after the last dot of a name
    /// that does not start with its only dot) is one of <see cref="PackageExtensions"/>, ASCII case ignored.</summary>
    public static bool IsPackage(string name)
    {
        var dot = name.LastIndexOf('.');
        if (dot <= 0)
        {
            return false;
        }
        var extension = name[(dot + 1)..];
        return PackageExtensions.Any(p => EqualsIgnoringAsciiCase(p, extension));
    }

    // Letters outside ASCII must match exactly, as the core compares them.
    internal static bool EqualsIgnoringAsciiCase(string a, string b)
    {
        if (a.Length != b.Length)
        {
            return false;
        }
        for (var i = 0; i < a.Length; i++)
        {
            var x = a[i];
            var y = b[i];
            if (x != y && !(char.IsAscii(x) && char.IsAscii(y) && char.ToLowerInvariant(x) == char.ToLowerInvariant(y)))
            {
                return false;
            }
        }
        return true;
    }
}
