using System.IO.Compression;
using System.Text;
using Flash.Kit.FilePeek;
using Flash.Kit.QuickLook;

namespace Flash.Kit.Tests;

public sealed class SpaceQuickLookTests : IDisposable
{
    private const int Down = 0x28;
    private const int Left = 0x25;

    private static readonly ExplorerFocus _fileList = new("CabinetWClass", "DirectUIHWND", "SHELLDLL_DefView");
    private readonly string _dir;

    public SpaceQuickLookTests()
    {
        _dir = Path.Combine(Path.GetTempPath(), $"flash-quick-look-{Guid.NewGuid():N}");
        _ = Directory.CreateDirectory(_dir);
    }

    public void Dispose()
    {
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
            // A scanner may still hold a file; the temp folder is cleaned by the system.
        }
    }

    private static QuickLookKey Key(int vk, bool up = false, bool injected = false, bool modifier = false, bool repeat = false) =>
        new(vk, up, injected, modifier, repeat);

    private static QuickLookDecision Decide(QuickLookKey key, ExplorerFocus? focus = null, bool enabled = true, bool gameMode = false, bool open = false) =>
        SpaceQuickLookGuard.Decide(key, focus ?? _fileList, enabled, gameMode, open);

    [Fact]
    public void Space_on_the_file_list_opens_and_closes_the_preview()
    {
        Assert.Equal(QuickLookDecision.Open, Decide(Key(SpaceQuickLookGuard.Space)));
        Assert.Equal(QuickLookDecision.Close, Decide(Key(SpaceQuickLookGuard.Space), open: true));
        Assert.Equal(QuickLookDecision.Close, Decide(Key(SpaceQuickLookGuard.Escape), open: true));
        Assert.Equal(QuickLookDecision.CloseAndPass, Decide(Key(SpaceQuickLookGuard.Enter), open: true));
        Assert.Equal(QuickLookDecision.Open, Decide(Key(SpaceQuickLookGuard.Space), new ExplorerFocus("ExploreWClass", "DirectUIHWND", "SHELLDLL_DefView")));
    }

    [Theory]
    [InlineData("CabinetWClass", "Edit", "DirectUIHWND")] // renaming a file
    [InlineData("CabinetWClass", "Microsoft.UI.Content.DesktopChildSiteBridge", "CabinetWClass")] // search or address box
    [InlineData("CabinetWClass", "SysTreeView32", "NamespaceTreeControl")] // navigation pane
    [InlineData("#32770", "DirectUIHWND", "SHELLDLL_DefView")] // a file dialog's list
    [InlineData("Notepad", "RichEditD2DPT", "Notepad")] // any other app
    [InlineData("", "", "")] // nothing in front
    public void Space_anywhere_else_is_never_taken(string front, string focus, string parent)
    {
        var where = new ExplorerFocus(front, focus, parent);
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space), where));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space), where, open: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Escape), where, open: true));
    }

    [Fact]
    public void Game_mode_off_switch_modifiers_injected_and_repeats_pass()
    {
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space), gameMode: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space), gameMode: true, open: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space), enabled: false));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space, modifier: true)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space, injected: true)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space, repeat: true)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Space, up: true)));
    }

    [Fact]
    public void Arrow_releases_follow_only_while_open_and_other_keys_pass()
    {
        Assert.Equal(QuickLookDecision.Follow, Decide(Key(Down, up: true), open: true));
        Assert.Equal(QuickLookDecision.Follow, Decide(Key(Left, up: true), open: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(Down), open: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(Down, up: true)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Escape)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Enter)));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key('A'), open: true));
        Assert.Equal(QuickLookDecision.Pass, Decide(Key(SpaceQuickLookGuard.Escape, modifier: true), open: true));
    }

    [Fact]
    public void The_session_opens_follows_and_closes_through_the_presenter()
    {
        var presenter = new FakePresenter();
        var session = new SpaceQuickLookSession(presenter, new InMemorySpaceQuickLookStore());
        var changes = 0;
        session.Changed += () => changes++;

        Assert.False(session.Open(null));
        Assert.False(session.IsOpen);
        Assert.True(session.Open(@"C:\a.txt"));
        Assert.True(session.IsOpen);
        Assert.False(session.Follow(@"C:\A.TXT"));
        Assert.True(session.Follow(@"C:\b.png"));
        Assert.False(session.Follow(null));
        session.Close();
        session.Close();
        Assert.False(session.IsOpen);
        Assert.Null(session.CurrentPath);
        Assert.Equal(["show C:\\a.txt", "show C:\\b.png", "close"], presenter.Calls);
        Assert.Equal(2, changes);
        Assert.False(session.Follow(@"C:\c.md"));
    }

    [Fact]
    public void Turning_off_or_a_game_closes_the_preview_and_the_switch_is_saved()
    {
        var presenter = new FakePresenter();
        var store = new InMemorySpaceQuickLookStore();
        var session = new SpaceQuickLookSession(presenter, store);
        Assert.True(session.IsEnabled);

        _ = session.Open(@"C:\a.txt");
        session.GameModeChanged(active: true);
        Assert.False(session.IsOpen);
        session.GameModeChanged(active: false);
        Assert.False(session.IsOpen);

        _ = session.Open(@"C:\a.txt");
        Assert.Equal("Space Quick Look off", session.Toggle());
        Assert.False(session.IsOpen);
        Assert.False(store.Enabled);
        Assert.False(session.Open(@"C:\a.txt"));
        Assert.Equal("Space Quick Look on", session.Toggle());
        Assert.True(store.Enabled);

        _ = session.Open(@"C:\a.txt");
        presenter.Calls.Clear();
        session.PresenterClosed();
        Assert.False(session.IsOpen);
        Assert.Empty(presenter.Calls);
        Assert.Contains("enabled=True open=False", session.LogLine(), StringComparison.Ordinal);
    }

    [Fact]
    public void The_file_store_defaults_on_and_round_trips()
    {
        var path = Path.Combine(_dir, "sub", "space-quick-look.json");
        var store = new FileSpaceQuickLookStore(path);
        Assert.True(store.LoadEnabled());
        store.SaveEnabled(false);
        Assert.False(new FileSpaceQuickLookStore(path).LoadEnabled());
        store.SaveEnabled(true);
        Assert.True(store.LoadEnabled());
        File.WriteAllText(path, "not json");
        Assert.True(store.LoadEnabled());
    }

    [Fact]
    public void A_zip_is_listed_read_only_with_sizes_and_nothing_is_extracted()
    {
        var zip = Path.Combine(_dir, "bundle.zip");
        using (var archive = ZipFile.Open(zip, ZipArchiveMode.Create))
        {
            _ = archive.CreateEntry("docs/");
            Write(archive, "docs/readme.md", "hello");
            Write(archive, "src/main.rs", new string('x', 2048));
            Write(archive, "odd\tname.txt", "x");
        }
        var before = Directory.GetFileSystemEntries(_dir).Length;

        var snap = FilePeekModel.Inspect(zip);

        Assert.Equal(FilePeekKind.Archive, snap.Kind);
        Assert.Equal(4, snap.FolderChildCount);
        Assert.False(snap.Truncated);
        Assert.Equal(["docs/", "docs/readme.md", "src/main.rs", "odd name.txt"], snap.ArchiveEntries!.Select(e => e.Name).ToArray());
        Assert.True(snap.ArchiveEntries![0].IsFolder);
        Assert.Equal(2048UL, snap.ArchiveEntries![2].Size);
        Assert.Contains("4 items", snap.SummaryBadge, StringComparison.Ordinal);
        Assert.Equal("docs/", snap.FolderEntries[0]);
        Assert.StartsWith("src/main.rs  \u00B7  ", snap.FolderEntries[2], StringComparison.Ordinal);
        Assert.Equal(before, Directory.GetFileSystemEntries(_dir).Length);
    }

    [Fact]
    public void A_big_zip_is_capped_and_a_damaged_one_reports()
    {
        var zip = Path.Combine(_dir, "many.zip");
        using (var archive = ZipFile.Open(zip, ZipArchiveMode.Create))
        {
            for (var i = 0; i < FilePeekArchive.MaxListedEntries + 25; i++)
            {
                Write(archive, $"f{i}.txt", "1");
            }
        }
        var snap = FilePeekModel.Inspect(zip);
        Assert.Equal(FilePeekArchive.MaxListedEntries, snap.ArchiveEntries!.Count);
        Assert.Equal(FilePeekArchive.MaxListedEntries + 25, snap.FolderChildCount);
        Assert.True(snap.Truncated);
        Assert.Contains("first 200 of 225", snap.NoticeMessage, StringComparison.Ordinal);

        var broken = Path.Combine(_dir, "broken.zip");
        File.WriteAllBytes(broken, Encoding.ASCII.GetBytes("PK this is not really a zip"));
        var bad = FilePeekModel.Inspect(broken);
        Assert.Equal(FilePeekKind.Archive, bad.Kind);
        Assert.Equal("Not a readable ZIP archive.", bad.NoticeMessage);
        Assert.Empty(bad.FolderEntries);
    }

    [Fact]
    public void Code_text_and_pdf_route_to_their_panes_with_limits()
    {
        var code = Path.Combine(_dir, "main.rs");
        File.WriteAllText(code, "fn main() { let x = 1; }");
        var rust = FilePeekModel.Inspect(code);
        Assert.Equal(FilePeekKind.TextCode, rust.Kind);
        Assert.Equal("rs", rust.Language);
        Assert.True(FilePeekLanguage.ShouldHighlight(rust));

        var log = Path.Combine(_dir, "server.LOG");
        File.WriteAllText(log, "INFO started 200");
        Assert.Equal("log", FilePeekModel.Inspect(log).Language);

        var notes = Path.Combine(_dir, "notes.txt");
        File.WriteAllText(notes, "plain words");
        var plain = FilePeekModel.Inspect(notes);
        Assert.Equal("", plain.Language);
        Assert.False(FilePeekLanguage.ShouldHighlight(plain));

        var big = Path.Combine(_dir, "big.json");
        File.WriteAllText(big, "[" + string.Join(",", Enumerable.Repeat("1", FilePeekLanguage.MaxHighlightChars)) + "]");
        var huge = FilePeekModel.Inspect(big);
        Assert.Equal(FilePeekKind.TextCode, huge.Kind);
        Assert.False(FilePeekLanguage.ShouldHighlight(huge));

        var pdf = Path.Combine(_dir, "Report.pdf");
        File.WriteAllBytes(pdf, Encoding.ASCII.GetBytes("%PDF-1.4\n%%EOF\n"));
        var doc = FilePeekModel.Inspect(pdf);
        Assert.Equal(FilePeekKind.Pdf, doc.Kind);
        Assert.Empty(doc.TextContent);
        Assert.Equal("PDF \u00B7 1 page \u00B7 1 KB", FilePeekPdf.Summary(1, "1 KB"));
        Assert.Equal("PDF \u00B7 12 pages \u00B7 2 MB", FilePeekPdf.Summary(12, "2 MB"));

        // Redaction still wins over the new kinds.
        var key = Path.Combine(_dir, "server.pem");
        File.WriteAllText(key, "-----BEGIN PRIVATE KEY-----");
        Assert.Equal(FilePeekKind.SensitiveRedacted, FilePeekModel.Inspect(key).Kind);
    }

    private static void Write(ZipArchive archive, string name, string text)
    {
        using var stream = archive.CreateEntry(name).Open();
        var bytes = Encoding.UTF8.GetBytes(text);
        stream.Write(bytes, 0, bytes.Length);
    }

    private sealed class FakePresenter : IQuickLookPresenter
    {
        public List<string> Calls { get; } = [];
        public void Show(string path) => Calls.Add("show " + path);
        public void Close() => Calls.Add("close");
    }
}
