using Flash.Core;
using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.Clipboard;
using Flash.Kit.Launcher;
using E = Flash.Design.FlashTokens.Emoji;
using RowsBlock = Flash.Kit.Tests.MultilineSurfaceTests.RowsBlock;

namespace Flash.Kit.Tests;

/// <summary>The calculator hero, the clipboard inspector and the emoji grid: what they show and their keys.</summary>
public sealed class LauncherSurfacesTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();

    private SearchSession Session() => new(_core, _timers, _ => { });

    private static ResultRecord Record(ushort kind, string title, string subtitle = "", string accessory = "") =>
        new(0, 1, kind, 1f, title, subtitle, "", accessory, []);

    private static RowsBlock Tiles(ulong queryNo, int count) =>
        new(queryNo, 1, [.. Enumerable.Range(0, count).Select(i => Record(RecordKinds.Emoji, $"e{i}", $"emoji {i}", "Smileys & Emotion"))]);

    [Theory]
    [InlineData(8, GridMove.Right, 9)]
    [InlineData(0, GridMove.Left, 0)]
    [InlineData(19, GridMove.Right, 19)]
    [InlineData(3, GridMove.Up, 3)]
    [InlineData(12, GridMove.Up, 3)]
    [InlineData(3, GridMove.Down, 12)]
    [InlineData(12, GridMove.Down, 19)]
    [InlineData(18, GridMove.Down, 18)]
    [InlineData(19, GridMove.Down, 19)]
    public void EmojiArrowsStepTilesAndLines(int from, GridMove move, int to) =>
        Assert.Equal(to, EmojiGrid.Move(from, move, count: 20, columns: 9));

    [Fact]
    public void EmojiArrowsOnAnEmptyGridStayOnTheFirstTile() =>
        Assert.Equal(0, EmojiGrid.Move(4, GridMove.Down, count: 0, columns: 9));

    [Theory]
    [InlineData("", 1, "smileys")]
    [InlineData("", -1, "flags")]
    [InlineData("flags", 1, "")]
    [InlineData("people", -1, "smileys")]
    [InlineData("unknown", 1, "smileys")]
    public void EmojiCategoriesWrapBothWays(string from, int delta, string to) =>
        Assert.Equal(to, EmojiGrid.StepCategory(from, delta));

    [Fact]
    public void EmojiColumnsFollowTheWindowSize()
    {
        Assert.Equal((int)E.CompactColumns, EmojiGrid.Columns(LauncherWindowSize.Compact));
        Assert.Equal((int)E.Columns, EmojiGrid.Columns(LauncherWindowSize.Default));
        Assert.Equal((int)E.LargeColumns, EmojiGrid.Columns(LauncherWindowSize.Large));
        Assert.Equal(3, EmojiGrid.Lines(19, 9));
        Assert.Equal(0, EmojiGrid.Lines(0, 9));
    }

    [Fact]
    public void EmojiShortcodeIsTheLowerCaseNameBetweenColons()
    {
        Assert.Equal(":grinning_face:", EmojiGrid.Shortcode("Grinning Face"));
        Assert.Equal("", EmojiGrid.Shortcode(""));
    }

    [Fact]
    public void TabInTheEmojiScopeStepsTheCategoryAndSearchesAgain()
    {
        var s = Session();
        s.EnterScope(SearchScope.Emoji);
        Assert.Equal((ClipKinds.All, ""), _core.Filters[^1]);

        Assert.True(s.StepFilter(backwards: false));
        Assert.Equal("smileys", s.EmojiCategory);
        Assert.Equal((ClipKinds.All, "smileys"), _core.Filters[^1]);

        // Typed text keeps the category.
        s.TextChanged("cat");
        Assert.Equal((ClipKinds.All, "smileys"), _core.Filters[^1]);
        Assert.Equal("cat", _core.Searches[^1]);

        Assert.True(s.StepFilter(backwards: true));
        Assert.Equal("", s.EmojiCategory);
        Assert.Equal("cat", _core.Searches[^1]);
    }

    [Fact]
    public void TabInTheClipboardScopeStepsTheKindFilter()
    {
        var s = Session();
        s.EnterClipboardScope();
        Assert.True(s.StepFilter(backwards: false));
        Assert.Equal(ClipKindFilter.Text, s.ClipFilter);
        Assert.Equal((ClipKinds.Text, ""), _core.Filters[^1]);

        Assert.True(s.StepFilter(backwards: true));
        Assert.True(s.StepFilter(backwards: true));
        Assert.Equal(ClipKindFilter.Files, s.ClipFilter);
        Assert.Equal((ClipKinds.Files, ""), _core.Filters[^1]);
    }

    [Fact]
    public void TabOutsideAFilteredScopeIsNotTaken()
    {
        var s = Session();
        var searches = _core.Searches.Count;
        Assert.False(s.StepFilter(backwards: false));
        s.EnterScope(SearchScope.Calculator);
        Assert.False(s.StepFilter(backwards: false));
        Assert.Equal(searches + 1, _core.Searches.Count);
    }

    [Fact]
    public void AFilterChangeStartsFromTheFirstTile()
    {
        var s = Session();
        s.EnterScope(SearchScope.Emoji);
        s.OnResults(Tiles(_core.LastQueryNo, 20));
        s.Select(5);
        s.SetEmojiCategory("food");
        Assert.Equal(0, s.Selection);
        Assert.Equal((ClipKinds.All, "food"), _core.Filters[^1]);
    }

    [Fact]
    public void TheClipboardScopeOpensStudioSizedAndLeavingResetsIt()
    {
        var s = Session();
        s.EnterClipboardScope();
        Assert.Equal(WindowPreset.Studio, s.ActiveWindowPreset);
        s.StepFilter(backwards: false);

        s.LeaveScope();
        Assert.Equal(WindowPreset.Default, s.ActiveWindowPreset);
        Assert.Equal(ClipKindFilter.All, s.ClipFilter);

        s.EnterClipboardScope();
        s.StepFilter(backwards: false);
        s.Clear();
        Assert.Equal(WindowPreset.Default, s.ActiveWindowPreset);
        Assert.Equal(ClipKindFilter.All, s.ClipFilter);

        s.EnterScope(SearchScope.Emoji);
        Assert.Equal(WindowPreset.Default, s.ActiveWindowPreset);
    }

    [Fact]
    public void EmojiArrowsMoveTheSessionByTileAndLine()
    {
        var s = Session();
        s.EnterScope(SearchScope.Emoji);
        s.EmojiColumns = 9;
        s.OnResults(Tiles(_core.LastQueryNo, 20));
        Assert.True(s.HasCellGrid);

        Assert.True(s.MoveRight());
        Assert.Equal(1, s.Selection);
        s.MoveDown();
        Assert.Equal(10, s.Selection);
        Assert.True(s.MoveLeft());
        Assert.Equal(9, s.Selection);
        s.MoveUp();
        Assert.Equal(0, s.Selection);
    }

    [Fact]
    public void CalcHeroSplitsTheRateNoteFromTheExpression()
    {
        Assert.Equal(("100 usd to try", "ECB reference rate via EUR"), CalcHero.Split("100 usd to try \u00B7 ECB reference rate via EUR"));
        Assert.Equal(("15% of 2400", ""), CalcHero.Split("15% of 2400"));
        Assert.Equal(("a", "b"), CalcHero.Split("a \u2022 b"));
    }

    [Fact]
    public void CalcHeroShowsACurrencyConversionWithItsFreshness()
    {
        var hero = CalcHero.From(Record(RecordKinds.Calculator, "4,123.45 TRY", "100 usd to try \u00B7 ECB reference rate via EUR", "Dec 9"), "100 usd to try");
        Assert.Equal(new CalcHeroContent(CalcHero.ConversionLabel, "100 usd to try", "ECB reference rate via EUR", "4,123.45 TRY", "DEC 9", true, false, false), hero);
    }

    [Fact]
    public void CalcHeroShowsAPlainCalculationAsAResult()
    {
        var hero = CalcHero.From(Record(RecordKinds.Calculator, "360", "15% of 2400"), "15% of 2400");
        Assert.Equal(new CalcHeroContent(CalcHero.ExpressionLabel, "15% of 2400", "", "360", CalcHero.ResultLabel, false, false, false), hero);

        // A unit conversion without a rate is still a conversion, and without freshness it has no live dot.
        var units = CalcHero.From(Record(RecordKinds.Calculator, "1.609 km", "1 mile to km"), "1 mile to km");
        Assert.Equal(CalcHero.ConversionLabel, units.Category);
        Assert.False(units.IsLive);
    }

    [Fact]
    public void CalcHeroTakesTheQueryWhenTheSubtitleIsEmptyAndMarksLongTexts()
    {
        var hero = CalcHero.From(Record(RecordKinds.Calculator, "1234567890123456", ""), "1234567890 + 1234567890123");
        Assert.Equal("1234567890 + 1234567890123", hero.Expression);
        Assert.True(hero.IsExpressionLong);
        Assert.True(hero.IsAnswerLong);
    }

    [Fact]
    public void CalcHeroRowIsTheTopAnswerOfARootQueryOrTheCalculatorSelection()
    {
        var s = Session();
        s.TextChanged("2+2");
        s.OnResults(new RowsBlock(_core.LastQueryNo, 1, Record(RecordKinds.Calculator, "4", "2+2"), Record(RecordKinds.App, "Calc")));
        Assert.Equal(0, CalcHero.RowOf(s));

        s.TextChanged("calc");
        s.OnResults(new RowsBlock(_core.LastQueryNo, 1, Record(RecordKinds.App, "Calc"), Record(RecordKinds.Calculator, "4", "2+2")));
        Assert.Equal(-1, CalcHero.RowOf(s));

        s.EnterScope(SearchScope.Calculator, "1+1");
        s.OnResults(new RowsBlock(_core.LastQueryNo, 1, Record(RecordKinds.Calculator, "2", "1+1"), Record(RecordKinds.Calculator, "4", "2+2")));
        s.Select(1);
        Assert.Equal(1, CalcHero.RowOf(s));

        s.EnterScope(SearchScope.Emoji);
        Assert.Equal(-1, CalcHero.RowOf(s));
    }

    [Fact]
    public void KindFilterStepsWrapAndMapToCoreKinds()
    {
        Assert.Equal(ClipKindFilter.Text, ClipKindFilters.Step(ClipKindFilter.All, 1));
        Assert.Equal(ClipKindFilter.Files, ClipKindFilters.Step(ClipKindFilter.All, -1));
        Assert.Equal(ClipKindFilter.All, ClipKindFilters.Step(ClipKindFilter.Files, 1));
        Assert.Equal(ClipKinds.Image, ClipKindFilters.Kinds(ClipKindFilter.Images));
        Assert.Equal(ClipKinds.All, ClipKindFilters.Kinds(ClipKindFilter.All));
        Assert.Equal(new[] { "All Types", "Text", "Images", "Files" }, ClipKindFilters.All.Select(ClipKindFilters.Title));
    }

    private static readonly DateTimeOffset _copiedAt = DateTimeOffset.FromUnixTimeMilliseconds(1_700_000_000_000);

    private static Clip TextClip(string text) =>
        new("a", ClipKind.Text, text, [], "Code.exe", null, null, null, _copiedAt, _copiedAt);

    private static readonly ClipFacts _facts = new(null, "C:\\Users\\demo");

    private static ClipPreview Built(Clip clip, ClipFacts? facts = null) => ClipPreviews.From(clip, facts ?? _facts).Preview;

    [Fact]
    public void AHexColourClipShowsASwatchAndItsValues()
    {
        var preview = Built(TextClip("#1d3b73"));
        Assert.Equal(ClipPreviewBody.Color, preview.Body);
        Assert.Equal(0x1D3B73u, preview.ColorRgb);
        Assert.Equal("#1D3B73\nrgb(29, 59, 115)", preview.Text);
        Assert.Equal("#1D3B73 \u00B7 rgb(29, 59, 115)", preview.Details);
        Assert.Equal("Color", preview.ContentType);
        Assert.True(preview.IsMonospace);
    }

    [Theory]
    [InlineData("#abc", 0xAABBCCu)]
    [InlineData("#1D3B73", 0x1D3B73u)]
    [InlineData("#11223344", 0x112233u)]
    public void HexColoursParseInEveryLength(string text, uint rgb) => Assert.Equal(rgb, ClipPreviews.ParseHexColor(text));

    [Theory]
    [InlineData("#12345")]
    [InlineData("123456")]
    [InlineData("#ggg")]
    [InlineData("#")]
    public void TextThatIsNoHexColourIsNoColour(string text) => Assert.Null(ClipPreviews.ParseHexColor(text));

    [Fact]
    public void CodeAndLinkClipsAreNamedAndCounted()
    {
        var code = Built(TextClip("cargo build --release\nls"));
        Assert.Equal(("Code", "24 chars \u00B7 2 lines", true, ""), (code.ContentType, code.Details, code.IsMonospace, code.LinkHost));

        var link = Built(TextClip("https://developer.apple.com/design"));
        Assert.Equal(("Link", "34 chars \u00B7 1 line", "developer.apple.com"), (link.ContentType, link.Details, link.LinkHost));

        var prose = Built(TextClip("Hello there"));
        Assert.Equal(("Plain Text", false), (prose.ContentType, prose.IsMonospace));
    }

    [Theory]
    [InlineData("a\n\nb\n", "4 lines")]
    [InlineData("\n", "2 lines")]
    [InlineData("", "1 line")]
    public void EveryLineBreakCountsALineEmptyOnesToo(string text, string lines) =>
        Assert.EndsWith(lines, Built(TextClip(text)).Details, StringComparison.Ordinal);

    [Fact]
    public void ACharacterIsWhatTheReaderSeesAndALongTextIsCut()
    {
        Assert.Equal("1 char \u00B7 1 line", Built(TextClip("\U0001F44B\U0001F3FD")).Details);
        var cut = Built(TextClip(new string('a', 20_000))).Text;
        Assert.Equal(16_384 + 3, cut.Length);
        Assert.EndsWith("\n\n\u2026", cut, StringComparison.Ordinal);
    }

    [Fact]
    public void PastTheCanvasCutTheRestCountsByUnit()
    {
        // Graphemes up to the cut, where each waving hand is one; past it every UTF-16 unit is one.
        var hands = string.Concat(Enumerable.Repeat("\U0001F44B", 8_192));
        Assert.StartsWith("8192 chars", Built(TextClip(hands)).Details, StringComparison.Ordinal);
        var longer = hands + new string('a', 100);
        Assert.StartsWith("8292 chars", Built(TextClip(longer)).Details, StringComparison.Ordinal);
    }

    [Fact]
    public void FileClipsShortenTheUserFolder()
    {
        var clip = new Clip("a", ClipKind.Files, "", ["C:\\Users\\demo\\Desktop\\a.txt", "D:\\b.txt", "C:\\Users\\demon\\c.txt"], null, null, null, null, _copiedAt, _copiedAt);
        var preview = Built(clip);
        Assert.Equal(ClipPreviewBody.Files, preview.Body);
        Assert.Equal("~\\Desktop\\a.txt\nD:\\b.txt\nC:\\Users\\demon\\c.txt", preview.Text);
        Assert.Equal("3 files", preview.Details);
    }

    [Fact]
    public void ImageClipsShowTheirFileAndPixelSize()
    {
        var clip = new Clip("a", ClipKind.Image, "", [], null, "C:\\data\\images\\a.png", null, null, _copiedAt, _copiedAt);
        var preview = Built(clip, _facts with { Pixels = (640, 480) });
        Assert.Equal((ClipPreviewBody.Image, "C:\\data\\images\\a.png", "640 \u00D7 480 px", "Image"), (preview.Body, preview.ImagePath, preview.Details, preview.ContentType));
        Assert.Equal((640, 480), preview.ImagePixels);
    }

    [Fact]
    public void AnImageWhoseFileCannotBeReadSaysSo()
    {
        var clip = new Clip("a", ClipKind.Image, "", [], null, "C:\\data\\images\\gone.png", null, null, _copiedAt, _copiedAt);
        // No size means the file's header could not be read: it is gone or is no PNG.
        var unread = Built(clip);
        Assert.Equal((ClipPreviewBody.Text, "Image preview unavailable", "Unavailable", "Image"), (unread.Body, unread.Text, unread.Details, unread.ContentType));
        Assert.Null(unread.ImagePath);
        Assert.Equal(ClipPreviewBody.Text, Built(clip with { ImagePath = null }, _facts with { Pixels = (640, 480) }).Body);
    }

    [Fact]
    public void TheUiThreadAddsTheSourceNameAndTheAge()
    {
        var read = ClipPreviews.From(TextClip("Hello there"), _facts);
        Assert.Equal("Code.exe", read.SourceApp);
        Assert.Equal(("", ""), (read.Preview.Source, read.Preview.Copied));
        var shown = ClipPreviews.Shown(read, "Visual Studio Code", "5 min ago");
        Assert.Equal(("Visual Studio Code", "5 min ago", "Plain Text"), (shown.Source, shown.Copied, shown.ContentType));
        Assert.Equal(ClipPreviews.UnknownSource, ClipPreviews.Shown(read, null, "").Source);
    }

    [Theory]
    [InlineData("5 min ago", "5 min ago")]
    [InlineData("  Yesterday ", "Yesterday")]
    [InlineData("Image 640\u00D7480 \u2022 3 h ago", "3 h ago")]
    [InlineData("3 lines \u00B7 2 days ago", "2 days ago")]
    [InlineData("", "")]
    [InlineData("  ", "")]
    public void TheAgeIsTheLastPartOfTheRowSubtitle(string subtitle, string age) =>
        Assert.Equal(age, ClipPreviews.CopiedAge(subtitle));

    [Fact]
    public void PngSizeComesFromTheHeader()
    {
        byte[] head = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52, 0, 0, 2, 0x80, 0, 0, 1, 0xE0];
        Assert.Equal(ClipPreviews.PngHeadLength, head.Length);
        Assert.Equal((640, 480), ClipPreviews.PngSize(head));
        head[1] = 0;
        Assert.Null(ClipPreviews.PngSize(head));
        Assert.Null(ClipPreviews.PngSize(head.AsSpan(0, 10)));
    }

    [Fact]
    public void ASourceIsNamedFromTheCatalogOrItsExe()
    {
        AppEntry[] catalog = [new("code", "Visual Studio Code", AppKind.Classic, "C:\\Apps\\Code.exe", 0, AppEntry.UnknownIconVersion)];
        Assert.Equal("Visual Studio Code", ClipPreviews.SourceName("Code.exe", catalog));
        Assert.Equal("notepad", ClipPreviews.SourceName("notepad.exe", catalog));
        Assert.Equal("Microsoft.Paint", ClipPreviews.SourceName("Microsoft.Paint", catalog));
        Assert.Null(ClipPreviews.SourceName(null, catalog));
    }

    [Fact]
    public void APlaceholderShowsTheRowWhileTheClipIsRead()
    {
        Assert.Equal(new ClipPreview(ClipPreviewBody.Text, "hello", 0, null, "Notes", ClipPreviews.UnknownSource, "", "", "", false), ClipPreviews.Placeholder("hello", "Notes"));
        Assert.Equal(ClipPreviewBody.Empty, ClipPreviews.Placeholder("", "").Body);
    }

    [Fact]
    public void TheInformationTableLeavesOutEmptyValues()
    {
        var preview = ClipPreviews.Shown(ClipPreviews.From(TextClip("Hello there"), _facts), "Terminal", "");
        var rows = ClipPreviews.Information(preview);
        Assert.Equal(["Application", "Content Type", "Details"], rows.Select(r => r.Key));
        Assert.Equal("Plain Text", rows[1].Value);
        Assert.Empty(ClipPreviews.Information(ClipPreview.Empty));
    }

    [Fact]
    public void TheHeroHintNamesTheRowsOwnActions()
    {
        Assert.Equal("↵ Copy Answer  ·  Ctrl ↵ Paste Answer", CalcHero.Hint(new FooterWords("Copy Answer", "Paste Answer", ["Ctrl", "↵"], "Control Enter")));
        Assert.Equal("↵ Copy Answer", CalcHero.Hint(new FooterWords("Copy Answer", null, [], "")));
        Assert.Equal("", CalcHero.Hint(FooterWords.None));
    }

    [Fact]
    public void TheStudioBodyFillsThePanelToTheFooter()
    {
        var standard = FlashTokens.Launcher.MaxVisibleRows * FlashTokens.Launcher.RowHeight;
        Assert.Equal(standard, ClipStudio.BodyHeight(0));
        Assert.Equal(600 - PanelFrame.ListChrome, ClipStudio.BodyHeight(600));
        Assert.Equal(FlashTokens.Launcher.RowHeight, ClipStudio.BodyHeight(PanelFrame.ListChrome));
        // The rows a panel counts fill the same body the studio does.
        Assert.Equal((int)Math.Floor(ClipStudio.BodyHeight(600) / FlashTokens.Launcher.RowHeight), PanelFrame.VisibleRows(600));
    }

    [Theory]
    [InlineData(0, 270)]
    [InlineData(200, 200)]
    [InlineData(750, 270)]
    [InlineData(751, 277)]
    [InlineData(880, 325)]
    [InlineData(946, 350)]
    [InlineData(1180, 350)]
    public void TheStudioListTakesItsShareOfAWidePanel(double panel, double list) =>
        Assert.Equal(list, ClipStudio.ListWidth(panel));

    [Fact]
    public void TheKindFilterKnowsItsPlace()
    {
        Assert.Equal([0, 1, 2, 3], ClipKindFilters.All.Select(ClipKindFilters.IndexOf));
        Assert.Equal(0, ClipKindFilters.IndexOf((ClipKindFilter)99));
    }

    private SearchSession ScopeSession(SearchScope scope)
    {
        var session = Session();
        session.EnterScope(scope);
        return session;
    }

    private static SurfaceKeyState Keys(bool shift = false, bool control = false, bool alt = false, bool actions = false, bool list = false) =>
        new(shift, control, alt, actions, list);

    [Theory]
    [InlineData(SearchScope.Emoji)]
    [InlineData(SearchScope.Clipboard)]
    public void TabStepsTheScopesFilterAndShiftTabStepsBack(SearchScope scope)
    {
        var session = ScopeSession(scope);
        Assert.Equal(SurfaceKeyAction.StepForward, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(), session));
        Assert.Equal(SurfaceKeyAction.StepBack, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(shift: true), session));
    }

    [Fact]
    public void TabWithAModifierOrTheActionsOpenIsTakenWithoutAStep()
    {
        var session = ScopeSession(SearchScope.Emoji);
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(control: true), session));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(alt: true), session));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(actions: true), session));
    }

    [Fact]
    public void CtrlPOpensTheKindListOnlyInTheClipboardHistory()
    {
        var clipboard = ScopeSession(SearchScope.Clipboard);
        Assert.Equal(SurfaceKeyAction.OpenKindFilter, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true), clipboard));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true, shift: true), clipboard));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true, alt: true), clipboard));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true, actions: true), clipboard));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(), clipboard));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true), ScopeSession(SearchScope.Emoji)));
    }

    [Fact]
    public void AnOpenKindListKeepsEveryKey()
    {
        var session = ScopeSession(SearchScope.Clipboard);
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Other, Keys(list: true), session));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(list: true), session));
    }

    [Fact]
    public void TabOnTheRootOpensTheClipboardOnlyWithoutAModifierOrTheActions()
    {
        var root = Session();
        root.TextChanged("abc");
        Assert.Equal(SurfaceKeyAction.OpenClipboard, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(), root));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(shift: true), root));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(control: true), root));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(alt: true), root));
        Assert.Equal(SurfaceKeyAction.Swallow, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(actions: true), root));
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.P, Keys(control: true), root));
    }

    [Fact]
    public void OutsideTheFilteredScopesAndDuringACompositionTheKeysPassOn()
    {
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(), ScopeSession(SearchScope.Files)));
        var composingRoot = Session();
        composingRoot.CompositionStarted();
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(), composingRoot));
        var composing = ScopeSession(SearchScope.Emoji);
        composing.CompositionStarted();
        Assert.Equal(SurfaceKeyAction.None, SurfaceKeys.Decide(SurfaceKeyName.Tab, Keys(), composing));
    }

    [Theory]
    [InlineData(0x43, true, true)]
    [InlineData(0x43, false, false)]
    [InlineData(0x11, false, true)]
    [InlineData(0xA2, false, true)]
    [InlineData(0x10, false, true)]
    [InlineData(0x12, false, true)]
    [InlineData(0x5B, false, true)]
    [InlineData(0x41, true, false)]
    [InlineData(0x28, false, false)]
    [InlineData(0x09, false, false)]
    [InlineData(0x0D, false, false)]
    public void SelectedTextKeepsOnlyTheCopyAndItsModifiers(int virtualKey, bool control, bool keeps) =>
        Assert.Equal(keeps, SurfaceKeys.KeepsInSelectedText(virtualKey, control));

    [Fact]
    public void HidingPutsTheRootsWindowSizeBack()
    {
        var session = ScopeSession(SearchScope.Clipboard);
        Assert.Equal(WindowPreset.Studio, session.ActiveWindowPreset);
        session.Clear();
        Assert.Equal(WindowPreset.Default, session.ActiveWindowPreset);
        Assert.Equal(ClipKindFilter.All, session.ClipFilter);
    }
}
