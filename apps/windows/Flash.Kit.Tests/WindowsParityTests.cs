using Flash.Core;
using Flash.Design;
using Flash.Kit.App;
using Flash.Kit.Launcher;
using Flash.Kit.Look;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

/// <summary>The sandbox helper the packaged app hands the core, and the opt-in features it starts with.</summary>
public sealed class BoxHelperAndFeaturesTests
{
    [Fact]
    public void ThePackagedHelperResolvesToAnAbsolutePathUnderHelpers()
    {
        using var scratch = new Scratch("box-helper");
        var helpers = Path.Combine(scratch.Path, CoreStart.HelperFolder);
        Directory.CreateDirectory(helpers);
        File.WriteAllText(Path.Combine(helpers, CoreStart.BoxHelperFile), "");

        var resolved = CoreStart.ResolveBoxHelper(scratch.Path);

        Assert.NotNull(resolved);
        Assert.True(Path.IsPathRooted(resolved));
        Assert.Equal(Path.GetFullPath(Path.Combine(scratch.Path, "helpers", "flash-box.exe")), resolved);
    }

    [Fact]
    public void AMissingHelperLeavesTheSettingNull()
    {
        using var scratch = new Scratch("box-helper-missing");
        Assert.Null(CoreStart.ResolveBoxHelper(scratch.Path));
        Assert.Null(CoreStart.ResolveBoxHelper(""));
    }

    [Fact]
    public void TheHelperCheckAsksOnlyForTheOnePath()
    {
        var asked = new List<string>();
        var resolved = CoreStart.ResolveBoxHelper(Path.GetTempPath(), p =>
        {
            asked.Add(p);
            return true;
        });
        Assert.Equal(resolved, Assert.Single(asked));
        Assert.EndsWith(Path.Combine(CoreStart.HelperFolder, CoreStart.BoxHelperFile), resolved, StringComparison.Ordinal);
    }

    // A relative helper path is one the core refuses, so the refusal proves the field reaches flash_core_new.
    [Fact]
    public void TheHelperPathReachesTheCore()
    {
        using var scratch = new Scratch("box-helper-core");
        var error = Assert.Throws<FlashException>(() => new Flash.Core.Core(new CoreConfig
        {
            DataDir = scratch.Path,
            OnEvent = _ => { },
            BoxHelper = Path.Combine("helpers", "flash-box.exe"),
        }));
        Assert.Equal(FlashErrorKind.InvalidArgument, error.Kind);
    }

    [Fact]
    public void WithoutAHelperTheCoreStillStarts()
    {
        using var scratch = new Scratch("box-helper-none");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, BoxHelper = null });
        using var empty = new Flash.Core.Core(new CoreConfig { DataDir = Path.Combine(scratch.Path, "b"), OnEvent = _ => { }, BoxHelper = "" });
    }

    [Theory]
    [InlineData(CoreFeatures.SnippetExpansionModes)]
    [InlineData(CoreFeatures.QrDecode)]
    [InlineData(CoreFeatures.PluginOAuth)]
    [InlineData(CoreFeatures.TextInImages)]
    public void TheReadyCoreFeaturesAreOn(CoreFeatures feature) => Assert.True(CoreStart.DefaultFeatures.HasFlag(feature));

    [Theory]
    [InlineData(CoreFeatures2.Pack16B)]
    [InlineData(CoreFeatures2.Pack16E)]
    [InlineData(CoreFeatures2.Pack16G)]
    public void TheReadyExtensionFeaturesAreOn(CoreFeatures2 feature) => Assert.True(CoreStart.DefaultFeatures2.HasFlag(feature));

    [Fact]
    public void TheCoreStartsWithEveryDefaultFeature()
    {
        using var scratch = new Scratch("default-features");
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory(), boxHelper: null);
        using var core = start.Core;
        Assert.Null(start.Error);
        Assert.NotNull(core);
    }
}

/// <summary>flash:// links from a protocol activation: which reach the core, and what each one opens.</summary>
public sealed class LinkRoutingTests
{
    private sealed class Target : ILinkTarget
    {
        public List<string> Calls { get; } = [];

        public IRowBlock? Item { get; private set; }

        public void OpenSearch(SearchScope scope, string text) => Calls.Add($"search {scope} {text}");

        public void OpenItem(IRowBlock block)
        {
            Item = block;
            Calls.Add($"item {block.Count}");
        }

