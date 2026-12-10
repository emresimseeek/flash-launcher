using Flash.Kit.Apps;
using Flash.Kit.Display;

namespace Flash.Kit.QuickCapture;

/// <summary>
/// The floating status pill a capture leaves behind ("Screenshot copied (W×H)"), the Mac's HUD toast. The
/// launcher is hidden by then, so its status line would show the words only at the next open, as a stale line.
/// </summary>
public sealed class QuickCaptureStatusModel(IUiTimers timers) : HudLineModel(timers)
{
    /// <summary>Whether the words report a success, a step in progress or a failure.</summary>
    public QuickCaptureStatusKind Kind { get; private set; }

    /// <summary>Shows <paramref name="line"/>; a newer line replaces the last and gets the full time on screen.</summary>
    public void Show(string line, QuickCaptureStatusKind kind)
    {
        Kind = kind;
        ShowLine(line);
    }
}
