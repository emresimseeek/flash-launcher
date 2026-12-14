using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// Ctrl+1 to Ctrl+9 open the list's first nine rows, as the Mac's Command digits do: the number row by position,
/// Ctrl alone, never AltGr or the numpad, block rows only (a header takes no digit) and nothing past the rows shown.
/// </summary>
public sealed class RowDigitsTests
{
    private const int VkDigit1 = 0x31;
    private const int VkDigit9 = 0x39;
    private const int VkNumpad1 = 0x61;
    private const uint ScanDigit1 = 0x02;
    private const uint ScanDigit9 = 0x0A;
    private const uint ScanKeyQ = 0x10;
    private const uint ScanNumpad1 = 0x4F;

    private readonly FakeTimers _timers = new();

    private static DigitKeyPress Press(
        int vk,
        uint scan,
        bool control = true,
        bool shift = false,
        bool alt = false,
        bool rightAlt = false,
        bool composing = false,
        bool multiline = false,
        bool extended = false) =>
        new(vk, scan, extended, control, shift, alt, rightAlt, composing, multiline);

    [Theory]
    [InlineData(1)]
    [InlineData(5)]
    [InlineData(9)]
    public void CtrlAndANumberRowKeyIsItsDigit(int digit)
    {
        var press = Press(VkDigit1 + digit - 1, ScanDigit1 + (uint)digit - 1);
        Assert.Equal(digit, RowDigits.DigitOf(press));
    }

    [Fact]
    public void ThePositionDecidesTheDigitWhateverTheLayoutsVirtualKey()
    {
        // AZERTY's number row types & é " without Shift; the scan code still says which key it is.
        Assert.Equal(1, RowDigits.DigitOf(Press(0xDF, ScanDigit1)));
        Assert.Equal(9, RowDigits.DigitOf(Press(0x00, ScanDigit9)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanKeyQ)));
    }

    [Fact]
    public void AnInjectedKeyWithoutAScanCodeFallsBackToItsVirtualKey()
    {
        Assert.Equal(1, RowDigits.DigitOf(Press(VkDigit1, 0)));
        Assert.Equal(9, RowDigits.DigitOf(Press(VkDigit9, 0)));
        Assert.Null(RowDigits.DigitOf(Press(0x30, 0)));
        Assert.Null(RowDigits.DigitOf(Press(0x41, 0)));
    }

    [Fact]
    public void AltGrNeverOpensARow()
    {
        // AltGr arrives as Ctrl+Alt (Turkish Q types { [ ] } on the number row with it); the right Alt alone says so too.
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1 + 6, ScanDigit1 + 6, alt: true)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1 + 6, ScanDigit1 + 6, rightAlt: true)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1 + 6, ScanDigit1 + 6, alt: true, rightAlt: true)));
    }

    [Fact]
    public void OnlyCtrlAloneCounts()
    {
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, control: false)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, shift: true)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, control: false, alt: true)));
    }

    [Fact]
    public void TheNumpadACompositionAndTheMultilineEditorKeepTheirKeys()
    {
        Assert.Null(RowDigits.DigitOf(Press(VkNumpad1, ScanNumpad1)));
        Assert.Null(RowDigits.DigitOf(Press(VkNumpad1, 0)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, extended: true)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, composing: true)));
        Assert.Null(RowDigits.DigitOf(Press(VkDigit1, ScanDigit1, multiline: true)));
    }

    [Fact]
    public void ADigitOpensTheBlockRowOneBelowIt()
    {
        var list = new DigitListState(RowCount: 12, IsLatest: true, IsUnselected: false, ShowsDigits: true);
        Assert.Equal(0, RowDigits.RowFor(1, list));
        Assert.Equal(8, RowDigits.RowFor(9, list));
    }

    [Fact]
    public void ADigitPastTheRowsShownOpensNothing()
    {
        var list = new DigitListState(RowCount: 3, IsLatest: true, IsUnselected: false, ShowsDigits: true);
        Assert.Equal(2, RowDigits.RowFor(3, list));
        Assert.Equal(-1, RowDigits.RowFor(4, list));
        Assert.Equal(-1, RowDigits.RowFor(9, list));
        Assert.Equal(-1, RowDigits.RowFor(0, list with { RowCount = 20 }));
        Assert.Equal(-1, RowDigits.RowFor(10, list with { RowCount = 20 }));
        Assert.Equal(-1, RowDigits.RowFor(1, list with { RowCount = 0 }));
    }

    [Fact]
    public void AStaleBlockAnUnarmedListOrAScopeWithoutDigitsOpensNothing()
    {
        var list = new DigitListState(RowCount: 5, IsLatest: true, IsUnselected: false, ShowsDigits: true);
        Assert.Equal(-1, RowDigits.RowFor(1, list with { IsLatest = false }));
        Assert.Equal(-1, RowDigits.RowFor(1, list with { IsUnselected = true }));
        Assert.Equal(-1, RowDigits.RowFor(1, list with { ShowsDigits = false }));
    }

    [Fact]
    public void TheFirstNineRowsCarryAKeycap()
    {
        Assert.Equal("Ctrl+1", RowDigits.CapOf(0, showsDigits: true));
        Assert.Equal("Ctrl+9", RowDigits.CapOf(8, showsDigits: true));
        Assert.Null(RowDigits.CapOf(9, showsDigits: true));
        Assert.Null(RowDigits.CapOf(-1, showsDigits: true));
        Assert.Null(RowDigits.CapOf(0, showsDigits: false));
        Assert.Equal("Control 3", RowDigits.SpokenOf(2, showsDigits: true));
        Assert.Null(RowDigits.SpokenOf(9, showsDigits: true));
    }

    [Fact]
    public void HeadersTakeNoDigitBecauseDigitsCountBlockRows()
    {
        // A section list draws headers between rows, but the digit is the block row's: Ctrl+3 opens block row 2,
        // which the list draws on its fifth line, under the second header.
        PluginListItem[] items = [new(true, -1, 0, "A"), new(false, 0, 0, ""), new(false, 1, 0, ""), new(true, -1, 1, "B"), new(false, 2, 1, "")];
        var list = new DigitListState(RowCount: 3, IsLatest: true, IsUnselected: false, ShowsDigits: true);
        var row = RowDigits.RowFor(3, list);
        Assert.Equal(2, row);
        Assert.Equal(4, PluginRichUiState.ListIndexOf(items, row));
        Assert.Equal(-1, RowDigits.RowFor(4, list));
    }

    [Fact]
    public void ALatestSearchBlockOpensItsRowsAndAnOlderOneDoesNot()
    {
        var core = new FakeCore();
        var s = new SearchSession(core, _timers, _ => { });
        s.TextChanged("p");
        s.OnResults(new FakeBlock(1, 1, ("Paint", SearchSession.AppKind), ("Photos", SearchSession.AppKind)));
        var state = RowDigits.StateOf(s);
        Assert.True(state.ShowsDigits);
        Assert.True(state.IsLatest);
        Assert.Equal(1, RowDigits.RowFor(2, state));
        Assert.Equal(-1, RowDigits.RowFor(3, state));

        // The next keystroke's block is not here yet: the rows on screen answer the previous query.
        s.TextChanged("pa");
        Assert.False(RowDigits.StateOf(s).IsLatest);
        Assert.Equal(-1, RowDigits.RowFor(1, RowDigits.StateOf(s)));
    }
}
