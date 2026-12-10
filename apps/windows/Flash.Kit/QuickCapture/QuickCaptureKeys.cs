using Flash.Kit.HotKey;

namespace Flash.Kit.QuickCapture;

/// <summary>What a key asks the editor to do.</summary>
public enum QuickCaptureIntentKind
{
    /// <summary>Run an action button (copy, save, pin, OCR, close).</summary>
    Action,
    /// <summary>Pick a tool.</summary>
    Tool,
    /// <summary>Select the whole screen.</summary>
    SelectAll,
    /// <summary>Undo.</summary>
    Undo,
    /// <summary>Redo.</summary>
    Redo,
    /// <summary>Step to the next ink.</summary>
    CycleInk,
    /// <summary>Change the thickness by <see cref="QuickCaptureIntent.Amount"/>.</summary>
    Thickness,
    /// <summary>Move the selection by <see cref="QuickCaptureIntent.Dx"/>, <see cref="QuickCaptureIntent.Dy"/>.</summary>
    Nudge,
}

/// <summary>One key's meaning; only the fields its kind names are set.</summary>
public readonly record struct QuickCaptureIntent(QuickCaptureIntentKind Kind)
{
    /// <summary>The action of an <see cref="QuickCaptureIntentKind.Action"/>.</summary>
    public QuickCaptureAction Action { get; init; }

    /// <summary>The tool of a <see cref="QuickCaptureIntentKind.Tool"/>.</summary>
    public QuickCaptureTool Tool { get; init; }

    /// <summary>The thickness change of a <see cref="QuickCaptureIntentKind.Thickness"/>.</summary>
    public double Amount { get; init; }

    /// <summary>The horizontal move of a <see cref="QuickCaptureIntentKind.Nudge"/>.</summary>
    public double Dx { get; init; }

    /// <summary>The vertical move of a <see cref="QuickCaptureIntentKind.Nudge"/>, positive down.</summary>
    public double Dy { get; init; }
}

/// <summary>The modifier keys held with a key.</summary>
public readonly record struct QuickCaptureModifiers(bool IsCtrl, bool IsShift, bool IsAlt);

/// <summary>
/// The editor's shortcuts, the Mac's with Ctrl for Command. Keys that name a place on the keyboard (Esc,
/// Enter, the arrows, Ctrl with a letter) are read from the key itself; the plain tool keys are read from
/// the character typed, so "[" and "]" work on layouts where they need AltGr, which Windows reports as
/// Ctrl+Alt.
/// </summary>
public static class QuickCaptureKeys
{
    /// <summary>The meaning of a key press by its virtual-key code, or null when it is a typed character or nothing.</summary>
    public static QuickCaptureIntent? ForKey(uint virtualKey, QuickCaptureModifiers modifiers)
    {
        switch (virtualKey)
        {
            case KeyCodes.Vk.Escape:
                return Act(QuickCaptureAction.Close);
            case KeyCodes.Vk.Return:
                return Act(QuickCaptureAction.Copy);
            case KeyCodes.Vk.Left or KeyCodes.Vk.Right or KeyCodes.Vk.Up or KeyCodes.Vk.Down when !modifiers.IsCtrl && !modifiers.IsAlt:
                return Nudge(virtualKey, modifiers.IsShift ? QuickCaptureLimits.NudgeLarge : QuickCaptureLimits.NudgeSmall);
            default:
                break;
        }
        // Ctrl+Alt is AltGr, which types a character rather than a shortcut.
        if (!modifiers.IsCtrl || modifiers.IsAlt)
        {
            return null;
        }
        // A letter key's virtual-key code is its uppercase letter.
        return (char)virtualKey switch
        {
            'C' => Act(QuickCaptureAction.Copy),
            'S' => Act(QuickCaptureAction.Save),
            'P' => Act(QuickCaptureAction.Pin),
            'O' => Act(QuickCaptureAction.Ocr),
            'A' => new QuickCaptureIntent(QuickCaptureIntentKind.SelectAll),
            'Z' => new QuickCaptureIntent(modifiers.IsShift ? QuickCaptureIntentKind.Redo : QuickCaptureIntentKind.Undo),
            _ => null,
        };
    }

    /// <summary>The meaning of a typed character (no Ctrl shortcut), or null.</summary>
    public static QuickCaptureIntent? ForCharacter(char character) => char.ToLowerInvariant(character) switch
    {
        '1' or 'p' => Pick(QuickCaptureTool.Pen),
        '2' or 'l' => Pick(QuickCaptureTool.Line),
        '3' => Pick(QuickCaptureTool.Arrow),
        '4' or 'r' => Pick(QuickCaptureTool.Rectangle),
        '5' or 'h' => Pick(QuickCaptureTool.Marker),
        '6' or 't' => Pick(QuickCaptureTool.Text),
        '7' or 'b' => Pick(QuickCaptureTool.Blur),
        'v' => Pick(QuickCaptureTool.Select),
        'a' => new QuickCaptureIntent(QuickCaptureIntentKind.SelectAll),
        'c' => new QuickCaptureIntent(QuickCaptureIntentKind.CycleInk),
        '[' => new QuickCaptureIntent(QuickCaptureIntentKind.Thickness) { Amount = -QuickCaptureLimits.ThicknessStep },
        ']' => new QuickCaptureIntent(QuickCaptureIntentKind.Thickness) { Amount = QuickCaptureLimits.ThicknessStep },
        _ => null,
    };

    private static QuickCaptureIntent Act(QuickCaptureAction action) => new(QuickCaptureIntentKind.Action) { Action = action };

    private static QuickCaptureIntent Pick(QuickCaptureTool tool) => new(QuickCaptureIntentKind.Tool) { Tool = tool };

    private static QuickCaptureIntent Nudge(uint virtualKey, double step) => virtualKey switch
    {
        KeyCodes.Vk.Left => new(QuickCaptureIntentKind.Nudge) { Dx = -step },
        KeyCodes.Vk.Right => new(QuickCaptureIntentKind.Nudge) { Dx = step },
        KeyCodes.Vk.Up => new(QuickCaptureIntentKind.Nudge) { Dy = -step },
        _ => new(QuickCaptureIntentKind.Nudge) { Dy = step },
    };
}
