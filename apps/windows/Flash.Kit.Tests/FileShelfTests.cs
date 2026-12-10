using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.FileShelf;

namespace Flash.Kit.Tests;

public sealed class FileShelfTests
{
    private static Func<string, FileShelfProbeResult> FakeProbe(
        Dictionary<string, (ulong Size, bool IsDir)> files) =>
        path => files.TryGetValue(path, out var info)
            ? new FileShelfProbeResult(Exists: true, ByteSize: info.Size, IsDirectory: info.IsDir)
            : new FileShelfProbeResult(Exists: false, ByteSize: 0UL, IsDirectory: false);

    [Fact]
    public void NormalizePath_TrimsQuotesAndTrailingSeparators()
    {
        var tempDir = Path.GetTempPath().TrimEnd(Path.DirectorySeparatorChar);
        var quoted = $"  \"{tempDir}{Path.DirectorySeparatorChar}\"  ";

        var normalized = FileShelfModel.NormalizePath(quoted);

        Assert.Equal(Path.GetFullPath(tempDir), normalized);
        Assert.Null(FileShelfModel.NormalizePath("   "));
        Assert.Null(FileShelfModel.NormalizePath("\"\""));
        Assert.Null(FileShelfModel.NormalizePath(null));
    }

    [Fact]
    public void Add_DeduplicatesCaseInsensitivelyOnWindows()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var pathA = Path.Combine(root, "FlashShelf", "Report.pdf");
        var pathB = Path.Combine(root, "flashshelf", "REPORT.PDF");
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase)
        {
            [pathA] = (2048UL, false),
        };
        var model = new FileShelfModel();

        var result = model.Add(new[] { pathA, pathB }, FakeProbe(files));

        Assert.Equal(1, result.AddedCount);
        Assert.Equal(1, result.DuplicateCount);
        Assert.Equal(0, result.DroppedByCapCount);
        Assert.Equal(0, result.MissingCount);
        Assert.Equal(1, model.Count);
        Assert.Equal("Report.pdf", model.Items[0].DisplayName);
        Assert.Equal("2.0 KB", model.Items[0].FormattedSize);
    }

    [Fact]
    public void Add_EnforcesMaxCount64()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase);
        var paths = new List<string>();
        for (var i = 0; i < 70; i++)
        {
            var path = Path.Combine(root, $"shelf_{i:D2}.txt");
            files[path] = (100UL, false);
            paths.Add(path);
        }

        var model = new FileShelfModel();
        var result = model.Add(paths, FakeProbe(files));

        Assert.Equal(FileShelfMetrics.MaxCount, model.MaxCount);
        Assert.Equal(64, model.Count);
        Assert.Equal(64, result.AddedCount);
        Assert.Equal(6, result.DroppedByCapCount);
        Assert.Equal(0, result.DuplicateCount);
        Assert.Equal(0, result.MissingCount);
    }

    [Fact]
    public void Add_SkipsMissingFilesAndCountsDirectoriesWithoutBytes()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var file = Path.Combine(root, "doc.txt");
        var folder = Path.Combine(root, "assets");
        var missing = Path.Combine(root, "gone.txt");
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase)
        {
            [file] = (1_572_864UL, false),
            [folder] = (999_999UL, true),
        };

        var model = new FileShelfModel();
        var result = model.Add(new[] { file, folder, missing }, FakeProbe(files));

        Assert.Equal(2, result.AddedCount);
        Assert.Equal(1, result.MissingCount);
        Assert.Equal(1_572_864UL, model.TotalBytes);
        Assert.Equal("Folder", model.Items[1].FormattedSize);
        Assert.Equal("2 items \u00B7 1.5 MB", model.FormatSummary());
    }

    [Fact]
    public void RemoveAndClear_UpdateStateCleanly()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var p1 = Path.Combine(root, "a.txt");
        var p2 = Path.Combine(root, "b.txt");
        var p3 = Path.Combine(root, "c.txt");
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase)
        {
            [p1] = (10UL, false),
            [p2] = (20UL, false),
            [p3] = (30UL, false),
        };

        var model = new FileShelfModel();
        _ = model.Add(new[] { p1, p2, p3 }, FakeProbe(files));

        Assert.True(model.Remove(model.Items[1].Id));
        Assert.False(model.Remove(Guid.NewGuid()));
        Assert.Equal(2, model.Count);
        Assert.Equal(new[] { p1, p3 }, model.PathsFor());

        Assert.Equal(1, model.RemoveIndices(new[] { 0, 99 }));
        Assert.Equal(new[] { p3 }, model.PathsFor());

        Assert.Equal(1, model.Clear());
        Assert.True(model.IsEmpty);
        Assert.Equal("Empty", model.FormatSummary());
    }

    [Fact]
    public void PruneMissing_DropsDeletedEntriesOnly()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var keep = Path.Combine(root, "keep.txt");
        var gone = Path.Combine(root, "gone.txt");
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase)
        {
            [keep] = (512UL, false),
            [gone] = (512UL, false),
        };

        var model = new FileShelfModel();
        _ = model.Add(new[] { keep, gone }, FakeProbe(files));

        var pruned = model.PruneMissing(path => string.Equals(path, keep, StringComparison.OrdinalIgnoreCase));

        Assert.Equal(1, pruned);
        Assert.Equal(1, model.Count);
        Assert.Equal("1 item \u00B7 512 B", model.FormatSummary());
    }

    [Fact]
    public void JoinedPaths_UsesSelectionWhenProvidedOrAllWhenEmpty()
    {
        var root = Path.GetFullPath(Path.GetTempPath()).TrimEnd(Path.DirectorySeparatorChar);
        var p1 = Path.Combine(root, "one.txt");
        var p2 = Path.Combine(root, "two.txt");
        var files = new Dictionary<string, (ulong, bool)>(StringComparer.OrdinalIgnoreCase)
        {
            [p1] = (1UL, false),
            [p2] = (2UL, false),
        };

        var model = new FileShelfModel();
        _ = model.Add(new[] { p1, p2 }, FakeProbe(files));

        Assert.Equal($"{p1}\n{p2}", model.JoinedPaths());
        Assert.Equal(p2, model.JoinedPaths(new[] { 1 }));
    }

    [Fact]
    public void FormatBytes_FormatsAllUnits()
    {
        Assert.Equal("0 B", FileShelfModel.FormatBytes(0UL));
        Assert.Equal("512 B", FileShelfModel.FormatBytes(512UL));
        Assert.Equal("1.5 KB", FileShelfModel.FormatBytes(1536UL));
        Assert.Equal("2.0 MB", FileShelfModel.FormatBytes(2UL * 1024UL * 1024UL));
        Assert.Equal("1.5 GB", FileShelfModel.FormatBytes(1_610_612_736UL));
    }

    [Fact]
    public void InitialBounds_DocksNearRightEdgeInsideWorkArea()
    {
        var work = new FileShelfBounds(0, 0, 1920, 1040);
        var bounds = FileShelfModel.InitialBounds(work, scale: 1.0);

        Assert.Equal(340, bounds.Width);
        Assert.Equal(400, bounds.Height);
        Assert.Equal(1920 - 340 - 24, bounds.X);
        Assert.True(bounds.Y >= work.Y && bounds.Y + bounds.Height <= work.Y + work.Height);
    }

    [Fact]
    public void FileShelfAction_MatchesEligibleFileRowsOnly()
    {
        var action = FileShelfAction.CreateRowAction();
        Assert.True(FileShelfAction.IsMatch(action));
        Assert.Equal("Add to File Shelf", action.Title);

        var rooted = Path.Combine(Path.GetTempPath(), "sample.txt");
        Assert.True(FileShelfAction.IsEligibleFileRow(RecordKinds.File, SearchScope.Root, rooted));
        Assert.True(FileShelfAction.IsEligibleFileRow(RecordKinds.Folder, SearchScope.Root, rooted));
        Assert.True(FileShelfAction.IsEligibleFileRow(RecordKinds.Screenshot, SearchScope.Screenshots, rooted));
        Assert.True(FileShelfAction.IsEligibleFileRow(RecordKinds.PluginItem, SearchScope.Downloads, rooted));

        Assert.False(FileShelfAction.IsEligibleFileRow(RecordKinds.File, SearchScope.Files, "relative/path.txt"));
        Assert.False(FileShelfAction.IsEligibleFileRow(RecordKinds.Command, SearchScope.Root, rooted));
        Assert.False(FileShelfAction.IsEligibleFileRow(RecordKinds.App, SearchScope.Root, ""));
    }
}
