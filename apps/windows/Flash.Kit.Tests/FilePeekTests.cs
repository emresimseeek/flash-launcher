using System.Text;
using Flash.Kit.FilePeek;

namespace Flash.Kit.Tests;

public sealed class FilePeekTests : IDisposable
{
    private readonly string _dir;

    public FilePeekTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-file-peek-{Guid.NewGuid():N}");
        Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            if (Directory.Exists(_dir))
            {
                Directory.Delete(_dir, recursive: true);
            }
        }
        catch (Exception)
        {
            // Best-effort temp cleanup.
        }
    }

    [Fact]
    public void ClassifyPath_IdentifiesAllSupportedCategories()
    {
        Assert.Equal(FilePeekKind.Image, FilePeekModel.ClassifyPath(@"C:\img\photo.png", isDirectory: false));
        Assert.Equal(FilePeekKind.Image, FilePeekModel.ClassifyPath(@"C:\img\banner.WEBP", isDirectory: false));
        Assert.Equal(FilePeekKind.TextCode, FilePeekModel.ClassifyPath(@"C:\code\main.rs", isDirectory: false));
        Assert.Equal(FilePeekKind.TextCode, FilePeekModel.ClassifyPath(@"C:\code\App.xaml", isDirectory: false));
        Assert.Equal(FilePeekKind.TextCode, FilePeekModel.ClassifyPath(@"C:\code\.env.example", isDirectory: false));
        Assert.Equal(FilePeekKind.Folder, FilePeekModel.ClassifyPath(@"C:\code", isDirectory: true));
        Assert.Equal(FilePeekKind.BinaryInfo, FilePeekModel.ClassifyPath(@"C:\bin\setup.exe", isDirectory: false));
        Assert.Equal(FilePeekKind.Archive, FilePeekModel.ClassifyPath(@"C:\bin\archive.zip", isDirectory: false));
        Assert.Equal(FilePeekKind.Pdf, FilePeekModel.ClassifyPath(@"C:\docs\Report.PDF", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\app\.env", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\app\.env.production", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\keys\server.pem", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\keys\tls.key", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\ssh\id_rsa", isDirectory: false));
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.ClassifyPath(@"C:\ssh\id_ed25519", isDirectory: false));
    }

    [Fact]
    public void Inspect_RedactsSensitiveFilesWithoutReadingSecrets()
    {
        var envPath = Path.Combine(_dir, ".env");
        File.WriteAllText(envPath, "API_SECRET=super-secret-token-123\n");

        var pemPath = Path.Combine(_dir, "private.pem");
        File.WriteAllText(pemPath, "-----BEGIN PRIVATE KEY-----\nSECRET\n");

        var envSnap = FilePeekModel.Inspect(envPath);
        Assert.Equal(FilePeekKind.SensitiveRedacted, envSnap.Kind);
        Assert.Equal(string.Empty, envSnap.TextContent);
        Assert.Contains("Protected", envSnap.SummaryBadge);
        Assert.NotEmpty(envSnap.NoticeMessage);

        var pemSnap = FilePeekModel.Inspect(pemPath);
        Assert.Equal(FilePeekKind.SensitiveRedacted, pemSnap.Kind);
        Assert.Equal(string.Empty, pemSnap.TextContent);
    }

    [Fact]
    public void Inspect_TruncatesLargeTextAndLineOverflow()
    {
        var largeBytesPath = Path.Combine(_dir, "big.log");
        File.WriteAllText(largeBytesPath, new string('a', FilePeekMetrics.MaxTextBytes + 4096));

        var byteSnap = FilePeekModel.Inspect(largeBytesPath);
        Assert.Equal(FilePeekKind.TextCode, byteSnap.Kind);
        Assert.True(byteSnap.Truncated);
        Assert.Equal(FilePeekMetrics.MaxTextBytes, byteSnap.TextContent.Length);
        Assert.Contains("Truncated", byteSnap.SummaryBadge);

        var manyLinesPath = Path.Combine(_dir, "many.cs");
        var sb = new StringBuilder();
        for (var i = 1; i <= 450; i++)
        {
            sb.Append("line ").Append(i).AppendLine();
        }
        File.WriteAllText(manyLinesPath, sb.ToString());

        var lineSnap = FilePeekModel.Inspect(manyLinesPath);
        Assert.Equal(FilePeekKind.TextCode, lineSnap.Kind);
        Assert.True(lineSnap.Truncated);
        Assert.Equal(FilePeekMetrics.MaxTextLines, lineSnap.LineCount);
        Assert.Equal(800, lineSnap.WordCount);
    }

    [Fact]
    public void Inspect_DetectsBinaryNulByteInsideTextExtension()
    {
        var fakeTxt = Path.Combine(_dir, "corrupt.txt");
        File.WriteAllBytes(fakeTxt, new byte[] { 0x48, 0x65, 0x6C, 0x00, 0x6F });

        var snap = FilePeekModel.Inspect(fakeTxt);
        Assert.Equal(FilePeekKind.BinaryInfo, snap.Kind);
        Assert.Equal(string.Empty, snap.TextContent);
        Assert.Contains("Binary", snap.NoticeMessage);
    }

    [Fact]
    public void Inspect_SummarizesFolderAndCapsPreviewEntriesAt20()
    {
        var sub = Path.Combine(_dir, "project");
        Directory.CreateDirectory(sub);
        for (var i = 0; i < 25; i++)
        {
            File.WriteAllText(Path.Combine(sub, $"file_{i:D2}.txt"), "hi");
        }

        var snap = FilePeekModel.Inspect(sub);
        Assert.Equal(FilePeekKind.Folder, snap.Kind);
        Assert.Equal(25, snap.FolderChildCount);
        Assert.False(snap.FolderCountTruncated);
        Assert.Equal(FilePeekMetrics.MaxFolderPreviewEntries, snap.FolderEntries.Count);
        Assert.Contains("25 items", snap.SummaryBadge);
    }

    [Fact]
    public void Inspect_HandlesMissingAndInvalidPathsSafely()
    {
        var missing = FilePeekModel.Inspect(Path.Combine(_dir, "does-not-exist.md"));
        Assert.Equal(FilePeekKind.Error, missing.Kind);
        Assert.Equal("Unavailable", missing.SummaryBadge);

        var blank = FilePeekModel.Inspect("   ");
        Assert.Equal(FilePeekKind.Error, blank.Kind);
    }

    [Fact]
    public void CenteredBoundsAndActionMatch_WorkCleanly()
    {
        var work = new FilePeekBounds(0, 0, 1920, 1040);
        var bounds = FilePeekModel.CenteredBounds(work, scale: 1.0);
        Assert.Equal(720, bounds.Width);
        Assert.Equal(520, bounds.Height);
        Assert.Equal((1920 - 720) / 2, bounds.X);
        Assert.Equal((1040 - 520) / 2, bounds.Y);

        var action = FilePeekAction.CreateRowAction();
        Assert.True(FilePeekAction.IsMatch(action));
        Assert.Equal("Quick Peek", action.Title);
    }

    [Fact]
    public void IsOnlineOnly_FlagsCloudAndOfflinePlaceholders()
    {
        const FileAttributes recallOnOpen = (FileAttributes)0x00040000;
        const FileAttributes recallOnDataAccess = (FileAttributes)0x00400000;

        Assert.True(FilePeekModel.IsOnlineOnly(FileAttributes.Archive | recallOnDataAccess));
        Assert.True(FilePeekModel.IsOnlineOnly(FileAttributes.Directory | recallOnOpen));
        Assert.True(FilePeekModel.IsOnlineOnly(FileAttributes.Offline | FileAttributes.ReparsePoint));
        Assert.False(FilePeekModel.IsOnlineOnly(FileAttributes.Archive | FileAttributes.ReparsePoint));
        Assert.False(FilePeekModel.IsOnlineOnly(FileAttributes.Normal));
        // FileSystemInfo reports a vanished path as all bits set; that is not a placeholder.
        Assert.False(FilePeekModel.IsOnlineOnly((FileAttributes)(-1)));
    }

    [Fact]
    public void Inspect_ShowsOfflineFileFromMetadataWithoutOpeningIt()
    {
        var path = Path.Combine(_dir, "notes.txt");
        File.WriteAllText(path, "secret body that must not be read");
        File.SetAttributes(path, File.GetAttributes(path) | FileAttributes.Offline);
        try
        {
            // Held open with no sharing, so any attempt to read the bytes would fail and report an error.
            using (new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.None))
            {
                var snap = FilePeekModel.Inspect(path);
                Assert.Equal(FilePeekKind.OnlineOnly, snap.Kind);
                Assert.Equal(string.Empty, snap.TextContent);
                Assert.Equal("notes.txt", snap.FileName);
                Assert.Contains("Online", snap.SummaryBadge);
                Assert.Contains("download", snap.NoticeMessage);
            }
        }
        finally
        {
            File.SetAttributes(path, FileAttributes.Normal);
        }
    }

    [Fact]
    public void Inspect_ShowsOfflineImageWithoutAnImagePreview()
    {
        var path = Path.Combine(_dir, "photo.png");
        File.WriteAllBytes(path, [0x89, 0x50, 0x4E, 0x47]);
        File.SetAttributes(path, File.GetAttributes(path) | FileAttributes.Offline);
        try
        {
            var snap = FilePeekModel.Inspect(path);
            Assert.Equal(FilePeekKind.OnlineOnly, snap.Kind);
            Assert.Equal(".png", snap.Extension);
        }
        finally
        {
            File.SetAttributes(path, FileAttributes.Normal);
        }
    }

    [Fact]
    public void Inspect_KeepsSensitiveFilesRedactedEvenWhenOffline()
    {
        var path = Path.Combine(_dir, ".env");
        File.WriteAllText(path, "TOKEN=x");
        File.SetAttributes(path, File.GetAttributes(path) | FileAttributes.Offline);
        try
        {
            Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.Inspect(path).Kind);
        }
        finally
        {
            File.SetAttributes(path, FileAttributes.Normal);
        }
    }

    [Fact]
    public async Task Loader_DropsTheResultOfAReplacedPeek()
    {
        using var release = new ManualResetEventSlim();
        var loader = new FilePeekLoader(path =>
        {
            if (path == "slow")
            {
                release.Wait();
            }
            return FilePeekModel.Inspect(Path.Combine(_dir, path));
        });

        var slow = loader.InspectAsync("slow");
        var fast = await loader.InspectAsync("fast");
        release.Set();

        Assert.NotNull(fast);
        Assert.True(loader.IsCurrent(fast.Value.Ticket));
        Assert.Null(await slow);
    }

    [Fact]
    public async Task Loader_CancelDropsAPeekStillRunningAndStalesItsTicket()
    {
        using var release = new ManualResetEventSlim();
        var loader = new FilePeekLoader(path =>
        {
            release.Wait();
            return FilePeekModel.Inspect(path);
        });

        var pending = loader.InspectAsync(_dir);
        loader.Cancel();
        release.Set();
        Assert.Null(await pending);

        var done = await new FilePeekLoader().InspectAsync(_dir);
        Assert.NotNull(done);
        Assert.Equal(FilePeekKind.Folder, done.Value.Snapshot.Kind);
    }

    [Fact]
    public void ImageDecodeWidthAndPendingName_NeedNoDisk()
    {
        Assert.Equal(1440, FilePeekModel.ImageDecodeWidth(1440, 2.0));
        Assert.Equal(1080, FilePeekModel.ImageDecodeWidth(0, 1.5));
        Assert.Equal(720, FilePeekModel.ImageDecodeWidth(0, null));
        Assert.Equal(720, FilePeekModel.ImageDecodeWidth(-1, double.NaN));

        Assert.Equal("report.pdf", FilePeekModel.PendingName(@"\server\share\report.pdf"));
        Assert.Equal("project", FilePeekModel.PendingName(@"C:\code\project\"));
        Assert.Equal("File Peek", FilePeekModel.PendingName("   "));
        Assert.Equal("File Peek", FilePeekModel.PendingName(null));
    }
}
