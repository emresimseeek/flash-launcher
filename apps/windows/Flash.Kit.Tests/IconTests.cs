using Flash.Design;
using Flash.Kit.Apps;
using Flash.Kit.Icons;

namespace Flash.Kit.Tests;

/// <summary>Writes a small file per call, or fails with a scripted HRESULT; counts every call.</summary>
internal sealed class FakeRenderer : IIconRenderer
{
    public int Calls { get; private set; }

    public int Result { get; set; }

    public byte[] Bytes { get; set; } = [1, 2, 3];

    public int Render(string id, int pixels, string path)
    {
        Calls++;
        if (Result != 0)
        {
            return Result;
        }
        File.WriteAllBytes(path, Bytes);
        return 0;
    }
}

public sealed class IconTests
{
    private const string Paint = "Microsoft.Paint_8wekyb3d8bbwe!App";
    private const string CharMapId = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\charmap.exe";

    [Fact]
    public void IconKeyIsTheStableId()
    {
        var record = AppRecords.From(Apps.Packaged(Paint, "Paint"))!;
        Assert.Equal(record.StableId, record.IconKey);
        Assert.Equal(Paint, record.IconKey);
    }

    [Theory]
    [InlineData("Microsoft.Paint_8wekyb3d8bbwe!App")]
    [InlineData(@"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\charmap.exe")]
    [InlineData(@"..\x")]
    [InlineData("a/b")]
    [InlineData("*")]
    [InlineData(".hidden")]
    [InlineData("%")]
    [InlineData("")]
    public void UnsafeIdsAreEscapedForIconFiles(string id)
    {
        using var scratch = new Scratch("icon-names");
        var name = IconNames.File(id, "1.0.0.0", 48, dark: false);
        Assert.DoesNotContain('\\', name);
        Assert.DoesNotContain('/', name);
        Assert.False(name.StartsWith('.'));
        var escaped = IconNames.Escape(id);
        Assert.NotEmpty(escaped);
        Assert.DoesNotContain('@', escaped);
        Assert.All(escaped, c => Assert.True(char.IsAsciiLetterLower(c) || char.IsAsciiDigit(c) || c is '-' or '.' or '%' || char.IsAsciiHexDigitUpper(c), $"{c}"));
        // The name stays inside the folder.
        var full = Path.GetFullPath(Path.Combine(scratch.Path, name));
        Assert.Equal(scratch.Path, Path.GetDirectoryName(full));
        Assert.Equal("microsoft.paint_8wekyb3d8bbwe%21app".Replace("_", "%5F", StringComparison.Ordinal), IconNames.Escape(Paint));
    }

    [Fact]
    public void LongIdsAreHashed()
    {
        var id = new string('x', 400);
        var escaped = IconNames.Escape(id);
        Assert.StartsWith("h-", escaped);
        Assert.Equal(66, escaped.Length);
        Assert.Equal(escaped, IconNames.Escape(id.ToUpperInvariant()));
    }

    [Fact]
    public void OldIconVersionsAreDeletedByExactName()
    {
        using var scratch = new Scratch("icon-old");
        var renderer = new FakeRenderer();
        var other = Apps.Packaged("Microsoft.PaintTools_8wekyb3d8bbwe!App", "Paint tools", "1.0.0.0");
        File.WriteAllBytes(Path.Combine(scratch.Path, IconNames.File(Paint, "1.0.0.0", 48, false)), [0]);
        File.WriteAllBytes(Path.Combine(scratch.Path, IconNames.File(other.Id, other.IconVersion, 48, false)), [0]);
        File.WriteAllBytes(Path.Combine(scratch.Path, IconNames.Escape(Paint) + "x@1@48@light.png"), [0]);
        var cache = new IconCache(scratch.Path, renderer, 48, dark: false);

        var path = cache.Ensure(Apps.Packaged(Paint, "Paint", "1.1.0.0"));
        Assert.NotNull(path);
        var left = Directory.GetFiles(scratch.Path).Select(Path.GetFileName).Order().ToList();
        Assert.Equal(3, left.Count);
        Assert.Contains(IconNames.File(Paint, "1.1.0.0", 48, false), left);
        Assert.Contains(IconNames.File(other.Id, other.IconVersion, 48, false), left);
        Assert.DoesNotContain(IconNames.File(Paint, "1.0.0.0", 48, false), left);
    }

    [Fact]
    public void ExistingIconIsNotRedrawn()
    {
        using var scratch = new Scratch("icon-existing");
        var renderer = new FakeRenderer();
        var entry = Apps.Packaged(Paint, "Paint");
        Assert.NotNull(new IconCache(scratch.Path, renderer, 48, false).Ensure(entry));
        var again = new IconCache(scratch.Path, renderer, 48, false);
        Assert.NotNull(again.Ensure(entry));
        Assert.NotNull(again.Ensure(entry));
        Assert.Equal(1, renderer.Calls);
    }

