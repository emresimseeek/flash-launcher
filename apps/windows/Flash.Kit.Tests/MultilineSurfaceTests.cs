using System.Text;
using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// The multiline plugin surface: when it stands in for the list, how the rows fill its panes, the query limit
/// and its cut, the counter, the keys, and the session flows it drives.
/// </summary>
public sealed class MultilineSurfaceTests
{
    private static readonly BlockLayoutInfo _multiline = new(BlockLayoutKind.List, 0, 0, 0, false, HasFilter: true, MultilineInput: true);

    private static readonly IReadOnlyList<LayoutRecord> _languageFilter =
    [
        new(LayoutRecordKind.FilterPlaceholder, 0, 0, 0, "Target Language", ""),
        new(LayoutRecordKind.FilterOption, 0, 0, 0, "Automatic", "default"),
        new(LayoutRecordKind.FilterOption, 0, 1, 0, "English", "en"),
        new(LayoutRecordKind.FilterOption, 0, 0, 0, "German", "de"),
    ];

    [Fact]
    public void AppliesOnlyToAMultilineListBlockOfThePluginScopeWithNoPageOpen()
    {
        Assert.True(MultilineSurfaceModel.Applies(true, false, true, _multiline));
        Assert.False(MultilineSurfaceModel.Applies(false, false, true, _multiline));
        Assert.False(MultilineSurfaceModel.Applies(true, true, true, _multiline));
        Assert.False(MultilineSurfaceModel.Applies(true, false, false, _multiline));
        Assert.False(MultilineSurfaceModel.Applies(true, false, true, _multiline with { MultilineInput = false }));
        Assert.False(MultilineSurfaceModel.Applies(true, false, true, _multiline with { Kind = BlockLayoutKind.Grid }));
        Assert.False(MultilineSurfaceModel.Applies(true, false, true, _multiline with { Kind = BlockLayoutKind.Dashboard }));
    }

    [Fact]
    public void LineBreaksNormalizeToLineFeeds()
    {
        Assert.Equal("a\nb\nc\n\nd", MultilineQuery.Normalize("a\r\nb\rc\n\r\nd"));
        Assert.Equal("plain", MultilineQuery.Normalize("plain"));
        Assert.Equal("", MultilineQuery.Normalize(""));
    }

    [Fact]
    public void TheLimitIsTheProtocolsSixteenKibibytes()
    {
        Assert.Equal(16 * 1024, MultilineQuery.MaxBytes);
        var fits = new string('a', MultilineQuery.MaxBytes);
        Assert.Same(fits, MultilineQuery.Cap(fits));
        Assert.False(MultilineQuery.IsOver(fits));
        Assert.Equal(MultilineQuery.MaxBytes, MultilineQuery.Cap(fits + "b").Length);
        Assert.True(MultilineQuery.IsOver(fits + "b"));
    }

    [Fact]
    public void TheCutCountsUtf8BytesAndNeverSplitsACharacter()
    {
        // Two-byte and three-byte letters: the budget is bytes, not UTF-16 units.
        Assert.Equal("éé", MultilineQuery.Cap("ééé", 5));
        Assert.Equal("€", MultilineQuery.Cap("€€", 5));
        // A surrogate pair (four bytes) is kept whole or dropped whole.
        Assert.Equal("a", MultilineQuery.Cap("a\U0001F600", 4));
        Assert.Equal("a\U0001F600", MultilineQuery.Cap("a\U0001F600", 5));
        // A letter with a combining accent stays together.
        Assert.Equal("x", MultilineQuery.Cap("xé", 2));
        Assert.Equal("xé", MultilineQuery.Cap("xé", 4));
        // A joined emoji sequence is one character.
        const string family = "\U0001F468‍\U0001F469‍\U0001F467";
        Assert.Equal("", MultilineQuery.Cap(family, Encoding.UTF8.GetByteCount(family) - 1));
        Assert.Equal(family, MultilineQuery.Cap(family, Encoding.UTF8.GetByteCount(family)));
        Assert.Equal("", MultilineQuery.Cap("abc", 0));
    }

    [Fact]
    public void AHugePasteIsCutToWhatTheFieldHasRoomFor()
    {
        var huge = string.Concat(Enumerable.Repeat("satır €\n", 200_000));
        var edit = MultilineQuery.Insert("ab", 1, 0, huge);

        Assert.True(edit.Cut);
        Assert.True(MultilineQuery.ByteCount(edit.Text) <= MultilineQuery.MaxBytes);
        Assert.True(MultilineQuery.ByteCount(edit.Text) > MultilineQuery.MaxBytes - 4);
        Assert.StartsWith("a", edit.Text, StringComparison.Ordinal);
        Assert.EndsWith("b", edit.Text, StringComparison.Ordinal);
        Assert.Equal(edit.Text.Length - 1, edit.Caret);
    }

