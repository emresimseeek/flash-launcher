using System.Diagnostics;
using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Files;

namespace Flash.Kit.Tests;

/// <summary>The app's own OS pieces of the watch path on real scratch folders: the listing and its link
/// test, gone against unreachable, long paths, long names, and one change through the whole path.</summary>
public sealed class RealFolderTests
{
    private const char Sep = (char)92;

    private static void Junction(string link, string target)
    {
        using var process = Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{link}\" \"{target}\"")
        {
            CreateNoWindow = true,
            UseShellExecute = false,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
        })!;
        process.WaitForExit(10_000);
        Assert.True(Directory.Exists(link), "the scratch junction was not made");
    }

    // The framework's recursive delete treats a junction as a volume mount point and is refused for a
    // standard user, so the scratch junctions go first, each as the plain folder entry it is.
    private static void DropJunctions(string root)
    {
        foreach (var link in Directory.EnumerateDirectories(root).Where(d => new DirectoryInfo(d).LinkTarget is not null))
        {
            Directory.Delete(link);
        }
    }

    private static string FreeDrive() =>
        Enumerable.Range('D', 'Z' - 'D' + 1).Select(c => $"{(char)c}:{Sep}").First(d => !Directory.Exists(d) && !DriveInfo.GetDrives().Any(x => x.Name == d));

    [Fact]
    public void TheListingTellsJunctionsFromFoldersWithoutOpeningThem()
    {
        using var scratch = new Scratch("listing");
        var root = Path.Combine(scratch.Path, "root");
        Directory.CreateDirectory(Path.Combine(root, "a"));
        Directory.CreateDirectory(Path.Combine(root, "b"));
        File.WriteAllBytes(Path.Combine(root, "file.txt"), []);
        Junction(Path.Combine(root, "j"), Path.Combine(root, "a"));
        var fs = new VolumeInfo();
        var listed = fs.Folders(root, out var error);
        Assert.NotNull(listed);
        Assert.Equal(0, error);
        Assert.Equal(["a", "b", "j"], listed!.Select(e => e.Name).Order(StringComparer.Ordinal));
        Assert.True(listed.Single(e => e.Name == "j").IsLink);
        Assert.False(listed.Single(e => e.Name == "a").IsLink);
        Assert.True(fs.Entry(Path.Combine(root, "j"))!.Value.IsLink);
        Assert.False(fs.Entry(Path.Combine(root, "file.txt"))!.Value.IsDirectory);
        Assert.Null(fs.Entry(Path.Combine(root, "missing")));
        Assert.Null(fs.Folders(Path.Combine(root, "missing"), out error));
        Assert.NotEqual(0, error);
        var plan = WatchPlan.Build(new RootSet([root], 0, 0), new SkipRules([], true), f => fs.Folders(f, out _), r => r);
        Assert.Equal(["a", "b"], plan.Watches.Where(w => !w.IsRoot).Select(w => w.Child!).Order(StringComparer.Ordinal));
        DropJunctions(root);
    }

    [Fact]
    public void GoneAndUnreachableAreToldApartByTheVolume()
    {
        using var scratch = new Scratch("reach");
        var child = Path.Combine(scratch.Path, "child");
        Directory.CreateDirectory(child);
        var fs = new VolumeInfo();
        Assert.Equal(Reach.Present, fs.Reach(child));
        Directory.Delete(child);
        Assert.Equal(Reach.Gone, fs.Reach(child));
        Assert.Equal(Reach.Unreachable, fs.Reach(FreeDrive() + "flfx"));
        Assert.Equal(VolumeKind.Fixed, fs.Volume(scratch.Path));
        Assert.Equal(VolumeKind.Network, fs.Volume($"{Sep}{Sep}server{Sep}share{Sep}x"));
    }

    [Fact]
    public void LongPathsAreListedAndExpandedWithoutTheAddedPrefix()
    {
        using var scratch = new Scratch("long");
        var deep = scratch.Path;
        while (deep.Length < FilePaths.VerbatimFrom + 40)
        {
            deep = Path.Combine(deep, new string('d', 30));
        }
        Directory.CreateDirectory(Path.Combine(deep, "inner"));
        var fs = new VolumeInfo();
        Assert.Equal(["inner"], fs.Folders(deep, out _)!.Select(e => e.Name));
        Assert.Equal(Reach.Present, fs.Reach(deep));
        var names = new LongNames();
        Assert.Equal(deep, names.Expand(deep), StringComparer.OrdinalIgnoreCase);
        Assert.Null(names.Expand(Path.Combine(deep, "missing")));
    }

    [Fact]
    public void OneChangeGoesThroughTheWholePath()
    {
        using var scratch = new Scratch("whole");
        var root = Path.Combine(scratch.Path, "root");
        Directory.CreateDirectory(Path.Combine(root, "a"));
        Junction(Path.Combine(root, "j"), Path.Combine(root, "a"));
        using var loop = new WorkLoop("test files", _ => { });
        var sent = new List<FileChange>();
        var path = new FolderWatchPath(loop, new FolderWatchers(), new VolumeInfo(), new LongNames(), [], batch =>
        {
            lock (sent)
            {
                sent.AddRange(batch);
            }
            return 0;
        }, _ => { }, _ => { }, run => run());
        using var started = new ManualResetEventSlim();
        path.Start(new RootSet([root], 0, 0), new SkipRules([], true), started.Set);
        Assert.True(started.Wait(TimeSpan.FromSeconds(10), TestContext.Current.CancellationToken));
        File.WriteAllBytes(Path.Combine(root, "a", "flfxwhole.txt"), []);
        var watch = Stopwatch.StartNew();
        while (watch.Elapsed < TimeSpan.FromSeconds(5))
        {
            lock (sent)
            {
                if (sent.Count > 0)
                {
                    break;
                }
            }
            Thread.Sleep(20);
        }
        path.Stop();
        Assert.True(loop.Stop(TimeSpan.FromSeconds(2)));
        lock (sent)
        {
            Assert.Contains(new FileChange(FileChangeKind.Created, false, Path.Combine(root, "a", "flfxwhole.txt"), ""), sent);
            Assert.DoesNotContain(sent, c => c.Path.Contains($"{Sep}j{Sep}", StringComparison.Ordinal));
        }
        Assert.Equal(0, path.Running);
        DropJunctions(root);
    }
}
