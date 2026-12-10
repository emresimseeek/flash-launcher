using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using static Flash.Kit.Tests.MultilineSurfaceTests;

namespace Flash.Kit.Tests;

/// <summary>
/// The multiline surface across changes: a choice in the picker before its answer, a result pane that follows
/// the answer rather than the field, the way back from a pushed list page, the one-line field's echo, a huge
/// paste, and a composition the surface waits for.
/// </summary>
public sealed class MultilineSurfaceFlowTests
{
    private static readonly BlockLayoutInfo _multiline = new(BlockLayoutKind.List, 0, 0, 0, false, HasFilter: true, MultilineInput: true);

    private static readonly IReadOnlyList<LayoutRecord> _englishChosen =
    [
        new(LayoutRecordKind.FilterPlaceholder, 0, 0, 0, "Target Language", ""),
        new(LayoutRecordKind.FilterOption, 0, 1, 0, "English", "en"),
        new(LayoutRecordKind.FilterOption, 0, 0, 0, "German", "de"),
    ];

    private static readonly IReadOnlyList<LayoutRecord> _germanChosen =
    [
        new(LayoutRecordKind.FilterPlaceholder, 0, 0, 0, "Target Language", ""),
        new(LayoutRecordKind.FilterOption, 0, 0, 0, "English", "en"),
        new(LayoutRecordKind.FilterOption, 0, 1, 0, "German", "de"),
    ];