    [Fact]
    public void APasteReplacesTheSelectionAndLeavesTheCaretAfterIt()
    {
        var edit = MultilineQuery.Insert("hello world", 6, 5, "there");
        Assert.Equal("hello there", edit.Text);
        Assert.Equal(11, edit.Caret);
        Assert.Equal("there", edit.Inserted);
        Assert.False(edit.Cut);

        var spare = MultilineQuery.Insert("abcd", 2, 0, "XYZ", maxBytes: 6);
        Assert.Equal("abXYcd", spare.Text);
        Assert.Equal(4, spare.Caret);
        Assert.Equal("XY", spare.Inserted);
        Assert.True(spare.Cut);

        // Replacing a selection frees its bytes first.
        var swap = MultilineQuery.Insert("abcdef", 0, 6, "123456", maxBytes: 6);
        Assert.Equal("123456", swap.Text);
        Assert.False(swap.Cut);

        // A full field takes nothing more, and an out-of-range selection is clamped.
        var full = MultilineQuery.Insert("abcdef", 99, 4, "x", maxBytes: 6);
        Assert.Equal("abcdef", full.Text);
        Assert.Equal(6, full.Caret);
        Assert.True(full.Cut);
    }

    [Fact]
    public void AnEditPastTheLimitKeepsOnlyWhatHasRoomWhereverTheCaretWas()
    {
        // A keystroke into a full field inserts nothing.
        var full = MultilineQuery.Fit("abcdef", "abcXdef", maxBytes: 6);
        Assert.Equal("abcdef", full.Text);
        Assert.Equal(3, full.Caret);
        Assert.True(full.Cut);

        // A drop in the middle is cut, and the text after it is kept.
        var drop = MultilineQuery.Fit("ab", "a12345b", maxBytes: 5);
        Assert.Equal("a123b", drop.Text);
        Assert.Equal(4, drop.Caret);
        Assert.Equal("123", drop.Inserted);

        // A replaced selection frees its room first.
        var swap = MultilineQuery.Fit("abcdef", "aXYZf", maxBytes: 6);
        Assert.Equal("aXYZf", swap.Text);
        Assert.False(swap.Cut);

        // A surrogate pair that differs only in its second half is replaced whole.
        var pair = MultilineQuery.Fit("x\U0001F600", "x\U0001F601", maxBytes: 4);
        Assert.Equal("x", pair.Text);
        Assert.True(pair.Cut);
        var pairFits = MultilineQuery.Fit("x\U0001F600", "x\U0001F601", maxBytes: 5);
        Assert.Equal("x\U0001F601", pairFits.Text);
    }

    [Fact]
    public void TheCounterCountsWhatTheEyeSeesAndSaysWhenTheLimitIsReached()
    {
        Assert.Equal("0 characters", MultilineQuery.Counter(""));
        Assert.Equal("1 character", MultilineQuery.Counter("a"));
        Assert.Equal("1 character", MultilineQuery.Counter("\U0001F600"));
        Assert.Equal("2 characters", MultilineQuery.Counter("xé"));
        // A Windows line break is one character, as the plugin receives it.
        Assert.Equal("3 characters", MultilineQuery.Counter("a\r\nb"));
        Assert.Equal("4 characters", MultilineQuery.Counter("abcd", maxBytes: 8));
        Assert.Equal("5 characters · limit reached", MultilineQuery.Counter("abcde", maxBytes: 8));
        Assert.False(MultilineQuery.AtLimit(new string('a', MultilineQuery.MaxBytes - 4)));
        Assert.True(MultilineQuery.AtLimit(new string('a', MultilineQuery.MaxBytes - 3)));
        Assert.True(MultilineQuery.AtLimit(new string('a', MultilineQuery.MaxBytes)));
    }

    [Theory]
    [InlineData(MultilineKeyName.Enter, false, false, false, false, MultilineKeyAction.Submit)]
    [InlineData(MultilineKeyName.Enter, false, true, false, false, MultilineKeyAction.SubmitAlternate)]
    [InlineData(MultilineKeyName.Enter, true, false, false, false, MultilineKeyAction.None)]
    [InlineData(MultilineKeyName.Enter, true, true, false, false, MultilineKeyAction.None)]
    [InlineData(MultilineKeyName.Enter, false, false, true, false, MultilineKeyAction.None)]
    [InlineData(MultilineKeyName.Enter, false, false, false, true, MultilineKeyAction.None)]
    [InlineData(MultilineKeyName.Escape, false, false, false, false, MultilineKeyAction.Escape)]
    [InlineData(MultilineKeyName.Escape, false, false, false, true, MultilineKeyAction.None)]
    [InlineData(MultilineKeyName.Other, false, false, false, false, MultilineKeyAction.None)]
    public void KeysSubmitOrLeaveTheTextBoxItsOwn(
        MultilineKeyName key, bool shift, bool control, bool alt, bool composing, MultilineKeyAction expected) =>
        Assert.Equal(expected, MultilineKeys.Decide(key, shift, control, alt, composing));

