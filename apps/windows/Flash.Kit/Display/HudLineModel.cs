using Flash.Design;
using Flash.Kit.Apps;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Display;

/// <summary>
/// A one-line floating HUD that hides itself after the HUD delay; a newer line replaces the last and gets the
/// full time on screen. The colour loupe's confirmation and Quick Capture's status pill are both one.
/// </summary>
public class HudLineModel(IUiTimers timers)
{
    /// <summary>How long the HUD stays; the same as a plugin's HUD toast.</summary>
    public static readonly TimeSpan DismissDelay = PluginToastModel.HudDismissDelay;

    private IDisposable? _dismiss;

    /// <summary>Whether the HUD is on screen.</summary>
    public bool IsShown { get; private set; }

    /// <summary>The HUD's line.</summary>
    public string Line { get; private set; } = "";

    /// <summary>Raised when the HUD shows, changes or hides.</summary>
    public event Action? Changed;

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

    /// <summary>
    /// The HUD's frame in physical pixels: centred near the top of a monitor's work area, one badge-high line
    /// tall and <paramref name="contentWidth"/> view pixels wide (the HUD token's width when it is unknown), but
    /// never wider than the work area inside its margins.
    /// </summary>
    public static PixelRect Bounds(PixelRect workArea, double scale, double contentWidth = FlashTokens.RichUi.HudMaxWidth)
    {
        var s = double.IsFinite(scale) && scale > 0 ? scale : 1;
        var margin = (int)Math.Round(FlashTokens.Space.L * s);
        var fits = Math.Max(1, workArea.Width - (2 * margin));
        var wanted = double.IsFinite(contentWidth) && contentWidth > 0 ? contentWidth : FlashTokens.RichUi.HudMaxWidth;
        var width = Math.Min((int)Math.Ceiling(wanted * s), fits);
        var height = (int)Math.Round(((2 * FlashTokens.RichUi.HudPaddingV) + FlashTokens.RichUi.BadgeHeight) * s);
        return new PixelRect(workArea.X + ((workArea.Width - width) / 2), workArea.Y + margin, width, height);
    }

    /// <summary>Shows <paramref name="line"/> and starts the delay again.</summary>
    protected void ShowLine(string line)
    {
        Line = line;
        IsShown = true;
        _dismiss?.Dispose();
        _dismiss = timers.Once(DismissDelay, Dismiss);
        Changed?.Invoke();
    }
}
