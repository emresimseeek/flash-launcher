namespace Flash.Kit.QuickLook;

/// <summary>A key as the low-level hook saw it.</summary>
/// <param name="VirtualKey">The virtual-key code.</param>
/// <param name="IsUp">Whether the key went up.</param>
/// <param name="IsInjected">Whether a program sent it (Flash's own keys and other tools' are never taken).</param>
/// <param name="HasModifier">Whether Ctrl, Alt, Shift or Windows was held.</param>
/// <param name="IsRepeat">Whether it is an auto-repeat of a key already down.</param>
public readonly record struct QuickLookKey(int VirtualKey, bool IsUp, bool IsInjected, bool HasModifier, bool IsRepeat = false);

/// <summary>The window classes around the keyboard focus when the key arrived.</summary>
/// <param name="ForegroundClass">The class of the foreground top-level window.</param>
/// <param name="FocusClass">The class of the window that has the keyboard focus.</param>
/// <param name="FocusParentClass">The class of that window's parent.</param>
public readonly record struct ExplorerFocus(string ForegroundClass, string FocusClass, string FocusParentClass);

/// <summary>What the hook does with a key.</summary>
public enum QuickLookDecision
{
    /// <summary>The key goes on untouched.</summary>
    Pass,

    /// <summary>Taken: open the preview for the selected item.</summary>
    Open,

    /// <summary>Taken: close the preview.</summary>
    Close,

    /// <summary>Goes on (File Explorer moves its selection), then the preview follows the new selection.</summary>
    Follow,

    /// <summary>Goes on (File Explorer opens the item), and the preview closes.</summary>
    CloseAndPass,
}

/// <summary>
/// Decides, from window classes alone, whether a key belongs to Space Quick Look. It acts only in a File Explorer
/// window whose keyboard focus is the file list itself (a <c>DirectUIHWND</c> inside <c>SHELLDLL_DefView</c>): a
/// rename box is an <c>Edit</c>, the address and search boxes are XAML islands, the navigation pane is a tree view
/// and file dialogs are not File Explorer frames, so none of them ever loses a key. Anything unknown passes.
/// The work is a few comparisons, as a low-level keyboard hook must return quickly.
/// </summary>
public static class SpaceQuickLookGuard
{
    /// <summary>VK_SPACE.</summary>
    public const int Space = 0x20;

    /// <summary>VK_ESCAPE.</summary>
    public const int Escape = 0x1B;

    /// <summary>VK_RETURN.</summary>
    public const int Enter = 0x0D;

    private static readonly HashSet<int> _navigation =
    [
        0x21, // VK_PRIOR
        0x22, // VK_NEXT
        0x23, // VK_END
        0x24, // VK_HOME
        0x25, // VK_LEFT
        0x26, // VK_UP
        0x27, // VK_RIGHT
        0x28, // VK_DOWN
    ];

    /// <summary>Whether <paramref name="className"/> is a File Explorer frame window.</summary>
    public static bool IsExplorerFrame(string? className) => className is "CabinetWClass" or "ExploreWClass";

    /// <summary>Whether the focus is File Explorer's file list (not a rename box, search box, address bar or tree).</summary>
    public static bool IsItemView(ExplorerFocus focus) =>
        IsExplorerFrame(focus.ForegroundClass)
        && focus.FocusClass == "DirectUIHWND"
        && focus.FocusParentClass == "SHELLDLL_DefView";

    /// <summary>Decides what happens to <paramref name="key"/>.</summary>
    public static QuickLookDecision Decide(QuickLookKey key, ExplorerFocus focus, bool enabled, bool gameMode, bool previewOpen)
    {
        if (!enabled || gameMode || key.IsInjected || !IsItemView(focus))
        {
            return QuickLookDecision.Pass;
        }
        if (key.VirtualKey == Space && !key.HasModifier)
        {
            if (key.IsUp || key.IsRepeat)
            {
                return QuickLookDecision.Pass;
            }
            return previewOpen ? QuickLookDecision.Close : QuickLookDecision.Open;
        }
        if (!previewOpen || key.HasModifier)
        {
            return QuickLookDecision.Pass;
        }
        if (key.VirtualKey == Escape && !key.IsUp)
        {
            return QuickLookDecision.Close;
        }
        if (key.VirtualKey == Enter && !key.IsUp)
        {
            return QuickLookDecision.CloseAndPass;
        }
        // On the key's release File Explorer has already moved its selection.
        return key.IsUp && _navigation.Contains(key.VirtualKey) ? QuickLookDecision.Follow : QuickLookDecision.Pass;
    }
}