    [Fact]
    public void ABlankQueryShowsTheFirstRowAsTheHint()
    {
        var rich = PluginRichUiState.From(_multiline, _languageFilter);
        var block = new RowsBlock(1, 1, Row("Type text to start", "Into English"));

        var model = MultilineSurfaceModel.From("  \n ", block, rich);

        Assert.True(model.IsPrompt);
        Assert.False(model.HasOutput);
        Assert.Equal("Type text to start", model.OutputHint);
        Assert.Equal("Into English", model.Route);
        Assert.Equal("", model.SourceLabel);
        Assert.Equal("", model.Secondary);
    }

    [Fact]
    public void AResultFillsTheOutputRouteAndSecondaryLine()
    {
        var rich = PluginRichUiState.From(_multiline, _languageFilter);
        var block = new RowsBlock(1, 1,
            Row("Good morning", "Turkish → English · note"),
            Row("gud mor-ning", "Pronunciation"));

        var model = MultilineSurfaceModel.From("Günaydın", block, rich);

        Assert.False(model.IsPrompt);
        Assert.Equal("Good morning", model.Output);
        Assert.Equal("Turkish → English · note", model.Route);
        Assert.Equal("gud mor-ning", model.Secondary);
        Assert.Equal("Turkish", model.SourceLabel);
        Assert.Equal("Target Language", model.PickerLabel);
    }

    [Fact]
    public void ASecondRowEchoingTheResultIsNotRepeated()
    {
        var block = new RowsBlock(1, 1, Row("Same", "A → B"), Row("Same", "Again"));
        var model = MultilineSurfaceModel.From("text", block, PluginRichUiState.Empty);
        Assert.Equal("", model.Secondary);
    }

    [Fact]
    public void NoRowsShowsThePluginsEmptyTitleOrTheDefaultHint()
    {
        var withEmpty = PluginRichUiState.From(
            _multiline with { HasEmptyView = true },
            [new(LayoutRecordKind.EmptyState, 0, 0, 0, "Nothing to show\nTry other text", "")]);
        var model = MultilineSurfaceModel.From("text", new RowsBlock(1, 1), withEmpty);
        Assert.False(model.HasOutput);
        Assert.Equal("Nothing to show", model.OutputHint);

        var plain = MultilineSurfaceModel.From("text", null, PluginRichUiState.Empty);
        Assert.Equal(MultilineSurfaceModel.DefaultOutputHint, plain.OutputHint);
        Assert.False(plain.ShowsPicker);
        Assert.Equal(-1, plain.SelectedOption);
    }

    [Fact]
    public void ThePickerOffersTheFilterOptionsWithTheSelectedOneChosen()
    {
        var model = MultilineSurfaceModel.From("", null, PluginRichUiState.From(_multiline, _languageFilter));
        Assert.True(model.ShowsPicker);
        Assert.Equal(["default", "en", "de"], model.Options.Select(o => o.Value));
        Assert.Equal(1, model.SelectedOption);

        IReadOnlyList<LayoutRecord> noneSelected = [new(LayoutRecordKind.FilterOption, 0, 0, 0, "One", "1")];
        Assert.Equal(0, MultilineSurfaceModel.From("", null, PluginRichUiState.From(_multiline, noneSelected)).SelectedOption);
    }

    [Fact]
    public void TheChosenOptionIsTheOneTheCoreMarksInTheRowNotAFilterGroup()
    {
        // The second group's options carry its index in the flags; only the row marks the chosen one.
        IReadOnlyList<LayoutRecord> records =
        [
            new(LayoutRecordKind.FilterOption, 1, 0, 0, "English", "en"),
            new(LayoutRecordKind.FilterOption, 1, 1, 0, "German", "de"),
        ];
        var state = PluginRichUiState.From(_multiline, records);
        Assert.False(state.FilterOptions[0].Selected);
        Assert.True(state.FilterOptions[1].Selected);
        Assert.Equal(1, MultilineSurfaceModel.From("text", null, state).SelectedOption);
    }

    [Theory]
    [InlineData("Turkish → English", "Turkish")]
    [InlineData("Turkish → English · your key", "Turkish")]
    [InlineData("Detected Spanish → German", "Detected Spanish")]
    [InlineData("Into English", "")]
    [InlineData("→ English", "")]
    [InlineData("", "")]
    [InlineData("note · A → B", "")]
    public void TheSourceIsTheRouteLinesLeftSide(string route, string expected) =>
        Assert.Equal(expected, MultilineSurfaceModel.SourceOf(route));