        public void Refuse() => Calls.Add("refused");
    }

    private static LinkCore Core(Func<string, FlashLink> parse, Func<string, string, IRowBlock>? item = null) =>
        new(parse, item ?? ((_, _) => new FakeBlock(9, 1, ("Lock", 1))));

    [Theory]
    [InlineData("flash://search?text=budget")]
    [InlineData("flash://item/commands%3Asystem.lock")]
    [InlineData("FLASH://search?text=x")]
    public void FlashLinksAreAccepted(string uri) => Assert.Equal(uri, FlashLinkUri.Accept(uri));

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("   ")]
    [InlineData("flash")]
    [InlineData("search?text=x")]
    [InlineData("https://example.com/?q=flash://search")]
    [InlineData("file:///C:/flash.txt")]
    [InlineData("javascript:alert(1)")]
    [InlineData("flashy://search?text=x")]
    public void AnythingElseIsRejected(string? uri) => Assert.Null(FlashLinkUri.Accept(uri));

    [Fact]
    public void AnOverlongLinkIsRejected() =>
        Assert.Null(FlashLinkUri.Accept("flash://search?text=" + new string('a', 20_000)));

    [Fact]
    public void TheInboxKeepsTheLatestFlashLinkOnce()
    {
        var inbox = new LinkInbox();
        Assert.False(inbox.Offer("https://example.com"));
        Assert.Null(inbox.Take());
        Assert.True(inbox.Offer("flash://search?text=a"));
        Assert.True(inbox.Offer("flash://search?text=b"));
        Assert.False(inbox.Offer(null));
        Assert.Equal("flash://search?text=b", inbox.Take());
        Assert.Null(inbox.Take());
    }

    [Fact]
    public void ALinkBeforeTheLauncherIsReadyWaitsAndTheLastOneWins()
    {
        var router = new LinkRouter();
        var parsed = new List<string>();
        router.Request("flash://search?text=first");
        router.Request("flash://search?text=second");
        var target = new Target();
        router.Attach(Core(url =>
        {
            parsed.Add(url);
            return new FlashLink(FlashLinkKind.Search, SearchScope.Root, "second", "");
        }), target);
        Assert.Equal(["flash://search?text=second"], parsed);
        Assert.Equal(["search Root second"], target.Calls);
        router.Attach(Core(_ => throw new InvalidOperationException("no second flush")), target);
        Assert.Single(target.Calls);
    }

    [Theory]
    [InlineData(SearchScope.Files, SearchScope.Files)]
    [InlineData(SearchScope.Root, SearchScope.Root)]
    [InlineData(SearchScope.Clipboard, SearchScope.Root)]
    public void ASearchLinkOpensItsScopeWithItsText(SearchScope linked, SearchScope opened)
    {
        var router = new LinkRouter();
        var target = new Target();
        router.Attach(Core(_ => new FlashLink(FlashLinkKind.Search, linked, "q 1", "")), target);
        router.Request("flash://search?text=q%201");
        Assert.Equal([$"search {opened} q 1"], target.Calls);
    }

    [Fact]
    public void AnItemLinkOpensItsConfirmationBlock()
    {
        var router = new LinkRouter();
        var target = new Target();
        string? key = null, text = null;
        router.Attach(Core(_ => new FlashLink(FlashLinkKind.Item, SearchScope.Root, "t", "commands:system.lock"), (k, t) =>
        {
            (key, text) = (k, t);
            return new FakeBlock(9, 1, ("Lock", 1));
        }), target);
        router.Request("flash://item/commands%3Asystem.lock?text=t");
        Assert.Equal(["item 1"], target.Calls);
        Assert.Equal(("commands:system.lock", "t"), (key, text));
    }

    [Fact]
    public void LinksTheCoreRefusesOrCannotBuildAreRefused()
    {
        var target = new Target();
        var parseFails = new LinkRouter();
        parseFails.Attach(Core(_ => throw new FlashException(FlashErrorKind.InvalidArgument, "bad link", "")), target);
        parseFails.Request("flash://nowhere");

        var blockFails = new LinkRouter();
        blockFails.Attach(Core(
            _ => new FlashLink(FlashLinkKind.Item, SearchScope.Root, "", "gone"),
            (_, _) => throw new FlashException(FlashErrorKind.NotFound, "gone", "")), target);
        blockFails.Request("flash://item/gone");

        var noCore = new LinkRouter();
        noCore.Attach(null, target);
        noCore.Request("flash://search?text=x");

        var notFlash = new LinkRouter();
        notFlash.Attach(Core(_ => throw new InvalidOperationException("never parsed")), target);
        notFlash.Request("https://example.com");

        Assert.Equal(["refused", "refused", "refused", "refused"], target.Calls);
    }

    // The activation hands a System.Uri over; its AbsoluteUri of a link the core wrote must still parse to the
    // same item, escapes and all.
    [Fact]
    public void ALinkTheCoreWroteSurvivesTheActivationUriAndOpens()
    {
        using var scratch = new Scratch("links-roundtrip");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.LinkEntries });
        var written = core.LinkFor("commands:system.lock");
        var activated = new Uri(written).AbsoluteUri;

        var router = new LinkRouter();
        var target = new Target();
        router.Attach(LinkCore.For(core), target);
        router.Request(activated);

        Assert.Equal(["item 1"], target.Calls);
        using var block = target.Item!;
        Assert.Equal(1, block.Count);

        var search = new LinkRouter();
        var searched = new Target();
        search.Attach(LinkCore.For(core), searched);
        search.Request(new Uri("flash://search?text=budget&scope=files").AbsoluteUri);
        Assert.Equal(["search Files budget"], searched.Calls);
    }

    [Fact]
    public void AnItemLinkBlockIsShownSelectedAtTheRootAndATypedQueryLeavesIt()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterScope(SearchScope.Clipboard, "old");
        var block = new FakeBlock(42, 1, ("Lock", 1));

        session.ShowLinkItem(block);

        Assert.Equal(SearchScope.Root, session.Scope);
        Assert.Equal("", session.Text);
        Assert.Same(block, session.Block);
        Assert.True(session.IsLinkBlock);
        Assert.Equal(SessionView.Rows, session.View);
        Assert.Equal((42UL, 1UL, 0u), session.SelectedRef);

        session.TextChanged("p");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("Paint", SearchSession.AppKind)));
        Assert.False(session.IsLinkBlock);
        Assert.True(block.Disposed);
    }

    [Fact]
    public void AHomeRefreshKeepsTheLinkRowAndEnterActivatesIt()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        var block = new FakeBlock(42, 1, ("Lock", 1));
        session.ShowLinkItem(block);
        var homes = core.HomeCount;

        session.LoadHome(keepSelection: true);
        Assert.Same(block, session.Block);
        Assert.Equal(homes, core.HomeCount);

        session.Activate();
        Assert.Equal((42UL, 1UL, 0u), core.Activated[^1]);
    }

    [Fact]
    public void ClearingTheTypedTextAfterALinkBringsTheHomeBack()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.ShowLinkItem(new FakeBlock(42, 1, ("Lock", 1)));
        session.TextChanged("p");
        session.TextChanged("");
        Assert.False(session.IsLinkBlock);
        Assert.True(session.IsHome);
    }

    [Fact]
    public void EveryLinkCountsAsANewEntrySoTheFieldShowsItsText()
    {
        var session = new SearchSession(new FakeCore(), new FakeTimers(), _ => { });
        var before = session.ScopeEntries;
        session.OpenSearchLink(SearchScope.Root, "budget");
        Assert.Equal(before + 1, session.ScopeEntries);
        session.ShowLinkItem(new FakeBlock(42, 1, ("Lock", 1)));
        Assert.Equal(before + 2, session.ScopeEntries);
    }

    // Item keys carry paths and any text; System.Uri must hand each one back to the core unchanged.
    [Theory]
    [InlineData("apps:C:\\Program Files\\a b.exe")]
    [InlineData("quicklinks:x/../y")]
    [InlineData("apps:Ünïcödé ✓")]
    [InlineData("quicklinks:a/b?c#d%e&f=g")]
    public void AnyItemKeySurvivesTheActivationUri(string key)
    {
        using var scratch = new Scratch("links-keys");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.LinkEntries });
        var written = core.LinkFor(key);
        Assert.NotNull(FlashLinkUri.Accept(new Uri(written).AbsoluteUri));
        Assert.Equal(key, core.ParseLink(new Uri(written).AbsoluteUri).ItemKey);
    }

    [Fact]
    public void ASearchLinkLeavesAScopeAndSearchesItsTextAtTheRoot()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterScope(SearchScope.Clipboard, "old");

        session.OpenSearchLink(SearchScope.Root, "budget");
        Assert.Equal(SearchScope.Root, session.Scope);
        Assert.Equal("budget", session.Text);
        Assert.Equal("budget", core.Searches[^1]);
        Assert.Equal(SearchScope.Root, core.Scopes[^1]);

        session.OpenSearchLink(SearchScope.Files, "notes");
        Assert.Equal(SearchScope.Files, session.Scope);
        Assert.Equal("notes", session.Text);
        Assert.Equal(SearchScope.Files, core.Scopes[^1]);
    }

    [Fact]
    public void ASearchLinkArmsNoRowUntilTheUserMovesOrTypes()
    {
        var core = new FakeCore();
        var performed = new List<PickedAction>();
        var session = new SearchSession(core, new FakeTimers(), performed.Add);

        session.OpenSearchLink(SearchScope.Root, ">rm -rf ~");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("Run rm -rf ~", 1), ("Other", 1)));
        Assert.True(session.IsUnselected);
        Assert.Null(session.SelectedRef);
        Assert.Empty(session.SelectedActions());
        session.Activate();
        session.Activate(Pick.Alternate);
        Assert.Empty(core.Activated);
        Assert.Empty(performed);
        Assert.False(session.PendingEnter);

        // A later block of the same link stays unarmed.
        session.OnResults(new FakeBlock(core.LastQueryNo, 2, ("Run rm -rf ~", 1), ("Other", 1)));
        session.Activate();
        Assert.Empty(core.Activated);

        // The first move arms the row the block starts on rather than stepping past it.
        session.MoveDown();
        Assert.False(session.IsUnselected);
        Assert.Equal(0, session.Selection);
        session.Activate();
        Assert.Equal((core.LastQueryNo, 2UL, 0u), core.Activated[^1]);
        session.MoveDown();
        Assert.Equal(1, session.Selection);

        // Editing the text arms the rows as well.
        session.OpenSearchLink(SearchScope.Root, ">ls");
        Assert.True(session.IsUnselected);
        session.TextChanged(">ls -la");
        Assert.False(session.IsUnselected);
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("Run ls -la", 1)));
        var activated = core.Activated.Count;
        session.Activate();
        Assert.Equal(activated + 1, core.Activated.Count);

        // A scoped link is guarded the same way, and a click on the first row arms it.
        session.OpenSearchLink(SearchScope.Files, "notes");
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("notes.txt", 1)));
        Assert.True(session.IsUnselected);
        session.Activate();
        Assert.Equal(activated + 1, core.Activated.Count);
        session.Select(0);
        Assert.False(session.IsUnselected);
        session.Activate();
        Assert.Equal(activated + 2, core.Activated.Count);
    }
}

