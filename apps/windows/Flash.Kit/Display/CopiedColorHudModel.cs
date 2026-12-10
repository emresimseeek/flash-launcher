using Flash.Design;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Display;

/// <summary>The floating HUD that confirms a colour the loupe copied: a swatch and the copied text.</summary>
public sealed class CopiedColorHudModel(IUiTimers timers)
{
    /// <summary>How long the HUD stays; the same as a plugin's HUD toast.</summary>
    public static readonly TimeSpan DismissDelay = PluginToastModel.HudDismissDelay;

    private IDisposable? _dismiss;

    /// <summary>Whether the HUD is on screen.</summary>
    public bool IsShown { get; private set; }

    /// <summary>The swatch colour.</summary>
    public RgbColor Color { get; private set; }

    /// <summary>The HUD's line.</summary>
    public string Line { get; private set; } = "";

    /// <summary>Raised when the HUD shows, changes or hides.</summary>
    public event Action? Changed;

    /// <summary>Shows the HUD for a colour whose formatted text is on the clipboard.</summary>
    public void Show(RgbColor color, string copiedText)
    {
        Color = color;
        Line = $"{ActionExecutor.CopiedText} {copiedText}";
        IsShown = true;
        // A second pick restarts the delay so its own text gets the full time on screen.
        _dismiss?.Dispose();
        _dismiss = timers.Once(DismissDelay, Dismiss);
        Changed?.Invoke();
    }

    /// <summary>Hides the HUD now.</summary>
    public void Dismiss()
    {
        _dismiss?.Dispose();
        _dismiss = null;
        if (!IsShown)
        {
            return;
        }
        IsShown = false;
        Changed?.Invoke();
    }

    /// <summary>The HUD's frame in physical pixels on a monitor's work area.</summary>
    public static PixelRect Bounds(PixelRect workArea, double scale)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1.0;
        var width = (int)Math.Round(FlashTokens.RichUi.HudMaxWidth * s);
        // The swatch is a badge-high square and the HUD pads it like a plugin HUD toast.
        var height = (int)Math.Round(((2 * FlashTokens.RichUi.HudPaddingV) + FlashTokens.RichUi.BadgeHeight) * s);
        var margin = (int)Math.Round(FlashTokens.Space.L * s);
        return new PixelRect(workArea.X + ((workArea.Width - width) / 2), workArea.Y + margin, width, height);
    }
}
