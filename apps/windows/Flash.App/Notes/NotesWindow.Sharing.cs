using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Notes;

/// <summary>Hide While Screen Sharing and Move Checked Tasks Down, as on the Mac: the first leaves the window out of
/// every capture through its display affinity, the second keeps completed tasks in All, below the open ones.</summary>
internal sealed partial class NotesWindow
{
    private readonly Button _shareButton;

    /// <summary>Sets the window's display affinity: excluded from capture while <paramref name="hide"/>, else none.
    /// False when Windows refused (an older build treats the exclusion as a black box instead).</summary>
    public bool ApplySharing(bool hide)
    {
        var hwnd = new HWND(WinRT.Interop.WindowNative.GetWindowHandle(this));
        return PInvoke.SetWindowDisplayAffinity(hwnd, hide ? WINDOW_DISPLAY_AFFINITY.WDA_EXCLUDEFROMCAPTURE : WINDOW_DISPLAY_AFFINITY.WDA_NONE);
    }

    private void RenderShareButton()
    {
        var hide = _model.HideWhenSharing;
        _shareButton.Content = NotesLook.Face(hide ? Symbol.ProtectedDocument : Symbol.View, null, hide ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(_shareButton, isActive: false, hide ? "FlashFillSelectedBrush" : "FlashBgElevatedBrush");
        ToolTipService.SetToolTip(_shareButton, hide ? "Hidden While Screen Sharing: On" : "Hidden While Screen Sharing: Off");
        AutomationProperties.SetName(_shareButton, hide ? "Show While Screen Sharing" : "Hide While Screen Sharing");
    }

    private Button MoveCheckedDownPill()
    {
        var on = _model.MoveCheckedTasksDown;
        var pill = NotesLook.Pill("flash.tasks.move-checked-down", on ? "Completed tasks stay in All, at the bottom" : "Move Checked Tasks Down",
            () => _model.SetMoveCheckedTasksDown(!_model.MoveCheckedTasksDown));
        pill.Content = NotesLook.Face(Symbol.Sort, null, on ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
        NotesLook.Paint(pill, isActive: on, "FlashBgWindowBrush");
        AutomationProperties.SetName(pill, "Move Checked Tasks Down");
        AutomationProperties.SetItemStatus(pill, on ? "On" : "Off");
        return pill;
    }
}
