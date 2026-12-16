using Flash.Core;
using Flash.Kit.FilePeek;
using Flash.Kit.Files;
using Flash.Kit.Launcher;
using Flash.Kit.Notes;
using Flash.Kit.Settings;

namespace Flash.Kit.Tests;

/// <summary>
/// Unit tests for Wave 6C: scope-specific empty states, File Search preview &amp; metadata formatting,
/// What's New inline Markdown spans &amp; heading splitting, and tuned Studio split-pane layout.
/// </summary>
public sealed class Wave6CSubsurfacesTests
{
    [Fact]
    public void ScopeEmptyStatesGivesEveryScopeAccurateCopyNeverLeakingClipboard()
    {
        var snippets = ScopeEmptyStates.For(SearchScope.Snippets);
        Assert.Equal("No snippets yet", snippets.Title);
        Assert.Contains("Settings", snippets.Subtitle, StringComparison.Ordinal);
        Assert.Equal("snippets", snippets.SettingsPage);
        Assert.DoesNotContain("clipboard", snippets.Title, StringComparison.OrdinalIgnoreCase);

        var quicklinks = ScopeEmptyStates.For(SearchScope.Quicklinks);
        Assert.Equal("No quicklinks yet", quicklinks.Title);
        Assert.Equal("quicklinks", quicklinks.SettingsPage);
        Assert.DoesNotContain("clipboard", quicklinks.Title, StringComparison.OrdinalIgnoreCase);

        var files = ScopeEmptyStates.For(SearchScope.Files);
        Assert.Equal("No matching files", files.Title);
        Assert.Contains("filename", files.Subtitle, StringComparison.OrdinalIgnoreCase);

        var calc = ScopeEmptyStates.For(SearchScope.Calculator);
        Assert.Equal("No calculator history yet", calc.Title);

        var emoji = ScopeEmptyStates.For(SearchScope.Emoji);
        Assert.Equal("No matching emoji", emoji.Title);

        var clipEmpty = ScopeEmptyStates.For(SearchScope.Clipboard);
        Assert.Equal("No clipboard history yet", clipEmpty.Title);

        var clipFiltered = ScopeEmptyStates.For(SearchScope.Clipboard, query: "xyz");
        Assert.Equal("No matching clips", clipFiltered.Title);

        var clipOff = ScopeEmptyStates.For(SearchScope.Clipboard, clipboardOffLine: "Clipboard history is off for this run");
        Assert.Equal("Clipboard history is off", clipOff.Title);
        Assert.Equal("Clipboard history is off for this run", clipOff.Subtitle);
        Assert.Equal("clipboard", clipOff.SettingsPage);
    }

    [Fact]
    public void ScopeEmptyStatesQueryRefinesSnippetsAndQuicklinksCopy()
    {
        var snippetsFiltered = ScopeEmptyStates.For(SearchScope.Snippets, query: "sig");
        Assert.Equal("No matching snippets", snippetsFiltered.Title);
        Assert.Null(snippetsFiltered.ActionLabel);

        var quicklinksFiltered = ScopeEmptyStates.For(SearchScope.Quicklinks, query: "gh");
        Assert.Equal("No matching quicklinks", quicklinksFiltered.Title);
        Assert.Null(quicklinksFiltered.ActionLabel);
    }

    [Fact]
    public void FilePreviewFormatterBoundsTextAndFormatsMetadataWithHomeAbbreviation()
    {
        var lines = Enumerable.Range(1, 40).Select(i => $"line {i}");
        var now = new DateTimeOffset(2026, 12, 16, 15, 0, 0, TimeSpan.FromHours(3));
        var modifiedUtc = new DateTimeOffset(2026, 12, 16, 11, 5, 0, TimeSpan.Zero); // 14:05 local
        var snap = new FilePeekSnapshot(
            Kind: FilePeekKind.TextCode,
            FullPath: @"C:\Users\emres\Dev\flash\README.md",
            FileName: "README.md",
            Extension: ".md",
            ByteSize: 1_536,
            FormattedSize: "1.5 KB",
            ModifiedUtc: modifiedUtc,
            IsReadOnly: false,
            TextContent: string.Join("\n", lines),
            LineCount: 40,
            WordCount: 80,
            Truncated: false,
            FolderChildCount: 0,
            FolderCountTruncated: false,
            FolderEntries: [],
            SummaryBadge: "40 lines · 1.5 KB",
            NoticeMessage: "",
            Language: "markdown");

        var preview = FilePreviewFormatter.From(snap, @"C:\Users\emres", now);
        Assert.Equal(FilePreviewKind.Text, preview.Kind);
        Assert.True(preview.IsMonospace);
        Assert.Equal("Markdown", preview.KindLabel);
        var previewLines = preview.PreviewText.Split('\n');
        Assert.Equal(FilePreviewFormatter.MaxPreviewLines + 1, previewLines.Length);
        Assert.Equal("\u2026", previewLines[^1]);

        var meta = preview.Metadata.ToDictionary(p => p.Key, p => p.Value);
        Assert.Equal("Markdown", meta["Kind"]);
        Assert.Equal("1.5 KB", meta["Size"]);
        Assert.Equal("Today, 14:05", meta["Modified"]);
        Assert.Equal(@"~\Dev\flash", meta["Location"]);
    }

