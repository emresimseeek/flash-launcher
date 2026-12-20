using System.Diagnostics;
using System.Runtime.CompilerServices;
using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class SettingsTests
{
    private readonly SettingsCore _core = new();
    private readonly List<string> _prefetches = [];

    private SettingsServices Services(Func<string, string?>? titles = null, IShellOpener? shell = null) => new()
    {
        TitleOf = titles ?? (k => k.StartsWith("apps:", StringComparison.Ordinal) ? k[5..].ToUpperInvariant() : null),
        Prefetch = () => _prefetches.Add("prefetch"),
        Shell = shell,
        Paths = new DataPaths(@"C:\data", @"C:\cache"),
        RecorderRefusal = c => ComboRules.RecorderRefusal(c, Flash.Kit.Actions.LauncherKeys.Reserved, null),
    };

    private sealed class CountingModel(ICoreClient core) : ISettingsPageModel
    {
        public int Reloads { get; private set; }

        public ICoreClient Core { get; } = core;

        public event Action? Changed;

        public void Reload()
        {
            Reloads++;
            Changed?.Invoke();
        }

        public bool Disposed { get; private set; }

        public void Dispose() => Disposed = true;
    }

    private static SettingsPageEntry Entry(string id, string symbol = "Setting", params string[] sections) =>
        new(id, id.ToUpperInvariant(), symbol, core => new CountingModel(core), sections, (_, _) => id);

    private static SettingsPageRegistry Registry(params SettingsPageEntry[] entries)
    {
        var r = new SettingsPageRegistry();
        foreach (var e in entries)
        {
            r.Register(e);
        }
        return r;
    }

    [Fact]
    public void PagesComeFromTheRegistryInOrder()
    {
        var registry = Registry(Entry("general"), Entry("commands"), Entry("quicklinks"), Entry("clipboard"), Entry("snippets"), Entry("advanced"));
        Assert.Equal(["general", "commands", "quicklinks", "clipboard", "snippets", "advanced"], registry.Entries.Select(e => e.Id));
        Assert.Throws<InvalidOperationException>(() => registry.Register(Entry("general")));
    }

    [Fact]
    public void UnknownLastPageFallsBackToTheFirst()
    {
        var store = new MemoryStore();
        store.Set(SettingsModel.LastPageKey, "gone");
        var model = new SettingsModel(Registry(Entry("general"), Entry("advanced")), _core, store);
        Assert.Equal("general", model.Initial.Id);
        _ = model.Select("advanced");
        Assert.Equal("advanced", new SettingsModel(Registry(Entry("general"), Entry("advanced")), _core, store).Initial.Id);
    }

    [Fact]
    public void RegisteringAPageAddsItWithoutTouchingTheWindow()
    {
        var registry = Registry(Entry("general", "Setting", "ui"));
        registry.Register(Entry("files", "Folder", "files"));
        var model = new SettingsModel(registry, _core, new MemoryStore());
        var files = (CountingModel)model.Select("files");
        var before = files.Reloads;
        model.OnSettingsChanged("files");
        Assert.Equal(before + 1, files.Reloads);
        Assert.Equal("files", model.Entries[^1].Id);
    }

    [Fact]
    public void UnknownSymbolNameFailsTheRegistryCheck()
    {
        var registry = Registry(Entry("general", "Setting"), Entry("odd", "NoSuchGlyph"));
        Assert.Throws<InvalidOperationException>(() => registry.Check(name => name == "Setting"));
    }

    [Fact]
    public void ChangedEventReachesOnlyTheEntriesThatDeclaredItsSection()
    {
        var model = new SettingsModel(Registry(Entry("general", "Setting", "ui", "home"), Entry("snippets", "Font", "snippets")), _core, new MemoryStore());
        var general = (CountingModel)model.Select("general");
        var snippets = (CountingModel)model.Select("snippets");
        var (g, s) = (general.Reloads, snippets.Reloads);
        model.OnSettingsChanged("snippets");
        Assert.Equal(g, general.Reloads);
        Assert.Equal(s + 1, snippets.Reloads);
    }

    [Fact]
    public void ClosingDropsWindowModelAndPages()
    {
        var model = new SettingsModel(Registry(Entry("general")), _core, new MemoryStore());
        var weak = Select(model);
        model.Close();
        Assert.Null(model.ModelOf("general"));
        Assert.Null(model.Selected);
        GC.Collect();
        GC.WaitForPendingFinalizers();
        GC.Collect();
        Assert.False(weak.TryGetTarget(out _));
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference<ISettingsPageModel> Select(SettingsModel model) => new(model.Select("general"));

    // The window outlives its closes: the next open reuses this model and must start as a first open did.
    [Fact]
    public void ReopenAfterCloseStartsAtTheLastPageWithFreshModels()
    {
        var model = new SettingsModel(Registry(Entry("general", "Setting", "ui"), Entry("snippets", "Font", "snippets")), _core, new MemoryStore());
        var before = (CountingModel)model.Select("snippets");
        model.Close();
        Assert.True(before.Disposed);
        Assert.Equal("snippets", model.Initial.Id);
        var after = (CountingModel)model.Select(model.Initial.Id);
        Assert.NotSame(before, after);
        Assert.Equal("snippets", model.Selected?.Id);
        Assert.False(after.Disposed);
    }

    [Fact]
    public void ClosedWindowReadsNothingOnASettingsChange()
    {
        var model = new SettingsModel(Registry(Entry("snippets", "Font", "snippets")), _core, new MemoryStore());
        var page = (CountingModel)model.Select("snippets");
        var reloads = page.Reloads;
        model.Close();
        model.OnSettingsChanged("snippets");
        Assert.Equal(reloads, page.Reloads);
        Assert.Null(model.ModelOf("snippets"));
    }

    [Fact]
    public void SettingsNeverCallsHome()
    {
        var general = new GeneralPageModel(_core, Services());
        general.Reload();
        general.AddPin("apps:paint");
        general.ClearHistory();
        Assert.Equal(0, _core.HomeCalls);
    }

    public static TheoryData<string, string, string> Controls => new()
    {
        { "appearance", "ui.appearance", "\"dark\"" },
        { "mode", "ui.window_mode", "\"compact\"" },
        { "suggestions", "ui.suggestions", "false" },
        { "count", "ui.suggestion_count", "9" },
        { "skintone", "emoji.skin_tone", "\"medium\"" },
        { "windowsize", "ui.window_size", "\"large\"" },
        { "learning", "core.learning", "false" },
        { "separator", "calculator.decimal_separator", "\",\"" },
        { "developer", "core.developer_mode", "true" },
        { "ignored", "clipboard.ignored_apps", "[\"keepass.exe\"]" },
        { "launcher", "commands.launcher_hotkey", "\"ctrl+alt+shift+F10\"" },
    };

    // The sheet saves every field, as the Mac sheet does: an edit keeps the app and tags, and a quicklink tied to
    // an app never opens in Flash.
    [Fact]
    public void TheQuicklinkSheetSavesWhereItOpens()
    {
        var model = new QuicklinksPageModel(_core);
        Assert.True(model.Save(null, "Docs", "https://example.com/{query}", opensInFlash: true));
        Assert.Equal("put quicklink 0 Docs https://example.com/{query} with= tags= flash=True", _core.Writes[^1]);
        var tied = new Quicklink(7, "Repo", "https://example.com/r", OpenWith: "app.browser", Tags: "work\ncode");
        Assert.False(QuicklinksPageModel.CanOpenInFlash(tied));
        Assert.True(model.Save(tied, "Repo", "https://example.com/r2", opensInFlash: true));
        Assert.Equal("put quicklink 7 Repo https://example.com/r2 with=app.browser tags=work,code flash=False", _core.Writes[^1]);
        Assert.True(QuicklinksPageModel.CanOpenInFlash(new Quicklink(8, "Web", "https://example.com", OpensInFlash: true)));
    }

    // The Web Panel group, as on the Mac: the history switch writes web.history, the clears report what they did.
    [Fact]
    public async Task WebPanelGroupKeepsClearsAndReports()
    {
        var cleared = new List<string>();
        var answers = new Queue<bool>([true, false]);
        var advanced = new AdvancedPageModel(_core, new SettingsServices
        {
            ClearWebsiteData = () =>
            {
                cleared.Add("website data");
                return Task.FromResult(answers.Dequeue());
            },
        });
        advanced.Reload();
        Assert.True(advanced.KeepWebHistory);
        advanced.SetKeepWebHistory(false);
        Assert.Equal("set web.history=false", _core.Writes[^1]);
        Assert.False(advanced.KeepWebHistory);

        advanced.ClearWebHistory();
        Assert.Equal("Cleared 3 entries.", advanced.WebHistoryLine);
        _core.WebHistoryEntries = 1;
        advanced.ClearWebHistory();
        Assert.Equal("Cleared 1 entry.", advanced.WebHistoryLine);

        Assert.True(advanced.CanClearWebsiteData);
        await advanced.ClearWebsiteDataAsync();
        Assert.Equal("Website data cleared.", advanced.WebsiteDataLine);
        await advanced.ClearWebsiteDataAsync();
        Assert.Null(advanced.WebsiteDataLine);
        Assert.Equal(AdvancedPageModel.WebsiteDataFailedText, advanced.ErrorOf("web"));
        Assert.Equal(["website data", "website data"], cleared);
        Assert.False(new AdvancedPageModel(_core, new SettingsServices()).CanClearWebsiteData);
    }

    [Theory]
    [MemberData(nameof(Controls))]
    public void SettingsModelReadsAndWritesEveryControlOfTheTable(string control, string key, string written)
    {
        var general = new GeneralPageModel(_core, Services());
        var advanced = new AdvancedPageModel(_core, Services());
        var clipboard = new ClipboardPageModel(_core, Services());
        general.Reload();
        advanced.Reload();
        clipboard.Reload();
        switch (control)
        {
            case "appearance": general.SetAppearance("dark"); Assert.Equal("dark", general.Appearance); break;
            case "mode": general.SetWindowMode("compact"); Assert.Equal("compact", general.WindowMode); break;
            case "suggestions": general.SetShowSuggestions(false); Assert.False(general.ShowSuggestions); break;
            case "count": general.SetSuggestionCount(9); Assert.Equal(9, general.SuggestionCount); break;
            case "skintone": general.SetEmojiSkinTone("medium"); Assert.Equal("medium", general.EmojiSkinTone); break;
            case "windowsize": general.SetWindowSize("large"); Assert.Equal("large", general.WindowSize); break;
            case "learning": advanced.SetLearning(false); Assert.False(advanced.Learning); break;
            case "separator": advanced.SetDecimalSeparator(","); Assert.Equal(",", advanced.DecimalSeparator); break;
            case "developer": advanced.SetDeveloperMode(true); Assert.True(advanced.DeveloperMode); break;
            case "ignored": clipboard.AddIgnored("KeePass.exe"); Assert.Equal(["keepass.exe"], clipboard.Ignored); break;
            case "launcher": Assert.Null(general.SetLauncherCombo(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Shift, "F10"))); break;
            default: throw new InvalidOperationException(control);
        }
        Assert.Equal($"set {key}={written}", _core.Writes[^1]);
    }

    [Fact]
    public void LauncherComboIsWrittenAsAnEscapedTomlString()
    {
        Assert.Equal("\"alt+Space\"", new Combo(HotKeyModifiers.Alt, "Space").SettingFragment);
        Assert.Equal("\"ctrl+Backslash\"", new Combo(HotKeyModifiers.Control, "Backslash").SettingFragment);
        Assert.Equal("\"a\\\"b\\\\c\"", Toml.Quote("a\"b\\c"));
        Assert.Equal("a\"b\\c", Toml.String(Toml.Quote("a\"b\\c")));
    }

    [Fact]
    public void HandEditRefreshesTheOpenPage()
    {
        var model = new SettingsModel(Registry(new SettingsPageEntry("general", "General", "Setting", core => new GeneralPageModel(core, Services()), ["ui"], (_, _) => "")), _core, new MemoryStore());
        var general = (GeneralPageModel)model.Select("general");
        general.Reload();
        Assert.Equal("system", general.Appearance);
        _core.Values["ui.appearance"] = "\"light\"";
        model.OnSettingsChanged("ui");
        Assert.Equal("light", general.Appearance);
    }

    [Fact]
    public void CoreErrorShowsUnderItsControl()
    {
        var general = new GeneralPageModel(_core, Services());
        general.Reload();
        _core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "ui.suggestion_count must be 1-12", "");
        general.SetSuggestionCount(40);
        Assert.Equal("ui.suggestion_count must be 1-12", general.ErrorOf(GeneralPageModel.CountControl));
        Assert.Null(general.ErrorOf(GeneralPageModel.AppearanceControl));
        general.SetSuggestionCount(4);
        Assert.Null(general.ErrorOf(GeneralPageModel.CountControl));
    }

    [Fact]
    public void CapAndConfigErrorTextsAreShown()
    {
        var general = new GeneralPageModel(_core, Services());
        for (var i = 0; i < SettingErrors.PinCap; i++)
        {
            _core.PinList.Add($"apps:{i}");
        }
        general.Reload();
        general.AddPin("apps:one-more");
        Assert.Equal(SettingErrors.PinCapText, general.ErrorOf(GeneralPageModel.PinsControl));
        _core.Fail = new FlashException(FlashErrorKind.ConfigInvalid, "TOML parse error at line 12, column 3", "secret = text");
        general.SetAppearance("dark");
        Assert.Equal("Your settings file has an error (line 12). Fix it, then try again.", general.ErrorOf(GeneralPageModel.AppearanceControl));
        _core.Fail = new FlashException(FlashErrorKind.Io, "os error 5", "");
        general.SetAppearance("dark");
        Assert.Equal(SettingErrors.IoText, general.ErrorOf(GeneralPageModel.AppearanceControl));
    }

    [Fact]
    public void PinMoveSkipsMissingNeighbours()
    {
        _core.PinList.AddRange(["apps:a", "gone:x", "apps:b"]);
        var general = new GeneralPageModel(_core, Services());
        general.Reload();
        Assert.True(general.Pins[1].Missing);
        general.MovePin(2, -1);
        Assert.Equal("pin apps:b 0", _core.Writes[^1]);
        Assert.Equal(["prefetch"], _prefetches);
    }

    [Fact]
    public void PinMoveAtTheEdgeDoesNothing()
    {
        _core.PinList.AddRange(["apps:a", "apps:b"]);
        var general = new GeneralPageModel(_core, Services());
        general.Reload();
        general.MovePin(0, -1);
        general.MovePin(1, 1);
        Assert.Empty(_core.Writes);
    }

    [Fact]
    public void ClearHistoryAsksFirstThenClearsAndPrefetches()
    {
        Assert.StartsWith("Clear search history?", GeneralPageModel.ClearHistoryQuestion);
        var general = new GeneralPageModel(_core, Services());
        general.Reload();
        Assert.Empty(_core.Writes);
        general.ClearHistory();
        Assert.Equal("clear history", _core.Writes[^1]);
        Assert.Equal(["prefetch"], _prefetches);
    }

    [Fact]
    public void ClearClipboardAsksFirstAndShowsTheCount()
    {
        Assert.Equal("Clear clipboard history? This removes every item Flash kept.", ClipboardPageModel.ClearQuestion);
        var clipboard = new ClipboardPageModel(_core, Services());
        clipboard.Reload();
        clipboard.Clear();
        Assert.Equal("Cleared 7 items", clipboard.ClearedLine);
    }

    [Fact]
    public void IgnoredAppsAreWrittenAsATomlArray()
    {
        var clipboard = new ClipboardPageModel(_core, Services());
        clipboard.Reload();
        clipboard.AddIgnored("Microsoft.Paint_8wekyb3d8bbwe!App");
        clipboard.AddIgnored("KeePass.EXE");
        Assert.Equal("[\"Microsoft.Paint_8wekyb3d8bbwe!App\", \"keepass.exe\"]", _core.Values["clipboard.ignored_apps"]);
        clipboard.RemoveIgnored(0);
        Assert.Equal("[\"keepass.exe\"]", _core.Values["clipboard.ignored_apps"]);
        Assert.Equal(["a", "b\"c"], Toml.StringArray("[ \"a\" , \"b\\\"c\" ]"));
        Assert.Null(Toml.StringArray("[\"a\" 1]"));
    }

    [Fact]
    public void SnippetEditorShowsTheCoresMessage()
    {
        var snippets = new SnippetsPageModel(_core, Services());
        snippets.Reload();
        _core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "keyword ;fl1 is already used", "");
        Assert.False(snippets.Add("dup", ";fl1", "text"));
        Assert.Equal("keyword ;fl1 is already used", snippets.ErrorOf(SnippetsPageModel.SheetControl));
        snippets.ClearSheetError();
        Assert.True(snippets.Add("ok", ";fl2", "text"));
        Assert.Null(snippets.ErrorOf(SnippetsPageModel.SheetControl));
    }

    [Fact]
    public void DisabledSnippetShowsItsCaption()
    {
        _core.SnippetList.Add(new Snippet(1, "old", ";k", "a", false));
        _core.SnippetList.Add(new Snippet(2, "new", ";k", "b", true));
        var snippets = new SnippetsPageModel(_core, Services());
        snippets.Reload();
        Assert.Equal("Not expanding: keyword clashes with an older snippet", SnippetsPageModel.DisabledCaption);
        Assert.True(snippets.Visible[1].IsDisabled);
        Assert.Equal("2 snippets", snippets.CountLine);
        snippets.Search("NEW");
        Assert.Single(snippets.Visible);
    }

    [Fact]
    public void TenThousandSnippetsBuildFast()
    {
        for (var i = 0; i < 10_000; i++)
        {
            _core.SnippetList.Add(new Snippet(i, $"snippet {i}", $";k{i}", $"line one {i}\nline two", false));
        }
        var snippets = new SnippetsPageModel(_core, Services());
        var watch = Stopwatch.StartNew();
        snippets.Reload();
        snippets.Search("99");
        var rows = snippets.Visible.Select(s => SnippetsPageModel.FirstLine(s.Text)).ToList();
        watch.Stop();
        Assert.NotEmpty(rows);
        Assert.True(watch.ElapsedMilliseconds <= 50, $"{watch.ElapsedMilliseconds} ms");
    }

    [Fact]
    public void PasteThresholdIsNotShown()
    {
        foreach (var file in Directory.EnumerateFiles(Path.Combine(AppRoot(), "Flash.App"), "*.*", SearchOption.AllDirectories)
            .Where(f => (f.EndsWith(".cs", StringComparison.Ordinal) || f.EndsWith(".xaml", StringComparison.Ordinal)) && !f.Contains("\\obj\\", StringComparison.Ordinal) && !f.Contains("\\bin\\", StringComparison.Ordinal)))
        {
            Assert.DoesNotContain("paste_threshold", File.ReadAllText(file), StringComparison.Ordinal);
        }
    }

    [Fact]
    public void SettingsWindowNamesNoPageType()
    {
        var dir = Path.Combine(AppRoot(), "Flash.App", "Settings");
        var pages = Directory.EnumerateFiles(Path.Combine(dir, "Pages"), "*Page.xaml").Select(f => Path.GetFileNameWithoutExtension(f)).ToList();
        Assert.NotEmpty(pages);
        foreach (var file in new[] { "SettingsWindow.xaml", "SettingsWindow.xaml.cs" })
        {
            var text = File.ReadAllText(Path.Combine(dir, file));
            foreach (var page in pages)
            {
                Assert.DoesNotContain(page, text, StringComparison.Ordinal);
            }
        }
    }

    [Fact]
    public void SecondDialogWhileOneIsOpenIsRefused()
    {
        var gate = new SheetGate();
        Assert.True(gate.TryOpen());
        Assert.False(gate.TryOpen());
        gate.Close();
        Assert.True(gate.TryOpen());
    }

    [Fact]
    public void OpenConfigFallsBackToOpenAsThenShowsTheLine()
    {
        var shell = new FakeShell { OpenWorks = false };
        var advanced = new AdvancedPageModel(_core, Services(shell: shell));
        advanced.OpenConfig();
        Assert.Equal(["open config.toml", "openas config.toml"], shell.Calls);
        Assert.Null(advanced.ErrorOf("config"));
        shell.OpenWithWorks = false;
        advanced.OpenConfig();
        Assert.Equal(AdvancedPageModel.ConfigOpenFailedText, advanced.ErrorOf("config"));
    }

    [Fact]
    public void SettingsWithoutTheCoreDisablesEveryControl()
    {
        var general = new GeneralPageModel(new NoCoreClient(), Services());
        general.Reload();
        Assert.Equal("system", general.Appearance);
        general.SetAppearance("dark");
        Assert.NotNull(general.ErrorOf(GeneralPageModel.AppearanceControl));
        Assert.Equal("Flash could not start", SettingErrors.NoCoreText);
    }

    [Fact]
    public void DetachedCoreClientMatchesNoCoreClient()
    {
        using var scratch = new Scratch("core-detach");
        var real = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });
        var client = new CoreClient(real);
        client.Detach();
        real.Dispose();

        Assert.Equal(0UL, client.Search("hello"));
        Assert.Equal(0UL, client.SearchPlugin("hello", "p"));
        Assert.Empty(client.Plugins());
        Assert.Empty(client.CommandList());
        Assert.Empty(client.Pins());
        Assert.Empty(client.RowActions(1, 1, 0));
        Assert.Empty(client.NotesList());
        Assert.Equal(FlashActionKind.None, client.Activate(1, 1, 0).Kind);
        Assert.Equal(ImageOpenState.Refused, client.ImageOpen("p", "img").State);

        _ = Assert.Throws<FlashException>(() => client.GetSetting("ui.appearance"));
        _ = Assert.Throws<FlashException>(() => client.SetSetting("ui.appearance", "\"dark\""));
        _ = Assert.Throws<FlashException>(() => client.Home(5, false));
    }

    [Fact]
    public void CommandsPageJoinsAliasesAndHotkeysByItemKey()
    {
        _core.AliasList.Add(("pt", "apps:paint"));
        _core.HotkeyList.Add(("ctrl+alt+shift+F9", "apps:paint"));
        _core.HotkeyList.Add(("ctrl+alt+shift+F8", "commands:system.lock"));
        var commands = new CommandsPageModel(_core, Services());
        commands.Reload();
        Assert.Equal(2, commands.Rows.Count);
        Assert.Equal(["pt"], commands.Rows[0].Aliases);
        Assert.Equal("PAINT", commands.Rows[0].Title);
        Assert.True(commands.Rows[1].Missing);
        Assert.Equal("3 shortcuts point at items that are not installed", commands.DanglingLine);
    }

    [Fact]
    public void CommandsPagePopulatesInstalledAppsWithIconsAndMeaningfulCategories()
    {
        _core.CommandEntries.Add(new CommandEntry("commands:system.lock", "Lock", "", ""));
        _core.CommandEntries.Add(new CommandEntry("commands:windows.left_half", "Left Half", "", ""));
        _core.CommandEntries.Add(new CommandEntry("commands:clipboard.history", "Clipboard History", "", ""));
        _core.CommandEntries.Add(new CommandEntry("commands:dev.foo", "Dev Foo", "", ""));
        _core.AliasList.Add(("np", "apps:notepad"));
        var apps = new Flash.Kit.Apps.AppEntry[]
        {
            new("notepad", "Notepad", Flash.Kit.Apps.AppKind.Classic, @"C:\Windows\notepad.exe", 0, "1"),
            new("calc", "Calculator", Flash.Kit.Apps.AppKind.Packaged, null, 0, "1"),
        };
        var services = new SettingsServices
        {
            InstalledApps = () => apps,
            AppIconFile = id => id == "notepad" ? @"C:\cache\notepad.png" : null,
            TitleOf = _ => null,
        };
        var commands = new CommandsPageModel(_core, services);
        commands.Reload();

        var appRows = CommandsPageModel.Filter(commands.Rows, "", CommandSource.Apps);
        Assert.Equal(2, appRows.Count);
        Assert.Equal("Notepad", appRows[0].Title);
        Assert.Equal(["np"], appRows[0].Aliases);
        Assert.Equal(@"C:\cache\notepad.png", appRows[0].IconPath);
        Assert.Equal("Application", appRows[0].Category);
        Assert.Equal("Calculator", appRows[1].Title);
        Assert.Null(appRows[1].IconPath);

        Assert.Equal("System", commands.Rows.Single(r => r.ItemKey == "commands:system.lock").Category);
        Assert.Equal("Window Management", commands.Rows.Single(r => r.ItemKey == "commands:windows.left_half").Category);
        Assert.Equal("Clipboard", commands.Rows.Single(r => r.ItemKey == "commands:clipboard.history").Category);
        Assert.Equal("Developer", commands.Rows.Single(r => r.ItemKey == "commands:dev.foo").Category);
        Assert.DoesNotContain(commands.Rows, r => r.Category.Contains("Built-in command", StringComparison.OrdinalIgnoreCase));

        // Category search works in Filter.
        var wmMatches = CommandsPageModel.Filter(commands.Rows, "Window Management", null);
        Assert.Single(wmMatches);
        Assert.Equal("commands:windows.left_half", wmMatches[0].ItemKey);
    }

    [Fact]
    public void SettingsFilterPillCheckedFaceRendersAboveHover()
    {
        var xaml = File.ReadAllText(Path.Combine(AppRoot(), "Flash.App", "Look", "SettingsFluentStyles.xaml"));
        var start = xaml.IndexOf("x:Key=\"SettingsFilterPill\"", StringComparison.Ordinal);
        Assert.True(start >= 0);
        var end = xaml.IndexOf("</Style>", start, StringComparison.Ordinal);
        Assert.True(end > start);
        var style = xaml[start..end];
        var hoverPos = style.IndexOf("x:Name=\"Hover\"", StringComparison.Ordinal);
        var checkedFacePos = style.IndexOf("x:Name=\"CheckedFace\"", StringComparison.Ordinal);
        var labelPos = style.IndexOf("x:Name=\"Label\"", StringComparison.Ordinal);
        Assert.True(hoverPos > 0 && checkedFacePos > hoverPos && labelPos > checkedFacePos,
            "CheckedFace must sit above Hover and below Label so hovering a checked filter pill never obscures its accent fill.");
    }

    // The scan reads the sources from this file's own place.
    private static string AppRoot([CallerFilePath] string self = "") => Path.GetFullPath(Path.Combine(Path.GetDirectoryName(self)!, ".."));
}
