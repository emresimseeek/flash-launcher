using Flash.Kit.Actions;
using Flash.Kit.Apps;

namespace Flash.Kit.Display;

/// <summary>The floating HUD that confirms a colour the loupe copied: a swatch and the copied text.</summary>
public sealed class CopiedColorHudModel(IUiTimers timers) : HudLineModel(timers)
{
    /// <summary>The swatch colour.</summary>
    public RgbColor Color { get; private set; }

    /// <summary>Shows the HUD for a colour whose formatted text is on the clipboard.</summary>
    public void Show(RgbColor color, string copiedText)
    {
        Color = color;
        // A second pick restarts the delay so its own text gets the full time on screen.
        ShowLine($"{ActionExecutor.CopiedText} {copiedText}");
    }
}