    [Fact]
    public void TypingDrivesThePluginQueryAndEnterRunsTheFirstRow()
    {
        var core = new FakeCore { Layout = (_multiline, _languageFilter) };
        var picks = new List<PickedAction>();
        var session = new SearchSession(core, new FakeTimers(), picks.Add);
        session.EnterPluginScope("tests/lines");
        session.OnResults(new RowsBlock(core.LastQueryNo, 1, Row("Type text to start", "Into English")));
        Assert.True(MultilineSurfaceModel.Applies(session.InPluginScope, false, session.Block is not null, session.LayoutInfo));

        session.TextChanged(MultilineQuery.Normalize("first line\r\nsecond line"));
        Assert.Equal("first line\nsecond line", core.Searches[^1]);
        Assert.Equal(SearchScope.Plugin, core.Scopes[^1]);
        Assert.Equal("tests/lines", core.PluginSearches[^1]);

        session.OnResults(new RowsBlock(core.LastQueryNo, 2, Row("Result", "A → B"), Row("Extra", "Note")));
        session.Select(1);
        session.Select(0);
        session.Activate(Pick.Primary);

        Assert.Equal((core.LastQueryNo, 2ul, 0u), core.Activated[^1]);
        Assert.Equal(Pick.Primary, core.Picks[^1]);
        Assert.Single(picks);
    }

    [Fact]
    public void EnterBeforeTheAnswerArrivesRunsTheFirstRowOfThatAnswer()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.OnResults(new RowsBlock(core.LastQueryNo, 1, Row("Type text to start", "")));

        session.TextChanged("hello");
        session.Select(0);
        session.Activate(Pick.Primary);
        Assert.Empty(core.Activated);

        session.OnResults(new RowsBlock(core.LastQueryNo, 2, Row("Result", "A → B")));
        Assert.Equal((core.LastQueryNo, 2ul, 0u), core.Activated[^1]);
    }

    [Fact]
    public void ChoosingATargetSearchesAgainWithThatFilter()
    {
        var core = new FakeCore { Layout = (_multiline, _languageFilter) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.TextChanged("hello");
        var before = core.Searches.Count;

        session.ApplyPluginFilter("de");

        Assert.Equal(before + 1, core.Searches.Count);
        Assert.Equal("hello", core.Searches[^1]);
        Assert.Equal("de", core.PluginFilters[^1]);
        Assert.Equal("de", session.PluginFilter);
    }

    [Fact]
    public void EscClearsTheTextFirstThenLeavesTheScope()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines", "some\ntext");

        Assert.True(session.Escape());
        Assert.True(session.InPluginScope);
        Assert.Equal("", session.Text);

        Assert.True(session.Escape());
        Assert.False(session.InScope);
        Assert.False(MultilineSurfaceModel.Applies(session.InPluginScope, false, session.Block is not null, session.LayoutInfo));
    }

    [Fact]
    public void ABlockThatStopsAskingForMultilineInputTurnsTheSurfaceOff()
    {
        var core = new FakeCore { Layout = (_multiline, []) };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        session.EnterPluginScope("tests/lines");
        session.OnResults(new RowsBlock(core.LastQueryNo, 1, Row("One", "")));
        Assert.True(MultilineSurfaceModel.Applies(session.InPluginScope, false, session.Block is not null, session.LayoutInfo));

        core.Layout = (_multiline with { MultilineInput = false }, []);
        session.TextChanged("x");
        session.OnResults(new RowsBlock(core.LastQueryNo, 2, Row("Two", "")));
        Assert.False(MultilineSurfaceModel.Applies(session.InPluginScope, false, session.Block is not null, session.LayoutInfo));
    }

    [Fact]
    public void ThePluginTitleIsItsNameOrItsIdAndEmptyOutsideTheScope()
    {
        var core = new FakeCore
        {
            Installed = { new InstalledPlugin(PluginState.Ready, false, "tests/lines", "Line Tool", "lt", "", "", "", "") },
        };
        var session = new SearchSession(core, new FakeTimers(), _ => { });
        Assert.Equal("", session.PluginTitle);

        session.EnterPluginScope("tests/lines");
        Assert.Equal("Line Tool", session.PluginTitle);

        session.EnterPluginScope("tests/unknown");
        Assert.Equal("tests/unknown", session.PluginTitle);

        session.LeaveScope();
        Assert.Equal("", session.PluginTitle);
    }

    internal static ResultRecord Row(string title, string subtitle) => new(0, 1, 0, 1f, title, subtitle, "", "", []);

    internal sealed class RowsBlock(ulong queryNo, ulong blockNo, params ResultRecord[] rows) : IRowBlock
    {
        public ulong QueryNo => queryNo;

        public ulong BlockNo => blockNo;

        public int Count => rows.Length;

        public ResultRecord Record(int index) => rows[index];

        public void Dispose()
        {
        }
    }
}
