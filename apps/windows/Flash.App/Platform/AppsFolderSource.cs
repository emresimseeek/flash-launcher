using System.Runtime.InteropServices;
using Flash.Kit.Apps;
using Windows.ApplicationModel;
using Windows.Management.Deployment;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;

namespace Flash.App.Platform;

/// <summary>The user's packages by family name: when each was installed or updated, and its version.</summary>
internal sealed record PackageIndex(IReadOnlyDictionary<string, (long ModifiedMs, string Version)> Families, int Count)
{
    /// <summary>
    /// Every package of the current user (an empty user id means the caller's own). Null when the call is
    /// refused, which leaves packaged apps recognised by the shape of their id.
    /// </summary>
    public static PackageIndex? Read()
    {
        try
        {
            var packages = new PackageManager().FindPackagesForUser(string.Empty).ToList();
            var families = packages.GroupBy(p => p.Id.FamilyName, StringComparer.OrdinalIgnoreCase)
                .ToDictionary(g => g.Key, Newest, StringComparer.OrdinalIgnoreCase);
            return new PackageIndex(families, packages.Count);
        }
        catch (Exception e) when (e is UnauthorizedAccessException or COMException)
        {
            Flash.Kit.Support.AppLog.Warn($"package list refused hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <summary>
    /// The newest of a family's packages (main, framework, resources alike): install or update time in
    /// ms and its version text. The full scan and the per-family read both take it from here, so a
    /// patched entry and the next full scan agree. Ties go to the higher version, so the answer does
    /// not depend on the order the package list gives.
    /// </summary>
    internal static (long ModifiedMs, string Version) Newest(IEnumerable<Package> family)
    {
        var newest = family.Select(p => (Ms: p.InstalledDate.ToUnixTimeMilliseconds(), V: p.Id.Version))
            .MaxBy(p => (p.Ms, p.V.Major, p.V.Minor, p.V.Build, p.V.Revision));
        var v = newest.V;
        return (newest.Ms, $"{v.Major}.{v.Minor}.{v.Build}.{v.Revision}");
    }
}

/// <summary>
/// The shell's own app list (the virtual Apps folder): one item per app with its app id and localized
/// name, covering packaged and classic apps alike.
/// </summary>
internal sealed unsafe class AppsFolderSource(Func<PackageIndex?> packages) : IAppSource
{
    private const int Batch = 64;

    // Split by shell call, because the enumeration is over its budget and the split shows which call to
    // replace: the folder's Next, the id and name, the write time, the link target.
    private static readonly long[] _phases = new long[4];

    /// <summary>The last scan's time per phase, in milliseconds, and resets the counters.</summary>
    public static string TakePhases()
    {
        var text = string.Join('/', _phases.Select(p => (p * 1000.0 / System.Diagnostics.Stopwatch.Frequency).ToString("F1", System.Globalization.CultureInfo.InvariantCulture)));
        Array.Clear(_phases);
        return text;
    }

    /// <summary>Whether the last scan could tell packaged apps by family name (the user's package list).</summary>
    public bool FamilyRoute { get; private set; }

    /// <summary>Items whose write time could not be read in the last scan.</summary>
    public int WithoutTime { get; private set; }

    /// <summary>Of those, the ones whose icon version came from their target file's write time.</summary>
    public int VersionByTarget { get; private set; }

    /// <summary>The last scan's package-list read and shell enumeration, in milliseconds.</summary>
    public (double Packages, double Shell) LastMs { get; private set; }

    private PackageIndex? _index;
    private int _packagesChanged;

    /// <summary>A package was installed, updated or removed: the next scan reads the package list again.</summary>
    public void PackagesChanged() => Interlocked.Exchange(ref _packagesChanged, 1);

    /// <summary>How many packages the last package-list read returned (-1 when refused).</summary>
    public int Packages { get; private set; }

    public AppScan Scan(CancellationToken cancel)
    {
        var watch = System.Diagnostics.Stopwatch.StartNew();
        // The package list changes only with a package event, and reading it costs as much as the shell
        // enumeration itself, so it is read again only after one.
        if (_index is null || Interlocked.Exchange(ref _packagesChanged, 0) == 1)
        {
            _index = packages();
        }
        var index = _index;
        Packages = index?.Count ?? -1;
        var packagesMs = watch.Elapsed.TotalMilliseconds;
        try
        {
            return Enumerate(index, cancel);
        }
        finally
        {
            LastMs = (packagesMs, watch.Elapsed.TotalMilliseconds - packagesMs);
        }
    }

    private AppScan Enumerate(PackageIndex? index, CancellationToken cancel)
    {
        FamilyRoute = index is not null;
        IReadOnlySet<string>? families = index is null ? null : new HashSet<string>(index.Families.Keys, StringComparer.OrdinalIgnoreCase);
        IShellItem* folder = null;
        IEnumShellItems* items = null;
        try
        {
            var folderId = PInvoke.FOLDERID_AppsFolder;
            var itemIid = IShellItem.IID_Guid;
            var hr = PInvoke.SHGetKnownFolderItem(&folderId, KNOWN_FOLDER_FLAG.KF_FLAG_DEFAULT, HANDLE.Null, &itemIid, (void**)&folder);
            if (hr.Failed)
            {
                return new AppScan.Failed(hr.Value);
            }
            var enumIid = IEnumShellItems.IID_Guid;
            var handler = PInvoke.BHID_EnumItems;
            hr = folder->BindToHandler(null, &handler, &enumIid, (void**)&items);
            if (hr.Failed)
            {
                return new AppScan.Failed(hr.Value);
            }
            var entries = new List<AppEntry>();
            var skipped = 0;
            var withoutTime = 0;
            var byTarget = 0;
            var batch = stackalloc IShellItem*[Batch];
            while (!cancel.IsCancellationRequested)
            {
                uint fetched = 0;
                // S_FALSE (fewer than asked) is a success: the end of the list.
                var t = System.Diagnostics.Stopwatch.GetTimestamp();
                hr = items->Next(Batch, batch, &fetched);
                _phases[0] += System.Diagnostics.Stopwatch.GetTimestamp() - t;
                if (hr.Failed)
                {
                    return new AppScan.Failed(hr.Value);
                }
                for (var i = 0; i < fetched; i++)
                {
                    var entry = Read(batch[i], families, index, ref withoutTime, ref byTarget);
                    batch[i]->Release();
                    if (entry is null)
                    {
                        skipped++;
                    }
                    else
                    {
                        entries.Add(entry);
                    }
                }
                if (fetched < Batch)
                {
                    break;
                }
            }
            WithoutTime = withoutTime;
            VersionByTarget = byTarget;
            return new AppScan.Done(entries, skipped);
        }
        finally
        {
            if (items is not null)
            {
                items->Release();
            }
            if (folder is not null)
            {
                folder->Release();
            }
        }
    }

    private static AppEntry? Read(IShellItem* item, IReadOnlySet<string>? families, PackageIndex? index, ref int withoutTime, ref int byTarget)
    {
        IShellItem2* item2 = null;
        var iid = IShellItem2.IID_Guid;
        if (item->QueryInterface(&iid, (void**)&item2).Failed)
        {
            return null;
        }
        try
        {
            var t = System.Diagnostics.Stopwatch.GetTimestamp();
            var id = Text(item2, PInvoke.PKEY_AppUserModel_ID);
            var name = Text(item2, PInvoke.PKEY_ItemNameDisplay);
            _phases[1] += System.Diagnostics.Stopwatch.GetTimestamp() - t;
            if (string.IsNullOrEmpty(id) || string.IsNullOrEmpty(name))
            {
                return null;
            }
            var kind = AppKinds.Classify(id, families);
            if (kind == AppKind.Packaged)
            {
                var bang = id.IndexOf('!', StringComparison.Ordinal);
                if (index is not null && index.Families.TryGetValue(id[..bang], out var package))
                {
                    return new AppEntry(id, name, kind, null, package.ModifiedMs, package.Version);
                }
            }
            t = System.Diagnostics.Stopwatch.GetTimestamp();
            var modified = WriteTime(item2);
            _phases[2] += System.Diagnostics.Stopwatch.GetTimestamp() - t;
            t = System.Diagnostics.Stopwatch.GetTimestamp();
            if (modified == 0)
            {
                withoutTime++;
            }
            var target = kind == AppKind.Classic ? Text(item2, PInvoke.PKEY_Link_TargetParsingPath) : null;
            _phases[3] += System.Diagnostics.Stopwatch.GetTimestamp() - t;
            if (string.IsNullOrEmpty(target))
            {
                target = null;
            }
            var version = modified != 0 ? modified.ToString(System.Globalization.CultureInfo.InvariantCulture) : TargetVersion(target);
            if (modified == 0 && version != AppEntry.UnknownIconVersion)
            {
                byTarget++;
            }
            return new AppEntry(id, name, kind, target, modified, version);
        }
        finally
        {
            item2->Release();
        }
    }

    // A property the item does not have is a failure, not an exception worth reporting.
    private static string? Text(IShellItem2* item, PROPERTYKEY key)
    {
        PWSTR value = default;
        try
        {
            return item->GetString(&key, &value).Succeeded && value.Value is not null ? value.ToString() : null;
        }
        finally
        {
            if (value.Value is not null)
            {
                PInvoke.CoTaskMemFree(value.Value);
            }
        }
    }

    // The shell has no write time for classic items. A desktop app's icon lives in its program file, so
    // that file's write time stands in for the icon version; the "t" keeps it apart from a link time.
    private static string TargetVersion(string? target)
    {
        if (target is null)
        {
            return AppEntry.UnknownIconVersion;
        }
        try
        {
            var time = File.GetLastWriteTimeUtc(target);
            // A file that does not exist reads as the first moment of 1601.
            return time.Year <= 1601 ? AppEntry.UnknownIconVersion
                : "t" + new DateTimeOffset(time).ToUnixTimeMilliseconds().ToString(System.Globalization.CultureInfo.InvariantCulture);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
        {
            return AppEntry.UnknownIconVersion;
        }
    }

    // A missing write time is an answer, not a failure: the entry is kept and its time counts as unknown.
    private static long WriteTime(IShellItem2* item)
    {
        var key = PInvoke.PKEY_DateModified;
        System.Runtime.InteropServices.ComTypes.FILETIME time;
        if (item->GetFileTime(&key, &time).Failed)
        {
            return 0;
        }
        var ticks = ((long)(uint)time.dwHighDateTime << 32) | (uint)time.dwLowDateTime;
        return ticks == 0 ? 0 : DateTimeOffset.FromFileTime(ticks).ToUnixTimeMilliseconds();
    }
}
