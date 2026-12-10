using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Calendar;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using static Flash.App.Calendar.CalendarLook;

namespace Flash.App.Calendar;

/// <summary>The toolbar: the month and week number, the search, Today and the arrows, Day or Week, New
/// and refresh, in the Mac toolbar's order.</summary>
internal sealed partial class CalendarWindow
{
    private const string DayChoice = "day";
    private const string WeekChoice = "week";
    private const int ToolbarControls = 6;

    private readonly TextBlock _headerTitle = Strong("", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush");
    private readonly Border _weekBadge = new();
    private readonly Border _viewChoice = new();

    // Holds the toolbar so one switch turns every control in it off: a form is open, and New, Today or the
    // view must not act behind it.
    private readonly ContentControl _toolbar = new()
    {
        IsTabStop = false,
        HorizontalContentAlignment = HorizontalAlignment.Stretch,
        VerticalContentAlignment = VerticalAlignment.Stretch,
    };
    private TextBox _search = null!;
    private CalendarViewMode? _shownMode;

    private void BuildToolbar()
    {
        var bar = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Space.L, 0, FlashTokens.Space.L, 0),
            BorderBrush = BrushOf("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(0, 0, 0, FlashTokens.Launcher.DividerWidth),
        };
        // The star column after the title keeps every control at the right edge, as on the Mac toolbar.
        bar.ColumnDefinitions.Add(AutoColumn());
        bar.ColumnDefinitions.Add(StarColumn());
        for (var i = 0; i < ToolbarControls; i++)
        {
            bar.ColumnDefinitions.Add(AutoColumn());
        }
        var title = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Center };
        title.Children.Add(_headerTitle);
        title.Children.Add(_weekBadge);
        AutomationProperties.SetHeadingLevel(_headerTitle, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1);
        bar.At(title, 0, 0);

        _search = SettingsUi.Field("", "Search events", "flash.calendar.search");
        _search.Width = FlashTokens.Calendar.SidebarWidth;
        _search.MinWidth = 0;
        _search.VerticalAlignment = VerticalAlignment.Center;
        _search.TextChanged += (_, _) => _state.SetSearchText(_search.Text);
        _search.GotFocus += (_, _) => _state.SetSearchFocused(true);
        _search.LostFocus += (_, _) => _state.SetSearchFocused(false);
        bar.At(_search, 0, 2);
        var caps = SettingsUi.Keycaps(new[] { "Ctrl", "K" });
        caps.VerticalAlignment = VerticalAlignment.Center;
        bar.At(caps, 0, 3);

        var move = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        move.Children.Add(SettingsUi.Button("Today", _state.GoToToday, automationId: "flash.calendar.today"));
        move.Children.Add(IconButton(Symbol.Back, "Previous", _state.Previous));
        move.Children.Add(IconButton(Symbol.Forward, "Next", _state.Next));
        bar.At(move, 0, 4);

        _viewChoice.VerticalAlignment = VerticalAlignment.Center;
        bar.At(_viewChoice, 0, 5);
        var create = SettingsUi.Button("+ New", () => _state.OpenCreate(), primary: true, automationId: "flash.calendar.new");
        create.VerticalAlignment = VerticalAlignment.Center;
        ToolTipService.SetToolTip(create, "New Event (N)");
        AutomationProperties.SetName(create, "New Event");
        bar.At(create, 0, 6);
        var refresh = IconButton(Symbol.Refresh, "Refresh Calendars", _state.RequestRefresh);
        refresh.VerticalAlignment = VerticalAlignment.Center;
        bar.At(refresh, 0, 7);
        _toolbar.Content = bar;
        _root.At(_toolbar, 1, 0);
    }

    private void RenderToolbar()
    {
        _toolbar.IsEnabled = !_state.Form.IsOpen;
        _headerTitle.Text = _state.HeaderTitle;
        if (_state.WeekBadge is { } week)
        {
            _weekBadge.Child = Badge(week, "FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush");
            _weekBadge.Visibility = Visibility.Visible;
        }
        else
        {
            _weekBadge.Visibility = Visibility.Collapsed;
        }
        if (_shownMode != _state.ViewMode)
        {
            // The choice is rebuilt only when the mode changed, so a click is never undone under the pointer.
            _shownMode = _state.ViewMode;
            _viewChoice.Child = SettingsUi.Choices(
                "flash.calendar.view",
                new[] { (DayChoice, "Day"), (WeekChoice, "Week") },
                _state.ViewMode == CalendarViewMode.Day ? DayChoice : WeekChoice,
                picked => _state.SetViewMode(picked == DayChoice ? CalendarViewMode.Day : CalendarViewMode.Week),
                "flash.calendar.view");
        }
        if (_search.Text != _state.SearchText)
        {
            _search.Text = _state.SearchText;
        }
    }

    // The state owns where the keyboard is: Ctrl+K and / put it in the search, Esc takes it back out.
    private void SyncSearchFocus()
    {
        var hasFocus = _search.FocusState != FocusState.Unfocused;
        if (_state.IsSearchFocused && !hasFocus)
        {
            _ = _search.Focus(FocusState.Keyboard);
        }
        else if (!_state.IsSearchFocused && hasFocus)
        {
            FocusGrid();
        }
    }
}
