namespace Flash.Kit.Launcher;

/// <summary>A key pressed in one of the launcher's text fields, with the modifiers held and the field's state.</summary>
/// <param name="VirtualKey">The Windows virtual-key code.</param>
/// <param name="Control">Ctrl is held (AltGr holds it too).</param>
/// <param name="Alt">Alt is held (AltGr holds it too).</param>
/// <param name="RightAlt">The right Alt key is held: AltGr on the layouts that have one.</param>
/// <param name="TypesCharacter">Ctrl+Alt with this key types a character on the current layout.</param>
/// <param name="FieldHasText">The field holds text.</param>
/// <param name="Multiline">The field is the multiline surface's, which keeps more keys for editing.</param>
/// <param name="Composing">An input method is composing in the field.</param>
public readonly record struct FieldKeyPress(
    int VirtualKey,
    bool Control,
    bool Alt,
    bool RightAlt,
    bool TypesCharacter,
    bool FieldHasText,
    bool Multiline,
    bool Composing);

/// <summary>Which keys pressed in a launcher text field may run a shortcut of the selected row.</summary>
public static class FieldShortcuts
{
    private const int Back = 0x08;
    private const int Enter = 0x0D;

    /// <summary>
    /// Only a combination with Ctrl or Alt can be an entry's shortcut: a bare key is typing, and Enter keeps its
    /// own path, which waits for a block still on its way. AltGr arrives as Ctrl+Alt, so a combination held with
    /// the right Alt key, or one that types a character on the layout (Ctrl+Alt+Q is @ on a Turkish Q keyboard),
    /// is the user's character. Ctrl+Backspace deletes a word while the field has text, so an entry gets it only
    /// from an empty field; the multiline field keeps its editing keys whatever it holds.
    /// </summary>
    public static bool MayReachRow(FieldKeyPress key)
    {
        if (key.Composing || key.VirtualKey == Enter || (!key.Control && !key.Alt) || IsAltGr(key))
        {
            return false;
        }
        if (key.VirtualKey == Back && key.FieldHasText)
        {
            return false;
        }
        return !key.Multiline || !MultilineKeys.KeepsForEditing(key.VirtualKey, key.Control);
    }

    /// <summary>
    /// Whether the key is AltGr typing a character rather than a Ctrl combination: the right Alt key is held, or
    /// Ctrl+Alt with the key types one on the layout. The launcher's own Ctrl shortcuts (the actions panel, the
    /// settings) leave such a key to the field too.
    /// </summary>
    public static bool IsAltGr(FieldKeyPress key) =>
        key.RightAlt || (key.Control && key.Alt && key.TypesCharacter);
}
