using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>
/// Which keys in the launcher's fields may run the selected row's shortcut: never a character AltGr types,
/// never Enter or a bare key, and in the multiline field never a key it edits with.
/// </summary>
public sealed class FieldShortcutsTests
{
    private const int Back = 0x08;
    private const int Enter = 0x0D;
    private const int End = 0x23;
    private const int Home = 0x24;
    private const int Left = 0x25;
    private const int Up = 0x26;
    private const int Right = 0x27;
    private const int Down = 0x28;
    private const int Delete = 0x2E;
    private const int KeyB = 0x42;
    private const int KeyE = 0x45;
    private const int KeyQ = 0x51;
    private const int KeyY = 0x59;
    private const int KeyZ = 0x5A;

    private static FieldKeyPress Press(
        int key,
        bool control = false,
        bool alt = false,
        bool rightAlt = false,
        bool typesCharacter = false,
        bool hasText = true,
        bool multiline = false,
        bool composing = false) =>
        new(key, control, alt, rightAlt, typesCharacter, hasText, multiline, composing);

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ACombinationWithCtrlOrAltReachesTheRow(bool multiline)
    {
        Assert.True(FieldShortcuts.MayReachRow(Press(KeyB, control: true, multiline: multiline)));
        Assert.True(FieldShortcuts.MayReachRow(Press(KeyB, alt: true, multiline: multiline)));
        Assert.True(FieldShortcuts.MayReachRow(Press(KeyE, control: true, alt: true, multiline: multiline)));
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void AltGrsCharactersStayTheFields(bool multiline)
    {
        // AltGr+Q is @ and AltGr+E is € on a Turkish Q keyboard; both arrive as Ctrl+Alt with the right Alt held.
        Assert.False(FieldShortcuts.MayReachRow(Press(KeyQ, control: true, alt: true, rightAlt: true, typesCharacter: true, multiline: multiline)));
        Assert.False(FieldShortcuts.MayReachRow(Press(KeyE, control: true, alt: true, rightAlt: true, multiline: multiline)));
        // Ctrl+Alt with the left keys types the same character on such a layout.
        Assert.False(FieldShortcuts.MayReachRow(Press(KeyQ, control: true, alt: true, typesCharacter: true, multiline: multiline)));
    }

    [Fact]
    public void AltGrIsTheRightAltOrACtrlAltThatTypesACharacter()
    {
        // The launcher's own Ctrl+K and Ctrl+, step aside for it as the row's shortcuts do.
        Assert.True(FieldShortcuts.IsAltGr(Press(KeyB, control: true, alt: true, rightAlt: true)));
        Assert.True(FieldShortcuts.IsAltGr(Press(KeyQ, control: true, alt: true, typesCharacter: true)));
        Assert.False(FieldShortcuts.IsAltGr(Press(KeyB, control: true, alt: true)));
        Assert.False(FieldShortcuts.IsAltGr(Press(KeyB, control: true, typesCharacter: true)));
    }

    [Fact]
    public void AltBackspaceWithTextStaysTheFieldsInBothFields()
    {
        Assert.False(FieldShortcuts.MayReachRow(Press(Back, alt: true, hasText: true)));
        Assert.False(FieldShortcuts.MayReachRow(Press(Back, alt: true, hasText: true, multiline: true)));
        Assert.True(FieldShortcuts.MayReachRow(Press(Back, alt: true, hasText: false, multiline: true)));
    }

    [Fact]
    public void TypingEnterAndACompositionNeverReachTheRow()
    {
        Assert.False(FieldShortcuts.MayReachRow(Press(KeyB)));
        Assert.False(FieldShortcuts.MayReachRow(Press(Enter, control: true)));
        Assert.False(FieldShortcuts.MayReachRow(Press(KeyB, control: true, composing: true)));
    }

    [Fact]
    public void CtrlBackspaceReachesTheRowOnlyFromAnEmptySearchField()
    {
        Assert.False(FieldShortcuts.MayReachRow(Press(Back, control: true, hasText: true)));
        Assert.True(FieldShortcuts.MayReachRow(Press(Back, control: true, hasText: false)));
        Assert.False(FieldShortcuts.MayReachRow(Press(Back, control: true, hasText: false, multiline: true)));
    }

    [Theory]
    [InlineData(KeyZ)]
    [InlineData(KeyY)]
    [InlineData(Left)]
    [InlineData(Right)]
    [InlineData(Up)]
    [InlineData(Down)]
    [InlineData(Back)]
    [InlineData(Delete)]
    [InlineData(Home)]
    [InlineData(End)]
    public void TheMultilineFieldKeepsItsEditingKeys(int key)
    {
        Assert.True(MultilineKeys.KeepsForEditing(key, control: true));
        Assert.False(FieldShortcuts.MayReachRow(Press(key, control: true, multiline: true)));
        Assert.False(FieldShortcuts.MayReachRow(Press(key, control: true, multiline: true, hasText: false)));
    }

    [Fact]
    public void HomeAndEndAreEditingKeysWithAnyModifierAndTheRestOnlyWithCtrl()
    {
        Assert.True(MultilineKeys.KeepsForEditing(Home, control: false));
        Assert.True(MultilineKeys.KeepsForEditing(End, control: false));
        Assert.False(FieldShortcuts.MayReachRow(Press(End, alt: true, multiline: true)));
        Assert.False(MultilineKeys.KeepsForEditing(KeyZ, control: false));
        Assert.False(MultilineKeys.KeepsForEditing(KeyB, control: true));
        // The search field leaves undo to the entry as before; only the multiline field keeps it.
        Assert.True(FieldShortcuts.MayReachRow(Press(KeyZ, control: true)));
    }
}
