namespace Flash.Kit.Apps;

/// <summary>How an app is opened.</summary>
public enum AppKind
{
    /// <summary>A desktop app, opened through its shell item.</summary>
    Classic,
    /// <summary>A packaged app (or one that looks packaged), opened by app id activation.</summary>
    Packaged,
}

/// <summary>One app as the shell's app list reports it, before filtering.</summary>
/// <param name="Id">The app id (AUMID): the stable id, the launch value and the icon key.</param>
/// <param name="Name">The shell's localized display name.</param>
/// <param name="Kind">Packaged or classic.</param>
/// <param name="TargetPath">The link target's file path for a classic shortcut, or null.</param>
/// <param name="ModifiedMs">The rescan skip key: install or update time, or the shortcut's write time; 0 when unknown.</param>
/// <param name="IconVersion">Changes whenever the icon may have changed: the package version, or the shortcut time.</param>
public sealed record AppEntry(string Id, string Name, AppKind Kind, string? TargetPath, long ModifiedMs, string IconVersion)
{
    /// <summary>The icon version of an entry with no time to go by: its icon is checked again on every pass.</summary>
    public const string UnknownIconVersion = "0";

    /// <summary>Whether nothing tells when this entry's icon last changed.</summary>
    public bool IconVersionUnknown => IconVersion == UnknownIconVersion;
}

/// <summary>What one enumeration of the app list gave.</summary>
public abstract record AppScan
{
    /// <summary>The enumeration finished; <paramref name="SkippedWithoutId"/> items had no app id.</summary>
    public sealed record Done(IReadOnlyList<AppEntry> Entries, int SkippedWithoutId) : AppScan;

    /// <summary>A shell call failed with <paramref name="HResult"/>.</summary>
    public sealed record Failed(int HResult) : AppScan;

    /// <summary>The enumeration ran past its time box.</summary>
    public sealed record TimedOut : AppScan;

    /// <summary>Some package families read again; every other entry is unchanged.</summary>
    public sealed record Packages(IReadOnlyList<FamilyRead> Families) : AppScan;
}

/// <summary>Why a family could not be read exactly; None when its entries are what the shell lists.</summary>
public enum FamilyProblem
{
    /// <summary>Read exactly.</summary>
    None,
    /// <summary>The family has packages but none of them is a main package.</summary>
    NoMain,
    /// <summary>More than one main package: which one the shell lists is not known.</summary>
    SeveralMains,
    /// <summary>The main package is not in good condition, and what the shell lists for it is not known.</summary>
    Status,
    /// <summary>A listed app's display name did not resolve.</summary>
    Name,
    /// <summary>The package or its manifest could not be read.</summary>
    Io,
}

/// <summary>One package family as it is now: its listed apps (none when the family is gone), or the
/// reason it could not be read, with no entries.</summary>
/// <param name="FamilyName">The family as the package list spells it (the request's spelling when it is gone).</param>
/// <param name="Entries">Its listed apps, as packaged entries.</param>
/// <param name="Problem">Why it could not be read exactly.</param>
/// <param name="HResult">The error number behind <see cref="FamilyProblem.Io"/>, or 0.</param>
public sealed record FamilyRead(string FamilyName, IReadOnlyList<AppEntry> Entries, FamilyProblem Problem = FamilyProblem.None, int HResult = 0);

/// <summary>Enumerates the installed apps once. Called on the catalog worker, never on the UI thread.</summary>
public interface IAppSource
{
    /// <summary>One full enumeration; a failure is a result, never an exception.</summary>
    AppScan Scan(CancellationToken cancel);
}

/// <summary>Reads named package families again. Runs on the catalog worker, like <see cref="IAppSource"/>.</summary>
public interface IPackageSource
{
    /// <summary>Packages with one FamilyRead per family (each with its own outcome); Failed only when
    /// the package list itself cannot be read. Null families means every family of the user.</summary>
    AppScan Read(IReadOnlyCollection<string>? families, CancellationToken cancel);
}

/// <summary>Opens one app. Each call returns an HRESULT or Win32 error (0 when it worked).</summary>
public interface IAppLauncher
{
    /// <summary>Activates a packaged app by its app id.</summary>
    int ActivatePackaged(string id);

    /// <summary>Opens an app through its shell item in the app list.</summary>
    int OpenThroughShell(string id);
}

/// <summary>Tells packaged app ids from classic ones.</summary>
public static class AppKinds
{
    /// <summary>
    /// A packaged app id is the package family name, "!", and the app's id. With the user's family names
    /// known, only an id whose prefix is one of them is packaged; without them, any id with "!" is taken as
    /// packaged and a failed activation retries it as classic.
    /// </summary>
    public static AppKind Classify(string id, IReadOnlySet<string>? families)
    {
        var bang = id.IndexOf('!', StringComparison.Ordinal);
        if (bang <= 0)
        {
            return AppKind.Classic;
        }
        return families is null || families.Contains(id[..bang]) ? AppKind.Packaged : AppKind.Classic;
    }
}
