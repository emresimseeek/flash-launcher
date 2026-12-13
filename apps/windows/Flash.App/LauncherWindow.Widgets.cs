using Flash.App.Launcher;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

public sealed partial class LauncherWindow
{
    private readonly WidgetStripControl _widgetStrip = new();
    private WidgetsSnapshot? _widgetsSnapshot;
    private Action<WidgetCard>? _onWidgetActivated;
    private bool _widgetsShown;

    private void InitWidgets()
    {
        WidgetStripSlot.Child = _widgetStrip.Root;
        _widgetStrip.CardActivated += card => _onWidgetActivated?.Invoke(card);
    }

    /// <summary>Connects the Root Search widget click/shortcut activation callback.</summary>
    internal void AttachWidgets(Action<WidgetCard> onActivated) => _onWidgetActivated = onActivated;

    /// <summary>Pushes the latest core-owned <see cref="WidgetsSnapshot"/> to the launcher panel.</summary>
    internal void UpdateWidgets(WidgetsSnapshot snapshot)
    {
        _widgetsSnapshot = snapshot;
        Render();
    }

    /// <summary>True when opt-in widgets are enabled, non-empty, and currently eligible for empty Root Search.</summary>
    private bool WidgetsShownNow() =>
        _widgetsSnapshot is { Enabled: true, Cards.Count: > 0 }
        && _session is { InScope: false }
        && _session.Text.Trim().Length == 0
        && _session.View is Flash.Kit.Launcher.SessionView.Home or Flash.Kit.Launcher.SessionView.SearchOnly;

    private bool UpdateWidgetStrip(bool isEmptyRoot)
    {
        _widgetsShown = _widgetStrip.Render(_widgetsSnapshot, isEmptyRoot);
        WidgetStripSlot.Visibility = _widgetsShown ? Visibility.Visible : Visibility.Collapsed;
        return _widgetsShown;
    }

    private void HideWidgetStrip()
    {
        if (!_widgetsShown && WidgetStripSlot.Visibility == Visibility.Collapsed)
        {
            return;
        }
        _widgetsShown = false;
        _ = _widgetStrip.Render(null, showOnEmptyRoot: false);
        WidgetStripSlot.Visibility = Visibility.Collapsed;
    }

    /// <summary>
    /// Handles <c>Ctrl+Alt+1..9</c> and <c>Alt+1..9</c> quick-access widget shortcuts while on empty Root Search
    /// with opt-in widgets enabled.
    /// </summary>
    private bool WidgetKey(KeyRoutedEventArgs e, bool control)
    {
        if (!WidgetsShownNow() || _widgetsSnapshot is null)
        {
            return false;
        }
        var alt = Down(VirtualKey.Menu);
        if (!alt || Down(VirtualKey.Shift))
        {
            return false;
        }
        // Both Ctrl+Alt+1..9 and Alt+1..9 activate the corresponding 1-based widget slot.
        _ = control;
        var slot = e.Key switch
        {
            VirtualKey.Number1 or VirtualKey.NumberPad1 => 1,
            VirtualKey.Number2 or VirtualKey.NumberPad2 => 2,
            VirtualKey.Number3 or VirtualKey.NumberPad3 => 3,
            VirtualKey.Number4 or VirtualKey.NumberPad4 => 4,
            VirtualKey.Number5 or VirtualKey.NumberPad5 => 5,
            VirtualKey.Number6 or VirtualKey.NumberPad6 => 6,
            VirtualKey.Number7 or VirtualKey.NumberPad7 => 7,
            VirtualKey.Number8 or VirtualKey.NumberPad8 => 8,
            VirtualKey.Number9 or VirtualKey.NumberPad9 => 9,
            _ => 0,
        };
        if (slot == 0)
        {
            return false;
        }
        var card = _widgetsSnapshot.Cards.FirstOrDefault(c => c.Slot == slot);
        if (card is null)
        {
            return false;
        }
        e.Handled = true;
        _onWidgetActivated?.Invoke(card);
        return true;
    }
}
