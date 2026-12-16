using Flash.Design;
using Flash.Kit.Launcher;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using Windows.System;

namespace Flash.App;

/// <summary>Ctrl+1 to Ctrl+9: calm right rail at rest, crisp 1–9 quick-launch keycaps revealed while holding Ctrl.</summary>
public sealed partial class LauncherWindow
{
    // The keycap is the template's last part, so the indexes the fill code finds the other parts by stay as they were.
    private const int KeycapPart = 12;

    private readonly Dictionary<Grid, int> _digitRows = new();
    private bool _ctrlHeld;

    // Reveals compact 1–9 badges on visible rows while Ctrl is held alone (never on AltGr or while actions are open).
    private void OnCtrlKeyState(KeyRoutedEventArgs e, bool down)
    {
        if (e.Key is not (VirtualKey.Control or VirtualKey.LeftControl or VirtualKey.RightControl))
        {
            return;
        }
        if (!down)
        {
            SetCtrlHeld(false);
            return;
        }
        var allowed = !Down(VirtualKey.Menu)
            && !Down(VirtualKey.RightMenu)
            && !Down(VirtualKey.Shift)
            && ActionsOpen?.Invoke() != true
            && !_multilineUp
            && ListArea.Visibility == Visibility.Visible;
        if (allowed)
        {
            SetCtrlHeld(true);
        }
    }

    private void OnQueryKeyUp(object sender, KeyRoutedEventArgs e) => OnCtrlKeyState(e, down: false);

    private void SetCtrlHeld(bool held)
    {
        if (held == _ctrlHeld)
        {
            return;
        }
        _ctrlHeld = held;
        foreach (var (row, blockRow) in _digitRows)
        {
            if (row.Children.Count == RowParts)
            {
                ShowDigit(row, blockRow);
            }
        }
    }

    // Mirrors the Mac's openRow: a row opens only when the digit is one of the latest block's first nine rows, the
    // list is the one on screen, and the row's keycap lies wholly inside the list's visible area. The key is taken
    // even when nothing opens, as the Mac's key equivalent is, so Ctrl+digit never falls through to a row shortcut.
    private bool RowDigitKey(KeyRoutedEventArgs e, bool control, bool alt, bool shift, bool multiline)
    {
        if (_session is not { } session)
        {
            return false;
        }
        var press = new DigitKeyPress((int)e.Key, e.KeyStatus.ScanCode, e.KeyStatus.IsExtendedKey, control, shift, alt,
            Down(VirtualKey.RightMenu), session.Composing, multiline);
        if (RowDigits.DigitOf(press) is not { } digit)
        {
            return false;
        }
        e.Handled = true;
        SetCtrlHeld(false);
        var row = RowDigits.RowFor(digit, RowDigits.StateOf(session));
        if (row < 0 || _pluginPage is { IsOpen: true } || ListArea.Visibility != Visibility.Visible || !KeycapInView(row))
        {
            _timing.Line("key name=row-digit to=none");
            return true;
        }
        _timing.Line($"key name=row-digit row={row}");
        session.ActivateRow(row);
        return true;
    }

    // Realized containers outside the viewport exist (the list keeps a buffer), so being realized is not enough.
    private bool KeycapInView(int row)
    {
        if (_isCalcHeroShown && _suppressedCalcRow >= 0 && row == _suppressedCalcRow)
        {
            return true;
        }
        if (Results.ContainerFromIndex(ListIndexOf(row)) is not FrameworkElement container || Results.ActualHeight <= 0)
        {
            return false;
        }
        var top = container.TransformToVisual(Results).TransformPoint(new Point(0, 0)).Y;
        var keyTop = top + ((container.ActualHeight - FlashTokens.Launcher.KeycapHeight) / 2);
        return keyTop >= 0 && keyTop + FlashTokens.Launcher.KeycapHeight <= Results.ActualHeight;
    }

    // Calm right rail at rest: keycaps stay collapsed until Ctrl is held, when crisp 1–9 badges appear on the first nine rows.
    private void ShowDigit(Grid row, int blockRow)
    {
        if (row.Children[KeycapPart] is not Border keycap)
        {
            return;
        }
        var shows = _ctrlHeld && _session is { } session && RowDigits.ShowsDigits(session);
        if (!shows)
        {
            keycap.Visibility = Visibility.Collapsed;
            return;
        }
        var cap = RowDigits.ShortCapOf(blockRow, shows);
        if (cap is null)
        {
            keycap.Visibility = Visibility.Collapsed;
            return;
        }
        keycap.Visibility = Visibility.Visible;
        keycap.Width = FlashTokens.Launcher.KeycapMinWidth;
        keycap.Margin = new Thickness(LauncherLayout.RowNumberGap, 0, 0, 0);
        keycap.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        if (keycap.Child is TextBlock text)
        {
            text.Text = cap;
        }
    }

    // A header or the hint has no digit and no column for one.
    private static void HideDigit(Grid row)
    {
        if (row.Children[KeycapPart] is Border keycap)
        {
            keycap.Visibility = Visibility.Collapsed;
        }
    }
}
