using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>Unit coverage for Wave 6A launcher polish: subtitles, Calculator Hero, Action Panel icons/danger, scope identity, and compact digits.</summary>
public sealed class Wave6ALauncherPolishTests
{
    private static ResultRecord Record(ushort kind, string title, string subtitle = "", string iconKey = "", string accessory = "") =>
        new(0, 1, kind, 1f, title, subtitle, iconKey, accessory, []);

    [Fact]
    public void RowSubtitleShowsFileParentFoldersAndShortensHome()
    {
        var withSubtitle = Record(RecordKinds.File, "README.md", @"C:\Users\emres\Dev\flash\repo");
        Assert.Equal(@"~\Dev\flash\repo", RowSubtitle.Display(withSubtitle, userHome: @"C:\Users\emres"));

        var fallbackPath = Record(RecordKinds.File, "README.md", "", @"C:\Users\emres\Documents\Project\README.md");
        Assert.Equal(@"~\Documents\Project", RowSubtitle.Display(fallbackPath, userHome: @"C:\Users\emres"));

        Assert.Equal("", RowSubtitle.Display(withSubtitle, suppressForNarrowList: true));
    }

    [Fact]
    public void RowSubtitleFormatsQuicklinkHostsAndNonRedundantCommandContext()
    {
        var link = Record(RecordKinds.Quicklink, "Google Search", "https://www.google.com/search?q={query}");
        Assert.Equal("google.com", RowSubtitle.Display(link));

        var pasteSeq = Record(RecordKinds.Command, "Paste Sequentially", "", "clipboard.paste_sequentially");
        Assert.Equal("Clipboard", RowSubtitle.Display(pasteSeq));

        var redundant = Record(RecordKinds.Command, "Clipboard History", "", "clipboard.history");
        Assert.Equal("", RowSubtitle.Display(redundant));
    }

    [Fact]
    public void RowSubtitleTitleMaxWidthLeavesRoomForSubtitles()
    {
        var withSub = RowSubtitle.TitleMaxWidth(750, hasSubtitle: true);
        var withoutSub = RowSubtitle.TitleMaxWidth(750, hasSubtitle: false);
        Assert.True(withSub > 140);
        Assert.True(withSub < withoutSub);
    }

    [Fact]
    public void CalcHeroTokenizesMathAndConversionOperators()
    {
        var math = CalcHero.TokenizeExpression("256 * 14");
        Assert.Equal(3, math.Count);
        Assert.Equal(("256", false), (math[0].Text, math[0].IsOperator));
        Assert.Equal((" \u00D7 ", true), (math[1].Text, math[1].IsOperator));
        Assert.Equal(("14", false), (math[2].Text, math[2].IsOperator));

        var fx = CalcHero.TokenizeExpression("4k usd to try");
        Assert.Equal(3, fx.Count);
        Assert.Equal(("4k usd", false), (fx[0].Text, fx[0].IsOperator));
        Assert.Equal((" to ", true), (fx[1].Text, fx[1].IsOperator));
        Assert.Equal(("try", false), (fx[2].Text, fx[2].IsOperator));
    }

    [Fact]
    public void CalcHeroDescribesMathAndCurrencyPills()
    {
        var math = CalcHero.Describe(CalcHero.From(Record(RecordKinds.Calculator, "3,584", "256 * 14"), "256 * 14"));
        Assert.Equal("Expression", math.LeftBadge);
        Assert.Equal("Result", math.RightBadge);
        Assert.Equal("", math.CenterCaption);

        var fx = CalcHero.Describe(CalcHero.From(
            Record(RecordKinds.Calculator, "205,001.77 TRY", "4k usd to try \u00B7 ECB reference rate via EUR", "", "15 Dec"),
            "4k usd to try"));
        Assert.Equal("US Dollar", fx.LeftBadge);
        Assert.Equal("Turkish Lira", fx.RightBadge);
        Assert.Equal("15 Dec \u00B7 ECB rate", fx.CenterCaption);
    }

    [Fact]
    public void CalcHeroSuppressesDuplicateRowOnlyInRootSearch()
    {
        var core = new FakeCore();
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        Assert.True(CalcHero.SuppressesRow(session, 0));
        Assert.False(CalcHero.SuppressesRow(session, 1));

        session.EnterScope(SearchScope.Calculator);
        Assert.False(CalcHero.SuppressesRow(session, 0));
    }

    [Fact]
    public void ActionGlyphsCoversEveryRowActionKindAndFlagsDestructiveDismiss()
    {
        foreach (var kind in Enum.GetValues<RowActionKind>())
        {
            var action = new RowAction(kind, Pick.Primary, null, "Test Action", "", false);
            var panelAction = PanelAction.From(action, null);
            Assert.True(Enum.IsDefined(ActionGlyphs.For(panelAction)));
        }

        var dismiss = PanelAction.From(new RowAction(RowActionKind.DismissWhatsNew, Pick.Primary, null, "Dismiss", "", false), null);
        Assert.True(dismiss.IsDestructive);
        Assert.Equal(ActionIcon.Dismiss, ActionGlyphs.For(dismiss));

        var copyAct = PanelAction.From(new RowAction(RowActionKind.Activate, Pick.Primary, null, "Copy Answer", "", false), null);
        Assert.Equal(ActionIcon.CopyText, ActionGlyphs.For(copyAct));

        var revealAct = PanelAction.From(new RowAction(RowActionKind.Activate, Pick.Alternate, null, "Show in File Explorer", "", false), null);
        Assert.Equal(ActionIcon.Folder, ActionGlyphs.For(revealAct));
    }

    [Fact]
    public void ScopeIdentityProvidesDistinctTitlesPlaceholdersAndBadges()
    {
        var files = ScopeIdentity.For(SearchScope.Files);
        Assert.Equal("Search Files", files.Title);
        Assert.Equal("Search files\u2026", files.Placeholder);
        Assert.Equal(BadgeTone.Azure, files.Tone);

        var snippets = ScopeIdentity.For(SearchScope.Snippets);
        Assert.Equal("Snippets", snippets.Title);
        Assert.Equal("Search snippets\u2026", snippets.Placeholder);

        var store = ScopeIdentity.For(SearchScope.Store);
        Assert.Equal("Plugin Store", store.Title);
        Assert.Equal("Search plugins\u2026", store.Placeholder);

        var plugin = ScopeIdentity.For(SearchScope.Plugin, "GitHub", "flash/github");
        Assert.Equal("GitHub", plugin.Title);
        Assert.Equal("Search GitHub\u2026", plugin.Placeholder);
    }

    [Fact]
    public void RowDigitsShortCapReturnsCompactSingleDigits()
    {
        Assert.Equal("1", RowDigits.ShortCapOf(0, showsDigits: true));
        Assert.Equal("9", RowDigits.ShortCapOf(8, showsDigits: true));
        Assert.Null(RowDigits.ShortCapOf(9, showsDigits: true));
        Assert.Null(RowDigits.ShortCapOf(0, showsDigits: false));
    }

    [Fact]
    public void CaptureAreaAndSelectionAiHaveDistinctGlyphs()
    {
        Assert.NotEqual(
            RowGlyphs.For(RecordKinds.Command, "capture.area"),
            RowGlyphs.For(RecordKinds.Command, "ai.selection_palette"));
    }
}