    [Fact]
    public void FilePreviewFormatterHandlesImagesFoldersAndProtectedFilesSafely()
    {
        var now = new DateTimeOffset(2026, 12, 16, 12, 0, 0, TimeSpan.Zero);
        var imageSnap = new FilePeekSnapshot(
            FilePeekKind.Image, @"C:\Users\emres\Pictures\hero.png", "hero.png", ".png",
            42_000, "41 KB", now.AddDays(-1), false, "", 0, 0, false, 0, false, [], "PNG · 41 KB", "");
        var img = FilePreviewFormatter.From(imageSnap, @"C:\Users\emres", now);
        Assert.Equal(FilePreviewKind.Image, img.Kind);
        Assert.Equal(@"C:\Users\emres\Pictures\hero.png", img.ImagePath);
        Assert.Equal("PNG Image", img.KindLabel);
        Assert.Contains(img.Metadata, r => r.Key == "Modified" && r.Value.StartsWith("Yesterday,", StringComparison.Ordinal));

        var folderEntries = Enumerable.Range(1, 20).Select(i => $"item{i}.txt").ToArray();
        var folderSnap = new FilePeekSnapshot(
            FilePeekKind.Folder, @"C:\Users\emres\Dev\repo", "repo", "",
            0, "Folder", now.AddDays(-5), false, "", 0, 0, false, 20, false, folderEntries, "Folder · 20 items", "");
        var folder = FilePreviewFormatter.From(folderSnap, @"C:\Users\emres", now);
        Assert.Equal(FilePreviewKind.FolderList, folder.Kind);
        Assert.True(folder.IsFolder);
        Assert.Contains("4 more", folder.PreviewText, StringComparison.Ordinal);
        Assert.Contains(folder.Metadata, r => r.Key == "Size" && r.Value == "20 items");

        var secretSnap = new FilePeekSnapshot(
            FilePeekKind.SensitiveRedacted, @"C:\Users\emres\.env", ".env", "",
            120, "120 B", now, false, "", 0, 0, false, 0, false, [], "120 B · Protected",
            "Content hidden to protect sensitive credentials or keys.");
        var secret = FilePreviewFormatter.From(secretSnap, @"C:\Users\emres", now);
        Assert.Equal(FilePreviewKind.Notice, secret.Kind);
        Assert.Equal("Protected File", secret.KindLabel);
        Assert.Contains("hidden", secret.PreviewText, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void FileSearchScopeUsesStudioPresetForSplitPreview()
    {
        Assert.True(FilePreviewFormatter.IsFileInspectorScope(SearchScope.Files));
        Assert.True(FilePreviewFormatter.IsFileInspectorScope(SearchScope.Downloads));
        Assert.True(FilePreviewFormatter.IsFileInspectorScope(SearchScope.RecentFiles));
        Assert.False(FilePreviewFormatter.IsFileInspectorScope(SearchScope.Root));
        Assert.False(FilePreviewFormatter.IsFileInspectorScope(SearchScope.Clipboard));
        Assert.False(FilePreviewFormatter.IsFileInspectorScope(SearchScope.Snippets));

        var session = new SearchSession(new FakeCore(), new FakeTimers(), _ => { });
        session.EnterScope(SearchScope.Files);
        Assert.Equal(WindowPreset.Studio, session.ActiveWindowPreset);
        session.LeaveScope();
        Assert.Equal(WindowPreset.Default, session.ActiveWindowPreset);
    }

    [Fact]
    public void WhatsNewInlineSpansParsesBoldAndCodeWithoutRawMarkers()
    {
        var bullet = "**Flagship AI Overhaul:** 4-tab `Settings \u2192 AI` redesign and `? ` prefix.";
        var spans = WhatsNew.InlineSpans(bullet);

        Assert.Contains(spans, s => s.Text == "Flagship AI Overhaul:" && s.Style.HasFlag(InlineStyle.Bold));
        Assert.Contains(spans, s => s.Text == "Settings \u2192 AI" && s.Style.HasFlag(InlineStyle.Code));
        Assert.Contains(spans, s => s.Text == "? " && s.Style.HasFlag(InlineStyle.Code));
        Assert.All(spans, s =>
        {
            Assert.DoesNotContain("**", s.Text, StringComparison.Ordinal);
            Assert.DoesNotContain("`", s.Text, StringComparison.Ordinal);
        });

        Assert.Equal(("0.3.3", "2026-12-16"), WhatsNew.SplitHeading("0.3.3 \u2014 2026-12-16"));
        Assert.Equal(("0.3.3", ""), WhatsNew.SplitHeading("0.3.3"));
    }

    [Fact]
    public void StudioPresetSizeStaysCompactAndRowTitleReclaimsHiddenKindWidth()
    {
        var studio2k = PanelFrame.PresetSize(2560, 1400, LauncherWindowSize.Default, WindowPreset.Studio);
        Assert.InRange(studio2k.Width, 840, 920);
        Assert.InRange(studio2k.Height, 520, 560);

        var withKind = RowSubtitle.TitleMaxWidth(340, hasSubtitle: true, hasKindLabel: true);
        var withoutKind = RowSubtitle.TitleMaxWidth(340, hasSubtitle: true, hasKindLabel: false);
        Assert.True(withoutKind > withKind);
    }
}
