using Flash.Kit.HotKey;
using Flash.Kit.Support;
using Flash.Kit.Welcome;

namespace Flash.Kit.Tests;

/// <summary>The welcome window's four pages, its hotkey cards and its confetti.</summary>
public sealed class WelcomeWizardTests
{
    [Fact]
    public void PagesRunInOrderAndTheLastOneFinishes()
    {
        var store = new MemoryStore();
        var model = new WelcomeModel(store);
        var seen = new List<WelcomeStep>();
        model.StepChanged += seen.Add;
        Assert.Equal(WelcomeStep.Welcome, model.Step);
        Assert.False(model.CanGoBack);
        Assert.False(model.GoNext());
        Assert.False(model.GoNext());
        Assert.False(model.GoNext());
        Assert.Equal(WelcomeStep.Ready, model.Step);
        Assert.False(model.IsFinished);
        Assert.True(model.GoNext());
        Assert.True(model.IsFinished);
        Assert.Equal("1", store.Get(WelcomeModel.DoneKey));
        Assert.Equal([WelcomeStep.Hotkey, WelcomeStep.Setup, WelcomeStep.Ready], seen);
    }

    [Fact]
    public void BackStopsAtTheFirstPage()
    {
        var model = new WelcomeModel(new MemoryStore());
        model.GoBack();
        Assert.Equal(WelcomeStep.Welcome, model.Step);
        model.GoNext();
        model.GoNext();
        model.GoBack();
        Assert.Equal(WelcomeStep.Hotkey, model.Step);
        Assert.True(model.CanGoBack);
    }

    [Fact]
    public void PrimaryWordsAndStepLabelFollowThePage()
    {
        var model = new WelcomeModel(new MemoryStore());
        Assert.Equal(4, WelcomeModel.StepCount);
        Assert.Equal("Get Started", model.PrimaryTitle);
        Assert.Equal("Step 1 of 4", model.StepLabel);
        model.GoNext();
        Assert.Equal("Continue", model.PrimaryTitle);
        model.GoNext();
        Assert.Equal("Continue", model.PrimaryTitle);
        model.GoNext();
        Assert.Equal("Open Flash Now", model.PrimaryTitle);
        Assert.Equal("Step 4 of 4", model.StepLabel);
    }

    [Fact]
    public void FinishingFromAnyPageKeepsTheWindowAway()
    {
        var store = new MemoryStore();
        var model = new WelcomeModel(store);
        model.GoNext();
        model.Finish();
        Assert.True(model.IsFinished);
        Assert.False(WelcomeModel.ShouldShow(store, true, false, false, false));
    }

    [Theory]
    [InlineData("alt+Space", HotkeyChoice.AltSpace)]
    [InlineData("ctrl+Space", HotkeyChoice.CtrlSpace)]
    [InlineData("ctrl+alt+shift+F7", HotkeyChoice.Custom)]
    [InlineData("alt+shift+Space", HotkeyChoice.Custom)]
    public void RegisteredComboPicksItsCard(string combo, HotkeyChoice expected) =>
        Assert.Equal(expected, WelcomeModel.ChoiceOf(Combo.Parse(combo)));

    [Fact]
    public void NoRegisteredComboPicksTheDefaultCard() =>
        Assert.Equal(HotkeyChoice.AltSpace, WelcomeModel.ChoiceOf(null));

    [Fact]
    public void NoRepeatFlagDoesNotMakeAComboCustom() =>
        Assert.Equal(HotkeyChoice.AltSpace, WelcomeModel.ChoiceOf(new Combo(HotKeyModifiers.Alt | HotKeyModifiers.NoRepeat, "Space")));

    [Fact]
    public void FixedCardsCarryTheirCombos()
    {
        Assert.Equal("Alt+Space", WelcomeModel.ComboOf(HotkeyChoice.AltSpace)!.Display);
        Assert.Equal("Ctrl+Space", WelcomeModel.ComboOf(HotkeyChoice.CtrlSpace)!.Display);
        Assert.Null(WelcomeModel.ComboOf(HotkeyChoice.Custom));
    }

    [Fact]
    public void ReadyPageNamesTheComboAsKeycaps()
    {
        var combo = Combo.Parse("ctrl+alt+shift+F7");
        Assert.Equal(["Ctrl", "Alt", "Shift", "F7"], WelcomeModel.Keycaps(combo));
        Assert.Equal("Press Ctrl+Alt+Shift+F7 to open Flash", WelcomeModel.ReadyTitle(combo));
        Assert.Empty(WelcomeModel.Keycaps(null));
        Assert.Equal("Choose a shortcut to open Flash", WelcomeModel.ReadyTitle(null));
    }

    [Fact]
    public void FirstPageOffersThreeHighlights() =>
        Assert.Equal(["Instant Search", "Local AI & MCP", "Zero Telemetry"], WelcomeModel.Highlights);

    [Fact]
    public void ConfettiFallsAndEnds()
    {
        var field = new ConfettiField(width: 800, height: 500, count: 20, colours: 7, speed: 500, gravity: 900, duration: 2, seed: 7);
        Assert.Equal(20, field.Pieces.Count);
        Assert.All(field.Pieces, p => Assert.Equal(500, p.Y));
        Assert.All(field.Pieces, p => Assert.True(p.VelocityY < 0, "every piece starts upward"));
        Assert.All(field.Pieces, p => Assert.InRange(p.Colour, 0, 6));
        field.Advance(0.1);
        Assert.All(field.Pieces, p => Assert.True(p.Y < 500, "every piece rose first"));
        Assert.False(field.IsDone);
        field.Advance(2);
        Assert.True(field.IsDone);
        Assert.Equal(1, field.Progress);
        var before = field.Pieces[0];
        field.Advance(0.1);
        Assert.Equal(before, field.Pieces[0]);
    }

    [Fact]
    public void ConfettiBurstsFromBothLowerCornersInward()
    {
        var field = new ConfettiField(800, 500, 10, 7, 500, 900, 2, seed: 3);
        Assert.All(field.Pieces.Where((_, i) => i % 2 == 0), p => Assert.True(p.X == 0 && p.VelocityX > 0));
        Assert.All(field.Pieces.Where((_, i) => i % 2 == 1), p => Assert.True(p.X == 800 && p.VelocityX < 0));
    }

    [Fact]
    public void ConfettiWithTheSameSeedRepeats()
    {
        var a = new ConfettiField(800, 500, 12, 7, 500, 900, 2, seed: 11);
        var b = new ConfettiField(800, 500, 12, 7, 500, 900, 2, seed: 11);
        Assert.Equal(a.Pieces, b.Pieces);
    }
}