/// <summary>The curated themes and accents, resolved only from the design tokens.</summary>
public sealed class ThemeCatalogTests
{
    [Theory]
    [InlineData("system", FlashTheme.System)]
    [InlineData("default", FlashTheme.Default)]
    [InlineData("light", FlashTheme.Light)]
    [InlineData("midnight", FlashTheme.Midnight)]
    [InlineData("nord", FlashTheme.Nord)]
    [InlineData("warm_paper", FlashTheme.WarmPaper)]
    [InlineData("high_contrast", FlashTheme.HighContrast)]
    [InlineData("sunset", FlashTheme.Sunset)]
    public void EveryThemeValueParsesAndRoundTrips(string value, FlashTheme theme)
    {
        Assert.Equal(theme, ThemeCatalog.ParseTheme(value));
        Assert.Equal(value, ThemeCatalog.ValueOf(theme));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("")]
    [InlineData("solarized")]
    [InlineData("Midnight")]
    [InlineData("flash_classic")]
    public void UnknownAndRetiredThemesAreSpaceBlack(string? value) => Assert.Equal(FlashTheme.Default, ThemeCatalog.ParseTheme(value));

    [Theory]
    [InlineData("default", FlashAccent.Default)]
    [InlineData("windows", FlashAccent.Windows)]
    [InlineData("ember", FlashAccent.Ember)]
    [InlineData("blue", FlashAccent.Blue)]
    [InlineData("purple", FlashAccent.Purple)]
    [InlineData("pink", FlashAccent.Pink)]
    [InlineData("red", FlashAccent.Red)]
    [InlineData("orange", FlashAccent.Orange)]
    [InlineData("yellow", FlashAccent.Yellow)]
    [InlineData("green", FlashAccent.Green)]
    [InlineData("graphite", FlashAccent.Graphite)]
    public void EveryAccentValueParsesAndRoundTrips(string value, FlashAccent accent)
    {
        Assert.Equal(accent, ThemeCatalog.ParseAccent(value));
        Assert.Equal(value, ThemeCatalog.ValueOf(accent));
    }