    [Fact]
    public void AChosenTargetStaysChosenUntilItsAnswerArrives()
    {
        var core = new FakeCore { Layout = (_multiline, _englishChosen) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.TextChanged("hello");
        session.OnResults(new RowsBlock(core.LastQueryNo, 1, Row("HELLO", "A → English")));
        Assert.Null(session.PendingPluginFilter);

        session.ApplyPluginFilter("de");

        // The block shown still marks English; the picker and the header dropdown show German meanwhile.
        Assert.Equal("de", session.PendingPluginFilter);
        Assert.Equal(0, session.RichUi.ChosenFilterIndex(null));
        Assert.Equal(1, session.RichUi.ChosenFilterIndex(session.PendingPluginFilter));
        var waiting = MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi, session.PendingPluginFilter);
        Assert.Equal(1, waiting.SelectedOption);

        core.Layout = (_multiline, _germanChosen);
        session.OnResults(new RowsBlock(core.LastQueryNo, 2, Row("HALLO", "A → German")));
        Assert.Null(session.PendingPluginFilter);
        Assert.Equal(1, MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi, session.PendingPluginFilter).SelectedOption);
    }

    [Fact]
    public void AChosenValueTheOptionsDoNotHaveFallsBackToTheMarkedOne()
    {
        var state = PluginRichUiState.From(_multiline, _germanChosen);
        Assert.Equal(1, state.ChosenFilterIndex("fr"));
        Assert.Equal(0, state.ChosenFilterIndex("en"));
        Assert.Equal(-1, PluginRichUiState.Empty.ChosenFilterIndex("en"));
    }

    [Fact]
    public void LeavingTheScopeForgetsAChoiceStillOnItsWay()
    {
        var core = new FakeCore { Layout = (_multiline, _englishChosen) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.ApplyPluginFilter("de");

        session.LeaveScope();

        Assert.Null(session.PendingPluginFilter);
    }

    [Fact]
    public void TheResultPaneFollowsTheAnswerNotTheFieldAheadOfIt()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.OnResults(new RowsBlock(core.LastQueryNo, 1, Row("Type text to start", "Into English")));

        // The first keystroke: the prompt's row is still the hint, not a result in the result's style.
        session.TextChanged("h");
        var typing = MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi);
        Assert.True(typing.IsPrompt);
        Assert.False(typing.HasOutput);
        Assert.Equal("Type text to start", typing.OutputHint);
        Assert.Equal("", typing.SourceLabel);

        session.OnResults(new RowsBlock(core.LastQueryNo, 2, Row("H", "Turkish → English")));
        Assert.Equal("h", session.AnsweredText);

        // The field cleared: the last result stays until the prompt comes back, not shown as a hint.
        session.TextChanged("");
        var cleared = MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi);
        Assert.True(cleared.HasOutput);
        Assert.Equal("H", cleared.Output);
        Assert.Equal("Turkish → English", cleared.Route);

        session.OnResults(new RowsBlock(core.LastQueryNo, 3, Row("Type text to start", "Into English")));
        Assert.True(MultilineSurfaceModel.From(session.AnsweredText, session.Block, session.RichUi).IsPrompt);
    }

    [Fact]
    public void BackFromAPushedListPageTheTextTypedBeforeComesBack()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines#translate");
        session.TextChanged("first line\nsecond line");

        session.EnterPluginPageScope("tests/lines");
        Assert.Equal("", session.Text);
        session.TextChanged("ger");

        // No page model answers, so the page's way back is the plugin's root rows.
        Assert.True(session.LeavePluginPage());
        Assert.Equal(SearchScope.Plugin, session.Scope);
        Assert.Equal("tests/lines#translate", session.PluginId);
        Assert.Equal("first line\nsecond line", session.Text);
        Assert.Equal("first line\nsecond line", core.Searches[^1]);
    }

    [Fact]
    public void TheTextTypedBeforeAPageIsKeptOnlyForTheWayBackToThatPlugin()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.TextChanged("kept");
        session.EnterPluginPageScope("tests/lines");

        session.ReturnToPluginScope("tests/other");
        Assert.Equal("", session.Text);

        session.EnterPluginScope("tests/lines");
        session.TextChanged("kept");
        session.EnterPluginPageScope("tests/lines");
        session.LeaveScope();
        session.ReturnToPluginScope("tests/lines");
        Assert.Equal("", session.Text);
    }

    [Fact]
    public void AReloadedPluginsNewNameShowsOnTheNextScopeEntry()
    {
        var core = new FakeCore
        {
            Installed = { new InstalledPlugin(PluginState.Ready, false, "tests/lines", "Line Tool", "lt", "", "", "", "") },
        };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        Assert.Equal("Line Tool", session.PluginTitle);

        core.Installed[0] = core.Installed[0] with { Name = "Line Tool Two" };
        Assert.Equal("Line Tool", session.PluginTitle);

        session.EnterPluginScope("tests/lines");
        Assert.Equal("Line Tool Two", session.PluginTitle);
    }

    [Fact]
    public void TheOneLineFieldsEchoOfAWriteIsNotTheUsersText()
    {
        var echo = new OneLineEcho();
        echo.Wrote("first line", "first line");

        Assert.True(echo.IsEcho("first line"));
        // Once: the same text typed later is the user's.
        Assert.False(echo.IsEcho("first line"));

        echo.Wrote("first line", "first line");
        Assert.False(echo.IsEcho("first lines"));
        Assert.False(echo.IsEcho("first line"));
    }

    [Theory]
    [InlineData("first line\nsecond line")]
    [InlineData("first line\rsecond line")]
    public void AMultiLineWriteEchoesAsWhatTheFieldKeepsOfIt(string sent)
    {
        var echo = new OneLineEcho();

        // The field read back the whole text, and cut it to its first line only when it raised the change.
        echo.Wrote(sent, sent);
        Assert.True(echo.IsEcho("first line"));

        echo.Wrote(sent, "first line");
        Assert.True(echo.IsEcho("first line"));

        Assert.Equal("first line", OneLineEcho.FirstLine(sent));
        Assert.Equal("one", OneLineEcho.FirstLine("one"));
    }

    [Fact]
    public void AHugeClipboardIsCutBeforeItIsNormalizedAndFillsTheFieldTheSame()
    {
        var clipboard = string.Concat(Enumerable.Repeat("line € 👋\r\n", 200_000));
        var pasted = MultilineQuery.PasteText(clipboard);

        Assert.True(pasted.Length <= (2 * MultilineQuery.MaxBytes) + 2);
        Assert.DoesNotContain('\r', pasted);
        var whole = MultilineQuery.Insert("", 0, 0, MultilineQuery.Normalize(clipboard));
        var cut = MultilineQuery.Insert("", 0, 0, pasted);
        Assert.Equal(whole.Text, cut.Text);
        Assert.True(cut.Cut);
    }

    [Fact]
    public void ACutOfTheClipboardNeverEndsInHalfACharacter()
    {
        var keep = (2 * 8) + 2;
        var clipboard = new string('a', keep - 1) + "👋" + "tail";
        var pasted = MultilineQuery.PasteText(clipboard, 8);
        Assert.Equal(keep - 1, pasted.Length);
        Assert.False(char.IsHighSurrogate(pasted[^1]));

        Assert.Equal("a\nb", MultilineQuery.PasteText("a\r\nb"));
    }

    [Fact]
    public void ACompositionKeepsTheFieldItComposesInUnlessADocumentCoversIt()
    {
        Assert.True(MultilineSurfaceModel.Shown(wanted: false, shownNow: true, composing: true, pageOpen: false));
        Assert.False(MultilineSurfaceModel.Shown(wanted: true, shownNow: false, composing: true, pageOpen: false));
        Assert.False(MultilineSurfaceModel.Shown(wanted: false, shownNow: true, composing: true, pageOpen: true));
        Assert.True(MultilineSurfaceModel.Shown(wanted: true, shownNow: false, composing: false, pageOpen: false));
        Assert.False(MultilineSurfaceModel.Shown(wanted: false, shownNow: true, composing: false, pageOpen: false));
    }
}
