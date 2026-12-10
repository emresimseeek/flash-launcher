using System.Runtime.InteropServices;
using Flash.Kit.Apps;
using Windows.ApplicationModel;
using Windows.Management.Deployment;
using Windows.Win32;

namespace Flash.App.Platform;

/// <summary>
/// Reads package families as they are now, the launchers' way: the family's packages from the package
/// list and the main package's AppxManifest.xml, with each listed app's name resolved from the
/// package's resources. Called on the catalog worker. Anything it cannot answer exactly comes back
/// as a problem for that family, never as a guessed entry.
/// </summary>
internal sealed unsafe class ManifestPackageSource : IPackageSource
{
    // The longest display name the manifest allows is 256 characters; the rest is room for a resolved
    // resource that is longer than its key.
    private const int NameBufferChars = 1024;

    public AppScan Read(IReadOnlyCollection<string>? families, CancellationToken cancel)
    {
        var manager = new PackageManager();
        var reads = new List<FamilyRead>();
        try
        {
            if (families is null)
            {
                // One listing for every family is cheaper than one lookup per family.
                foreach (var family in manager.FindPackagesForUser(string.Empty).GroupBy(p => p.Id.FamilyName, StringComparer.OrdinalIgnoreCase))
                {
                    if (cancel.IsCancellationRequested)
                    {
                        return new AppScan.TimedOut();
                    }
                    reads.Add(ReadFamily(family.Key, [.. family]));
                }
                return new AppScan.Packages(reads);
            }
            foreach (var family in families)
            {
                if (cancel.IsCancellationRequested)
                {
                    return new AppScan.TimedOut();
                }
                reads.Add(ReadFamily(family, [.. manager.FindPackagesForUser(string.Empty, family)]));
            }
            return new AppScan.Packages(reads);
        }
        catch (Exception e) when (e is UnauthorizedAccessException or COMException)
        {
            // Kind and number only, as for the full scan.
            return new AppScan.Failed(e.HResult);
        }
    }

    private static FamilyRead ReadFamily(string requested, List<Package> packages)
    {
        if (packages.Count == 0)
        {
            return new FamilyRead(requested, []);
        }
        try
        {
            // The spelling the package list gives, which is the one the AppsFolder ids carry.
            var family = packages[0].Id.FamilyName;
            var mains = packages.Where(p => !p.IsFramework && !p.IsResourcePackage && !p.IsBundle).ToList();
            if (mains.Count == 0)
            {
                // A framework or resource package lists no apps; a family of nothing else lists none.
                return packages.All(p => p.IsFramework || p.IsResourcePackage) ? new FamilyRead(family, []) : new FamilyRead(family, [], FamilyProblem.NoMain);
            }
            if (mains.Count > 1)
            {
                return new FamilyRead(family, [], FamilyProblem.SeveralMains);
            }
            var main = mains[0];
            if (!main.Status.VerifyIsOK())
            {
                return new FamilyRead(family, [], FamilyProblem.Status);
            }
            if (string.IsNullOrEmpty(main.InstalledPath))
            {
                return new FamilyRead(family, [], FamilyProblem.Io);
            }
            var (modified, version) = PackageIndex.Newest(packages);
            var manifest = Path.Combine(main.InstalledPath, "AppxManifest.xml");
            return PackageManifest.Read(family, () => XmlLiteManifest.Open(manifest), main.Id.Name, main.Id.FullName, modified, version, Resolve);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or COMException)
        {
            return new FamilyRead(requested, [], FamilyProblem.Io, e.HResult);
        }
    }

    // One "@{...}" indirect string through the package's resources; null when it does not resolve.
    private static string? Resolve(string source)
    {
        var buffer = stackalloc char[NameBufferChars];
        fixed (char* text = source)
        {
            return PInvoke.SHLoadIndirectString(text, buffer, NameBufferChars, null).Succeeded && buffer[0] != '\0' ? new string(buffer) : null;
        }
    }
}
