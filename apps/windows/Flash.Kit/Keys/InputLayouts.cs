namespace Flash.Kit.Keys;

/// <summary>Which input locales may compose text through an input method.</summary>
public static class InputLayouts
{
    // Primary language ids (the low ten bits of a language id) whose default input profiles in Windows
    // are input methods: Chinese, Japanese, Korean, Vietnamese (Telex), Amharic, Tigrinya and Yi.
    private const int Chinese = 0x04;
    private const int Japanese = 0x11;
    private const int Korean = 0x12;
    private const int Vietnamese = 0x2A;
    private const int Amharic = 0x5E;
    private const int Tigrinya = 0x73;
    private const int Yi = 0x78;

    /// <summary>
    /// Whether keys typed on <paramref name="layout"/> (an input locale identifier: the language id in the
    /// low word, the layout in the high word) may be an input method's composition. ImmIsIME is not used:
    /// it reported a plain US layout as an input method on a machine with no input method installed, so
    /// no keyword ever matched. A language whose default Windows input profiles include an input method
    /// counts whichever of its layouts is on, so a plain keyboard of such a language misses expansions;
    /// a legacy input method carries 0xE in the high word's top four bits. Not covered: an input method
    /// added to another language (an Indic phonetic one, say) is not recognised by its language, so its
    /// keys may map as typing. A switch inside one window is caught by the watcher, which reads the layout
    /// again before an expansion.
    /// </summary>
    public static bool IsImeLayout(nint layout)
    {
        var value = (ulong)layout;
        if (((value >> 28) & 0xF) == 0xE)
        {
            return true;
        }
        var primary = (int)(value & 0x3FF);
        return primary is Chinese or Japanese or Korean or Vietnamese or Amharic or Tigrinya or Yi;
    }
}