    [Fact]
    public void IconWithAnUnknownVersionIsCheckedOnEveryPass()
    {
        using var scratch = new Scratch("icon-unknown");
        var renderer = new FakeRenderer();
        var entry = new AppEntry("Microsoft.Windows.ControlPanel", "Control Panel", AppKind.Classic, null, 0, AppEntry.UnknownIconVersion);
        var cache = new IconCache(scratch.Path, renderer, 48, false);
        var path = cache.Ensure(entry);
        Assert.NotNull(path);

        // The same picture again: drawn to check, counted, the file left as it was.
        Assert.Equal(path, cache.Ensure(entry));
        Assert.Equal(2, renderer.Calls);
        Assert.Equal(1, cache.Rechecked);
        Assert.Empty(cache.TakeReplaced());

        // A changed picture replaces the file under its name, and the caller hears of it.
        renderer.Bytes = [9, 9];
        Assert.Equal(path, cache.Ensure(entry));
        Assert.Equal([path!], cache.TakeReplaced());
        Assert.Equal([9, 9], File.ReadAllBytes(path!));
        Assert.Equal(["microsoft.windows.controlpanel@0@48@light.png"], Directory.GetFiles(scratch.Path).Select(Path.GetFileName));

        // A known version is never drawn again.
        var known = Apps.Classic(CharMapId, "Character Map", modified: 5);
        Assert.NotNull(cache.Ensure(known));
        Assert.NotNull(cache.Ensure(known));
        Assert.Equal(4, renderer.Calls);
    }

    [Fact]
    public void ADecodedIconIsForgottenWhenItsFileIsReplaced()
    {
        var memory = new IconMemory<object>(8);
        var loads = 0;
        object Load(string p)
        {
            loads++;
            return new object();
        }
        var first = memory.Get("a.png", Load);
        Assert.Same(first, memory.Get("a.png", Load));
        memory.Forget("a.png");
        Assert.NotSame(first, memory.Get("a.png", Load));
        Assert.Equal(2, loads);
    }

    [Fact]
    public void AppUpdateMissesTheMemoryCache()
    {
        var memory = new IconMemory<string>(8);
        var loads = 0;
        string Load(string p)
        {
            loads++;
            return p;
        }
        memory.Get(IconNames.File(Paint, "1.0.0.0", 48, false), Load);
        memory.Get(IconNames.File(Paint, "1.0.0.0", 48, false), Load);
        Assert.Equal(1, loads);
        memory.Get(IconNames.File(Paint, "1.1.0.0", 48, false), Load);
        memory.Get(IconNames.File(Paint, "1.1.0.0", 48, true), Load);
        Assert.Equal(3, loads);
    }

    [Fact]
    public void IconMissLeavesTheSlotEmpty()
    {
        using var scratch = new Scratch("icon-miss");
        var cache = new IconCache(scratch.Path, new FakeRenderer(), 48, false);
        Assert.Null(cache.Existing(Apps.Packaged(Paint, "Paint")));
    }

    [Fact]
    public void IconVersionIsThePackageVersionOrShortcutTime()
    {
        Assert.Contains("@1.2.3.4@", IconNames.File(Paint, Apps.Packaged(Paint, "Paint", "1.2.3.4").IconVersion, 48, false));
        Assert.Contains("@1700000000000@", IconNames.File("c", Apps.Classic("c", "C", null, 1700000000000).IconVersion, 48, false));
    }

    [Fact]
    public void IconFailureIsNotRetriedUntilTheEntryChanges()
    {
        using var scratch = new Scratch("icon-fail");
        var renderer = new FakeRenderer { Result = unchecked((int)0x80004005) };
        var cache = new IconCache(scratch.Path, renderer, 48, false);
        Assert.Null(cache.Ensure(Apps.Packaged(Paint, "Paint", "1.0.0.0")));
        Assert.Null(cache.Ensure(Apps.Packaged(Paint, "Paint", "1.0.0.0")));
        Assert.Equal(1, renderer.Calls);
        renderer.Result = 0;
        Assert.NotNull(cache.Ensure(Apps.Packaged(Paint, "Paint", "1.0.0.1")));
        Assert.Equal(2, renderer.Calls);
        Assert.Equal(1, cache.Failures);
    }

    [Fact]
    public void UnwritableCacheDisablesTheIconPass()
    {
        using var scratch = new Scratch("icon-unwritable");
        var file = Path.Combine(scratch.Path, "icons");
        File.WriteAllBytes(file, [0]);
        var renderer = new FakeRenderer();
        var cache = new IconCache(file, renderer, 48, false);
        Assert.True(cache.Disabled);
        Assert.Null(cache.Ensure(Apps.Packaged(Paint, "Paint")));
        Assert.Equal(0, renderer.Calls);

        var full = new IconCache(Path.Combine(scratch.Path, "ok"), new FakeRenderer { Result = unchecked((int)0x80070070) }, 48, false);
        Assert.Null(full.Ensure(Apps.Packaged(Paint, "Paint")));
        Assert.True(full.Disabled);
    }

    [Fact]
    public void RasterRequestCoversTheLargestScale()
    {
        Assert.Equal((int)FlashTokens.Icon.RasterSize, IconNames.RequestPixels(1.0));
        Assert.Equal((int)Math.Max(FlashTokens.Icon.RasterSize, Math.Ceiling(FlashTokens.Launcher.RowIconSize * 2.0)), IconNames.RequestPixels(2.0));
        Assert.Equal((int)Math.Ceiling(FlashTokens.Launcher.RowIconSize * 3.0), IconNames.RequestPixels(3.0));
        Assert.True(IconNames.RequestPixels(2.5) >= FlashTokens.Launcher.RowIconSize * 2.5);
    }
}
