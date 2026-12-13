namespace Flash.Kit.Launcher;

/// <summary>The keys the built-in surfaces read before the search field does.</summary>
public enum SurfaceKeyName
{
    /// <summary>Any key the surfaces leave alone.</summary>
    Other,
    /// <summary>Tab, with or without Shift.</summary>
    Tab,
    /// <summary>The P key, for Ctrl+P.</summary>
    P,
}

/// <summary>What a surface key does.</summary>
public enum SurfaceKeyAction
{
    /// <summary>The key goes on to the field and the list.</summary>
    None,
    /// <summary>The key is taken and does nothing, so it neither moves the focus nor reaches the list.</summary>
    Swallow,
    /// <summary>The scope's filter steps forward: the next emoji category or clip kind.</summary>
    StepForward,
    /// <summary>The scope's filter steps back.</summary>
    StepBack,
    /// <summary>The clip kind list opens and takes the keys.</summary>
    OpenKindFilter,
    /// <summary>The clipboard history opens, searching what was typed.</summary>
    OpenClipboard,
    /// <summary>Quick AI opens with what was typed (<c>ai.quick_ai_tab</c> on and the query not empty).</summary>
    OpenQuickAi,
}

/// <summary>The modifiers and open parts a surface key arrives with.</summary>
/// <param name="IsShiftDown">Whether Shift is held.</param>
/// <param name="IsControlDown">Whether Ctrl is held; AltGr also arrives with it.</param>
/// <param name="IsAltDown">Whether Alt is held.</param>
/// <param name="IsActionsOpen">Whether the actions panel is open over the list.</param>
/// <param name="IsKindListOpen">Whether the clip kind list is dropped down.</param>
/// <param name="QuickAiTab">Whether <c>ai.quick_ai_tab</c> is on, so Tab on a typed root query asks the AI.</param>
public readonly record struct SurfaceKeyState(
    bool IsShiftDown,
    bool IsControlDown,
    bool IsAltDown,
    bool IsActionsOpen,
    bool IsKindListOpen,
    bool QuickAiTab = false);

/// <summary>
/// The surface keys, as on the Mac: Tab on the root query opens the clipboard history with what was typed; Tab and
/// Shift+Tab step the emoji category or the clip kind filter, with or without typed text; and Ctrl+P opens the kind
/// list. In those places Tab is always taken, so the focus never leaves the field, though a modifier or the open
/// actions panel stops it doing anything. A composition keeps its keys.
/// </summary>
public static class SurfaceKeys
{
    private const int Shift = 0x10;
    private const int Control = 0x11;
    private const int Menu = 0x12;
    private const int KeyC = 0x43;
    private const int LeftWindows = 0x5B;
    private const int RightWindows = 0x5C;
    private const int LeftShift = 0xA0;
    private const int RightMenu = 0xA5;

    /// <summary>
    /// Whether text selected with the pointer, which took the focus, keeps <paramref name="virtualKey"/>: Ctrl+C
    /// copies the selection, and a modifier alone waits for its key. Every other key goes back to the search field;
    /// moving the focus on Ctrl's own press would send the C after it there too.
    /// </summary>
    public static bool KeepsInSelectedText(int virtualKey, bool control) => virtualKey switch
    {
        Shift or Control or Menu or LeftWindows or RightWindows or (>= LeftShift and <= RightMenu) => true,
        KeyC => control,
        _ => false,
    };

    /// <summary>What <paramref name="key"/> does in <paramref name="session"/>'s scope.</summary>
    public static SurfaceKeyAction Decide(SurfaceKeyName key, SurfaceKeyState state, SearchSession session)
    {
        ArgumentNullException.ThrowIfNull(session);
        if (session.Composing)
        {
            return SurfaceKeyAction.None;
        }
        // While the kind list is open its own keys choose; none of them may also move or run a clip.
        if (state.IsKindListOpen)
        {
            return SurfaceKeyAction.Swallow;
        }
        if (key == SurfaceKeyName.Tab && !session.InScope)
        {
            var isPlain = state is { IsShiftDown: false, IsControlDown: false, IsAltDown: false, IsActionsOpen: false };
            // Opted in, a typed query is a question for Quick AI; an empty one still opens the history.
            if (isPlain && state.QuickAiTab && !string.IsNullOrWhiteSpace(session.Text))
            {
                return SurfaceKeyAction.OpenQuickAi;
            }
            return isPlain ? SurfaceKeyAction.OpenClipboard : SurfaceKeyAction.Swallow;
        }
        if (key == SurfaceKeyName.Tab && (session.InEmojiScope || session.InClipboardScope))
        {
            if (state.IsControlDown || state.IsAltDown || state.IsActionsOpen)
            {
                return SurfaceKeyAction.Swallow;
            }
            return state.IsShiftDown ? SurfaceKeyAction.StepBack : SurfaceKeyAction.StepForward;
        }
        var opensKindList = key == SurfaceKeyName.P && session.InClipboardScope && state is
        {
            IsControlDown: true, IsAltDown: false, IsShiftDown: false, IsActionsOpen: false,
        };
        return opensKindList ? SurfaceKeyAction.OpenKindFilter : SurfaceKeyAction.None;
    }
}
