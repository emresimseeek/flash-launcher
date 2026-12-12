namespace Flash.Kit.Launcher;

/// <summary>What Esc does in the launcher (<c>launcher.escape_behavior</c>).</summary>
public enum EscapeBehavior
{
    /// <summary>Steps back: a page closes, typed text clears, a scope returns to Root Search, then the panel hides.</summary>
    Back,
    /// <summary>Hides the panel from any scope, unless the actions panel or an overlay is open.</summary>
    Close,
}

/// <summary>The first thing one Esc does.</summary>
public enum EscapeStep
{
    /// <summary>Hide the panel.</summary>
    Hide,
    /// <summary>Close the open overlay (the actions panel, a pushed page, a store detail).</summary>
    CloseOverlay,
    /// <summary>Clear the typed text.</summary>
    ClearText,
    /// <summary>Leave the scope for Root Search.</summary>
    LeaveScope,
}

/// <summary>The rule for one Esc, shared by both behaviours, so the window only performs the step.</summary>
public static class EscapeRules
{
    /// <summary>The behaviour a setting value names; anything unknown is the core's default, back.</summary>
    public static EscapeBehavior Parse(string? value) => value == "close" ? EscapeBehavior.Close : EscapeBehavior.Back;

    /// <summary>The setting value.</summary>
    public static string Value(EscapeBehavior behavior) => behavior == EscapeBehavior.Close ? "close" : "back";

    /// <summary>The step for one Esc. <paramref name="actionsOpen"/> is the actions panel or a modal overlay, which
    /// always goes first; <paramref name="pageOpen"/> is a pushed page or detail view, which Close skips.</summary>
    public static EscapeStep Decide(EscapeBehavior behavior, bool actionsOpen, bool pageOpen, bool inScope, bool hasText)
    {
        if (actionsOpen)
        {
            return EscapeStep.CloseOverlay;
        }
        if (behavior == EscapeBehavior.Close)
        {
            return EscapeStep.Hide;
        }
        if (pageOpen)
        {
            return EscapeStep.CloseOverlay;
        }
        if (inScope)
        {
            return hasText ? EscapeStep.ClearText : EscapeStep.LeaveScope;
        }
        return EscapeStep.Hide;
    }
}