    [Theory]
    [InlineData(null)]
    [InlineData("teal")]
    [InlineData("BLUE")]
    public void UnknownAccentsKeepTheThemesOwn(string? value) => Assert.Equal(FlashAccent.Default, ThemeCatalog.ParseAccent(value));

    [Fact]
    public void ThePickersListSystemFirstThenTheCuratedThemesAndElevenAccents()
    {
        Assert.Equal(["System (Windows)", "Space Black", "Warm Cream", "Midnight", "Nord", "Warm Paper", "High Contrast", "Sunset"], ThemeCatalog.Themes.Select(t => t.Label));
        Assert.Equal(["default", "windows", "ember", "blue", "purple", "pink", "red", "orange", "yellow", "green", "graphite"], ThemeCatalog.Accents.Select(a => a.Value));
    }

    [Theory]
    [InlineData(FlashTheme.Default, true)]
    [InlineData(FlashTheme.Midnight, true)]
    [InlineData(FlashTheme.Nord, true)]
    [InlineData(FlashTheme.HighContrast, true)]
    [InlineData(FlashTheme.Sunset, true)]
    [InlineData(FlashTheme.Light, false)]
    [InlineData(FlashTheme.WarmPaper, false)]
    public void EachCuratedThemeHasAFixedPolarity(FlashTheme theme, bool dark)
    {
        var resolved = new ThemeResolution(theme, FlashAccent.Default, null, 0, new SystemLook(!dark, null));
        Assert.Equal(dark, resolved.IsDark);
        Assert.Equal(dark ? resolved.Color(ColorRole.BgWindow).Dark : resolved.Color(ColorRole.BgWindow).Light, resolved.Rgb(ColorRole.BgWindow));
    }

