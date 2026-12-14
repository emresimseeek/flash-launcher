using Flash.Design;
using Flash.Kit.Launcher;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Foundation;
using Windows.System;

namespace Flash.App;

/// <summary>Ctrl+1 to Ctrl+9: the first nine rows' keycaps and the keys that open them.</summary>
public sealed partial class LauncherWindow
{
    // The keycap is the template's last part, so the indexes the fill code finds the other parts by stay as they were.
    private const int KeycapPart = 12;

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
        if (Results.ContainerFromIndex(ListIndexOf(row)) is not FrameworkElement container || Results.ActualHeight <= 0)
        {
            return false;
        }
        var top = container.TransformToVisual(Results).TransformPoint(new Point(0, 0)).Y;
        var keyTop = top + ((container.ActualHeight - FlashTokens.Launcher.KeycapHeight) / 2);
        return keyTop >= 0 && keyTop + FlashTokens.Launcher.KeycapHeight <= Results.ActualHeight;
    }

    // The digit column is kept on every row of a list that has digits, so the kind labels line up whether a row has
    // a keycap or not; past the ninth row the column stays empty.
    private void ShowDigit(Grid row, int blockRow)
    {
        if (row.Children[KeycapPart] is not Border keycap)
        {
            return;
        }
        var shows = _session is { } session && RowDigits.ShowsDigits(session);
        if (!shows)
        {
            keycap.Visibility = Visibility.Collapsed;
            return;
        }
        keycap.Visibility = Visibility.Visible;
        keycap.Width = FlashTokens.Launcher.RowKeycapWidth;
        keycap.Margin = new Thickness(LauncherLayout.RowNumberGap, 0, 0, 0);
        keycap.BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth);
        var cap = RowDigits.CapOf(blockRow, shows);
        keycap.Opacity = cap is null ? 0 : 1;
        if (keycap.Child is TextBlock text)
        {
            text.Text = cap ?? "";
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
