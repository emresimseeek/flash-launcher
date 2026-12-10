namespace Flash.Kit.Support;

/// <summary>
/// Where Flash keeps its files. The package's own folders are read by the app (they need package
/// identity) and passed in, so this logic runs without a package.
/// </summary>
public sealed record DataPaths(string Data, string Cache)
{
    /// <summary>The log folder.</summary>
    public string Logs => Path.Combine(Data, "logs");

    /// <summary>The small UI state file (notes already shown), beside the icon cache.</summary>
    public string UiState => Path.Combine(Cache, "ui-state.json");

    /// <summary>The icon cache folder.</summary>
    public string Icons => Path.Combine(Cache, "icons");

    /// <summary>The PDF studio's working copies: a cache, since an unsaved edit is given up when the studio closes.</summary>
    public string PdfStudio => Path.Combine(Cache, "pdf-studio");

    /// <summary>The package folders, replaced by the launch switches when given.</summary>
    public static DataPaths Resolve(string packageLocal, string packageCache, LaunchSwitches switches) =>
        new(Path.GetFullPath(switches.DataDir ?? packageLocal), Path.GetFullPath(switches.CacheDir ?? packageCache));

    /// <summary>The single-instance key: one Flash per data folder, so a scratch folder and the real one
    /// never meet, and a second launch on the same folder hands over.</summary>
    public string InstanceKey => "flash:" + Data.ToLowerInvariant();
}