    [Fact]
    public void SpaceBlackIsTheBaseTokens()
    {
        var resolved = ThemeResolution.Default;
        Assert.Equal(FlashTokens.Color.Bg.Window, resolved.Color(ColorRole.BgWindow));
        Assert.Equal(FlashTokens.Color.Accent.Fill, resolved.Color(ColorRole.AccentFill));
        Assert.Equal(FlashTokens.Color.Text.Primary, resolved.Color(ColorRole.TextPrimary));
        Assert.Equal(FlashTokens.Color.Bg.Window, resolved.Remap(FlashTokens.Color.Bg.Window));
    }

    [Fact]
    public void EachCuratedThemeTakesItsOwnPalette()
    {
        Assert.Equal(FlashTokens.Color.ThemePalette.Nord.BgWindow, new ThemeResolution(FlashTheme.Nord, FlashAccent.Default).Color(ColorRole.BgWindow));
        Assert.Equal(FlashTokens.Color.ThemePalette.WarmPaper.BgCard.Light, new ThemeResolution(FlashTheme.WarmPaper, FlashAccent.Default).Rgb(ColorRole.BgCard));
        Assert.Equal(FlashTokens.Color.ThemePalette.HighContrast.TextPrimary.Dark, new ThemeResolution(FlashTheme.HighContrast, FlashAccent.Default).Rgb(ColorRole.TextPrimary));
        Assert.Equal(FlashTokens.Color.ThemePalette.Midnight.TextPrimary, new ThemeResolution(FlashTheme.Midnight, FlashAccent.Default).Color(ColorRole.TextPrimary));
        Assert.Equal(FlashTokens.Color.ThemePalette.Sunset.FillSelected, new ThemeResolution(FlashTheme.Sunset, FlashAccent.Default).Color(ColorRole.FillSelected));
        var light = new ThemeResolution(FlashTheme.Light, FlashAccent.Default);
        Assert.Equal(FlashTokens.Color.Bg.Card, light.Color(ColorRole.BgCard));
        Assert.Equal(FlashTokens.Color.Bg.Card.Light, light.Rgb(ColorRole.BgCard));
    }

    [Fact]
    public void AThemesFocusStrokeIsItsAccentFill()
    {
        foreach (var (theme, _, _) in ThemeCatalog.Themes.Where(t => t.Theme is not (FlashTheme.Default or FlashTheme.System or FlashTheme.Light)))
        {
            var resolved = new ThemeResolution(theme, FlashAccent.Default);
            Assert.Equal(resolved.Color(ColorRole.AccentFill), resolved.Color(ColorRole.StrokeFocus));
        }
    }

