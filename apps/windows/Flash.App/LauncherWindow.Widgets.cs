using Flash.App.Launcher;
using Flash.App.Launcher.Widgets;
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
    private bool _widgetsLive;
    private bool _panelOnScreen;

    /// <summary>Raised when the widgets come on screen (true) or leave it (false); live feeds follow it.</summary>
    internal event Action<bool>? WidgetsLiveChanged;

    /// <summary>Live data, artwork and inline-control routing of the launcher's widget cards.</summary>
    internal WidgetRenderContext WidgetContext => _widgetStrip.Context;

    /// <summary>The snapshot shown now, or null before the first one.</summary>
    internal WidgetsSnapshot? WidgetsSnapshot => _widgetsSnapshot;

    private void InitWidgets()
    {
        WidgetStripSlot.Child = _widgetStrip.Root;
        _widgetStrip.CardActivated += card => _onWidgetActivated?.Invoke(card);
        Query.PreviewKeyUp += (_, e) =>
        {
            if (e.Key == VirtualKey.Menu)
            {
                _widgetStrip.SetAltHeld(false);
            }
        };
    }

    /// <summary>Connects the Root Search widget click/shortcut activation callback.</summary>
    internal void AttachWidgets(Action<WidgetCard> onActivated) => _onWidgetActivated = onActivated;

    /// <summary>Pushes the latest core-owned <see cref="WidgetsSnapshot"/> to the launcher panel.</summary>
    internal void UpdateWidgets(WidgetsSnapshot snapshot)
    {
        _widgetsSnapshot = snapshot;
        Render();
    }

    /// <summary>Refreshes the live parts of the visible cards in place.</summary>
    internal void TickWidgets() => _widgetStrip.Tick();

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
        SetWidgetsLive(_widgetsShown);
        return _widgetsShown;
    }

    private void HideWidgetStrip()
    {
        SetWidgetsLive(false);
        if (!_widgetsShown && WidgetStripSlot.Visibility == Visibility.Collapsed)
        {
            return;
        }
        _widgetsShown = false;
        _ = _widgetStrip.Render(null, showOnEmptyRoot: false);
        WidgetStripSlot.Visibility = Visibility.Collapsed;
    }

    // The panel hides by cloaking and keeps rendering while hidden (a reset lays out the next home), so
    // the widgets count as live only between a show and the next hide.
    private void WidgetsOnScreen(bool onScreen)
    {
        _panelOnScreen = onScreen;
        if (!onScreen)
        {
            SetWidgetsLive(false);
        }
    }

    private void SetWidgetsLive(bool live)
    {
        live &= _panelOnScreen;
        if (!live)
        {
            _widgetStrip.SetAltHeld(false);
        }
        if (live == _widgetsLive)
        {
            return;
        }
        _widgetsLive = live;
        WidgetsLiveChanged?.Invoke(live);
    }

    /// <summary>
    /// Handles <c>Alt+1..9</c> and <c>Ctrl+Alt+1..9</c> on the empty Root Search with widgets on, and shows the
    /// slot keycaps while Alt is held.
    /// </summary>
    private bool WidgetKey(KeyRoutedEventArgs e, bool control)
    {
        if (!WidgetsShownNow() || _widgetsSnapshot is null)
        {
            return false;
        }
        _ = control;
        if (e.Key == VirtualKey.Menu)
        {
            _widgetStrip.SetAltHeld(true);
            return false;
        }
        var alt = Down(VirtualKey.Menu);
        if (!alt || Down(VirtualKey.Shift))
        {
            return false;
        }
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
        _widgetStrip.SetAltHeld(false);
        _onWidgetActivated?.Invoke(card);
        return true;
    }
}