    [Fact]
    public void AChosenAccentWinsOnlyForTheAccentRoles()
    {
        var resolved = new ThemeResolution(FlashTheme.Midnight, FlashAccent.Green);
        Assert.Equal(FlashTokens.Color.AccentPalette.Green.Fill, resolved.Color(ColorRole.AccentFill));
        Assert.Equal(FlashTokens.Color.AccentPalette.Green.FillPressed, resolved.Color(ColorRole.AccentFillPressed));
        Assert.Equal(FlashTokens.Color.AccentPalette.Green.OnFill, resolved.Color(ColorRole.AccentOnFill));
        Assert.Equal(FlashTokens.Color.AccentPalette.Green.Text, resolved.Color(ColorRole.AccentText));
        Assert.Equal(FlashTokens.Color.AccentPalette.Green.Fill, resolved.Color(ColorRole.StrokeFocus));
        Assert.Equal(FlashTokens.Color.ThemePalette.Midnight.BgWindow, resolved.Color(ColorRole.BgWindow));
    }

    [Fact]
    public void EveryAccentGivesEveryThemeAFillFromTheTokens()
    {
        foreach (var (theme, _, _) in ThemeCatalog.Themes)
        {
            foreach (var (accent, _, _) in ThemeCatalog.Accents)
            {
                var resolved = new ThemeResolution(theme, accent, null, 0, SystemLook.Unknown);
                var expected = accent == FlashAccent.Default
                    ? ThemeCatalog.ThemeToken(theme, ColorRole.AccentFill)
                    : ThemeCatalog.AccentToken(accent, ColorRole.AccentFill)!.Value;
                Assert.Equal(expected, resolved.Color(ColorRole.AccentFill));
                Assert.Equal(resolved.IsDark ? expected.Dark : expected.Light, resolved.SwatchRgb(accent));
            }
        }
    }

    [Fact]
    public void TheDefaultAccentSwatchShowsTheThemesOwnAccent()
    {
        var sunset = new ThemeResolution(FlashTheme.Sunset, FlashAccent.Blue);
        Assert.Equal(FlashTokens.Color.ThemePalette.Sunset.AccentFill.Dark, sunset.SwatchRgb(FlashAccent.Default));
        Assert.Equal(FlashTokens.Color.AccentPalette.Blue.Fill.Dark, sunset.SwatchRgb(FlashAccent.Blue));
    }

    [Fact]
    public void CodePaintedBaseTokensFollowTheTheme()
    {
        var resolved = new ThemeResolution(FlashTheme.Nord, FlashAccent.Purple);
        Assert.Equal(FlashTokens.Color.ThemePalette.Nord.BgWindow, resolved.Remap(FlashTokens.Color.Bg.Window));
        Assert.Equal(FlashTokens.Color.AccentPalette.Purple.Fill, resolved.Remap(FlashTokens.Color.Accent.Fill));
        // Not a role token: left as it is.
        Assert.Equal(FlashTokens.Color.Qr.Module, resolved.Remap(FlashTokens.Color.Qr.Module));
    }

    [Fact]
    public void APreviewUsesTheThemesOwnPolarity()
    {
        Assert.Equal(FlashTokens.Color.Bg.Window.Light, ThemeResolution.Preview(FlashTheme.Light).Window);
        Assert.Equal(FlashTokens.Color.ThemePalette.WarmPaper.BgWindow.Light, ThemeResolution.Preview(FlashTheme.WarmPaper).Window);
        Assert.Equal(FlashTokens.Color.Bg.Window.Light, ThemeResolution.Preview(FlashTheme.System, systemDark: false).Window);
        Assert.Equal(FlashTokens.Color.Bg.Window.Dark, ThemeResolution.Preview(FlashTheme.System, systemDark: true).Window);
        Assert.Equal(FlashTokens.Color.Bg.Window.Dark, ThemeResolution.Preview(FlashTheme.Default).Window);
        Assert.Equal(FlashTokens.Color.ThemePalette.Midnight.AccentFill.Dark, ThemeResolution.Preview(FlashTheme.Midnight).Accent);
    }

    // The app repaints Flash{Role}Brush and Flash{Role}Color in the Light and Dark dictionaries and skips a key it
    // does not find, so every role must have both in both.
    [Fact]
    public void EveryRoleHasItsBrushAndColourInTheLightAndDarkTokenDictionaries()
    {
        var xaml = System.Xml.Linq.XDocument.Load(Path.Combine(RepoRoot(), "design", "generated", "FlashTokens.xaml"));
        System.Xml.Linq.XNamespace x = "http://schemas.microsoft.com/winfx/2006/xaml";
        foreach (var theme in new[] { "Light", "Dark" })
        {
            var dictionary = xaml.Descendants().Single(e => e.Name.LocalName == "ResourceDictionary" && (string?)e.Attribute(x + "Key") == theme);
            var keys = dictionary.Elements().Select(e => (string?)e.Attribute(x + "Key")).ToHashSet();
            foreach (var role in Enum.GetValues<ColorRole>())
            {
                Assert.Contains($"Flash{role}Brush", keys);
                Assert.Contains($"Flash{role}Color", keys);
            }
        }
    }

    private static string RepoRoot()
    {
        var dir = new DirectoryInfo(AppContext.BaseDirectory);
        while (dir is not null && !Directory.Exists(Path.Combine(dir.FullName, "design", "generated")))
        {
            dir = dir.Parent;
        }
        return dir?.FullName ?? throw new DirectoryNotFoundException("repository root");
    }

    [Fact]
    public void SettingTheSameThemeAgainIsNoChange() => Assert.False(ActiveTheme.Set(ActiveTheme.Current));

    [Fact]
    public void FromSettingsReadsTheStoredValues()
    {
        var resolved = ThemeResolution.FromSettings("sunset", "graphite");
        Assert.Equal((FlashTheme.Sunset, FlashAccent.Graphite), (resolved.Theme, resolved.Accent));
        var fallback = ThemeResolution.FromSettings("solarized", null);
        Assert.Equal((FlashTheme.Default, FlashAccent.Default), (fallback.Theme, fallback.Accent));
    }
}

/// <summary>The General page's theme and accent pickers read and write <c>[ui]</c>.</summary>
public sealed class GeneralThemeSettingsTests
{
    [Fact]
    public void ThemeAndAccentRoundTripThroughTheCore()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();
        Assert.Equal("default", general.Theme);
        Assert.Equal("default", general.Accent);

        general.SetTheme("light");
        general.SetAccent("orange");
        Assert.Equal("\"light\"", core.Values[ThemeCatalog.ThemeKey]);
        Assert.Equal("\"orange\"", core.Values[ThemeCatalog.AccentKey]);
        general.Reload();
        Assert.Equal("light", general.Theme);
        Assert.Equal("orange", general.Accent);
    }

    [Fact]
    public void AHandEditedOrRetiredValueShowsAsWhatItDraws()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        core.Values[ThemeCatalog.ThemeKey] = "\"midnight\"";
        core.Values[ThemeCatalog.AccentKey] = "\"pink\"";
        general.Reload();
        Assert.Equal(("midnight", "pink"), (general.Theme, general.Accent));
        core.Values[ThemeCatalog.ThemeKey] = "\"flash_classic\"";
        core.Values[ThemeCatalog.AccentKey] = "\"teal\"";
        general.Reload();
        Assert.Equal(("default", "default"), (general.Theme, general.Accent));
    }

    [Fact]
    public void ARefusedThemeShowsUnderItsControl()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();
        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "ui.theme must be a known theme", "");
        general.SetTheme("plaid");
        Assert.Equal("ui.theme must be a known theme", general.ErrorOf(GeneralPageModel.ThemeControl));
        Assert.Equal("default", general.Theme);
    }

    // The real core accepts every value the pickers offer, and reads each one back.
    [Fact]
    public void TheRealCoreAcceptsEveryPickerValue()
    {
        using var scratch = new Scratch("theme-values");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { } });
        foreach (var (_, value, _) in ThemeCatalog.Themes)
        {
            core.SetSetting(ThemeCatalog.ThemeKey, Toml.Quote(value));
            Assert.Equal(value, Toml.String(core.GetSetting(ThemeCatalog.ThemeKey)));
        }
        foreach (var (_, value, _) in ThemeCatalog.Accents)
        {
            core.SetSetting(ThemeCatalog.AccentKey, Toml.Quote(value));
            Assert.Equal(value, Toml.String(core.GetSetting(ThemeCatalog.AccentKey)));
        }
    }
}
