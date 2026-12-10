using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Calendar;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Shapes;
using Windows.System;
using static Flash.App.Calendar.CalendarLook;

namespace Flash.App.Calendar;

/// <summary>The sidebar: the mini-month with the shown week as a band, the calendars per account with
/// their check boxes, and refresh and settings at the foot.</summary>
internal sealed partial class CalendarWindow
{
    private readonly StackPanel _sidebar = new()
    {
        Padding = new Thickness(FlashTokens.Space.M),
        Spacing = FlashTokens.Space.M,
    };

    // The month and the calendar list are rebuilt apart: a check box toggles the filter the month's dots
    // follow, and must not be rebuilt under the keyboard itself.
    private readonly StackPanel _monthSection = new();
    private readonly StackPanel _calendarSection = new() { Spacing = FlashTokens.Space.M };
    private object? _monthKey;
    private string? _calendarKey;

    private ScrollViewer BuildSidebarHost()
    {
        AutomationProperties.SetAutomationId(_sidebar, "flash.calendar.sidebar");
        _sidebar.Children.Add(_monthSection);
        _sidebar.Children.Add(Divider(isVertical: false));
        _sidebar.Children.Add(Text("CALENDARS", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        _sidebar.Children.Add(_calendarSection);
        _sidebar.Children.Add(SettingsUi.Buttons(
            IconButton(Symbol.Refresh, "Refresh Calendars", _state.RequestRefresh),
            IconButton(Symbol.Setting, "Calendar Settings…", _state.OpenSettings)));
        return new ScrollViewer
        {
            Content = _sidebar,
            Background = BrushOf("FlashBgSidebarBrush"),
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
        };
    }

    private void RenderSidebar()
    {
        var monthKey = (_state.DisplayedMonth, _state.Anchor, _state.ViewMode, _state.Today, _state.FilterVersion, _state.Culture.Name);
        if (!monthKey.Equals(_monthKey))
        {
            _monthKey = monthKey;
            var focused = FocusedTag();
            _monthSection.Children.Clear();
            _monthSection.Children.Add(MiniMonth(focused));
        }
        // By what is drawn, not by list: every sync reads new lists with the same calendars.
        var calendarKey = string.Join('\n', _state.Accounts.Select(a => $"{a.AccountId}\t{a.Address}")
            .Concat(_state.Calendars.Select(c => $"{c.AccountId}\t{c.CalendarId}\t{c.Name}\t{c.ColorHex}")));
        if (calendarKey != _calendarKey)
        {
            _calendarKey = calendarKey;
            RenderCalendarList(FocusedTag());
        }
    }

    private void RenderCalendarList((string Tag, FocusState State)? focused)
    {
        _calendarSection.Children.Clear();
        if (_state.Accounts.Count == 0)
        {
            _calendarSection.Children.Add(Text("No accounts connected.", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
            _calendarSection.Children.Add(SettingsUi.Link("Calendar Settings…", _state.OpenSettings));
        }
        foreach (var account in _state.Accounts)
        {
            _calendarSection.Children.Add(Text(account.Address, FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush"));
            foreach (var calendar in _state.Calendars.Where(c => c.AccountId == account.AccountId))
            {
                var toggle = CalendarToggle(calendar.CalendarId, calendar.Name, calendar.ColorHex);
                Refocus(toggle, $"calendar:{calendar.CalendarId}", focused);
                _calendarSection.Children.Add(toggle);
            }
        }
    }

    private CheckBox CalendarToggle(ulong calendarId, string name, string colorHex)
    {
        var label = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.S };
        label.Children.Add(new Ellipse
        {
            Width = FlashTokens.Calendar.DotSize,
            Height = FlashTokens.Calendar.DotSize,
            Fill = EventBrush(colorHex),
            VerticalAlignment = VerticalAlignment.Center,
        });
        label.Children.Add(Text(name, FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush"));
        var box = new CheckBox { Content = label, IsChecked = _state.IsCalendarShown(calendarId), MinWidth = 0 };
        AutomationProperties.SetName(box, name);
        box.Click += (_, _) => _state.ToggleCalendar(calendarId);
        return box;
    }

    private StackPanel MiniMonth((string Tag, FocusState State)? focused)
    {
        var month = new StackPanel { Spacing = FlashTokens.Space.Xs };
        AutomationProperties.SetAutomationId(month, "flash.calendar.mini-month");
        var head = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        head.ColumnDefinitions.Add(StarColumn());
        head.ColumnDefinitions.Add(AutoColumn());
        head.ColumnDefinitions.Add(AutoColumn());
        var title = Strong(_state.MonthTitle, FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
        title.VerticalAlignment = VerticalAlignment.Center;
        head.At(title, 0, 0);
        head.At(IconButton(Symbol.Back, "Previous Month", () => _state.ShiftMonth(-1)), 0, 1);
        head.At(IconButton(Symbol.Forward, "Next Month", () => _state.ShiftMonth(1)), 0, 2);
        month.Children.Add(head);

        var initials = WeekRow();
        var names = CalendarMonth.WeekdayInitials(_state.Culture);
        for (var i = 0; i < names.Count; i++)
        {
            var initial = Text(names[i], FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
            initial.HorizontalAlignment = HorizontalAlignment.Center;
            initials.At(initial, 0, i);
        }
        month.Children.Add(initials);

        var cells = _state.MonthCells;
        var views = cells.Select(cell => MonthCell(cell, focused)).ToArray();
        for (var i = 0; i < views.Length; i++)
        {
            ReachByKeys(views, i, cells[i].Date);
        }
        // One tab stop for the whole month; the arrows move between its days.
        var days = new StackPanel { Spacing = FlashTokens.Space.Xs, TabFocusNavigation = KeyboardNavigationMode.Once };
        for (var start = 0; start < cells.Count; start += CalendarMonth.DaysPerWeek)
        {
            var row = WeekRow();
            var rowStart = cells[start].Date;
            // The row takes the clicks, so a day is picked anywhere in its column, not only on its digits.
            row.Background = BrushOf(_state.IsActiveWeek(rowStart) ? "FlashFillSelectedBrush" : "FlashBgSidebarBrush");
            row.CornerRadius = new CornerRadius(FlashTokens.Radius.Row);
            row.Tapped += (_, e) =>
            {
                var column = (int)(e.GetPosition(row).X / Math.Max(row.ActualWidth, 1) * CalendarMonth.DaysPerWeek);
                _state.SelectDay(rowStart.AddDays(Math.Clamp(column, 0, CalendarMonth.DaysPerWeek - 1)));
            };
            for (var day = 0; day < CalendarMonth.DaysPerWeek; day++)
            {
                row.At(views[start + day], 0, day);
            }
            days.Children.Add(row);
        }
        month.Children.Add(days);
        return month;
    }

    // Enter or Space picks the day; the arrows move a day or a week inside the month and are always
    // used here, so they never also move the grid.
    private void ReachByKeys(ContentControl[] views, int index, DateOnly date)
    {
        views[index].KeyDown += (_, e) =>
        {
            var step = e.Key switch
            {
                VirtualKey.Left => -1,
                VirtualKey.Right => 1,
                VirtualKey.Up => -CalendarMonth.DaysPerWeek,
                VirtualKey.Down => CalendarMonth.DaysPerWeek,
                VirtualKey.Enter or VirtualKey.Space => 0,
                _ => (int?)null,
            };
            if (step is not { } move)
            {
                return;
            }
            e.Handled = true;
            if (move == 0)
            {
                _state.SelectDay(date);
            }
            else if (index + move >= 0 && index + move < views.Length)
            {
                _ = views[index + move].Focus(FocusState.Keyboard);
            }
        };
    }

    private static Grid WeekRow()
    {
        var row = new Grid();
        for (var i = 0; i < CalendarMonth.DaysPerWeek; i++)
        {
            row.ColumnDefinitions.Add(StarColumn());
        }
        return row;
    }

    private ContentControl MonthCell(CalendarMonthCell cell, (string Tag, FocusState State)? focused)
    {
        var isToday = _state.IsToday(cell.Date);
        var isAnchor = cell.Date == _state.Anchor;
        var number = Text(
            cell.DayNumber.ToString(_state.Culture),
            FlashTokens.Font.Size.Keycap,
            isToday ? "FlashAccentOnFillBrush" : cell.IsInDisplayedMonth ? "FlashTextPrimaryBrush" : "FlashTextTertiaryBrush");
        number.HorizontalAlignment = HorizontalAlignment.Center;
        number.VerticalAlignment = VerticalAlignment.Center;
        var face = new Grid();
        face.Children.Add(number);
        if (_state.HasEvents(cell.Date))
        {
            face.Children.Add(new Ellipse
            {
                Width = FlashTokens.Space.Xs,
                Height = FlashTokens.Space.Xs,
                Fill = BrushOf(isToday ? "FlashAccentOnFillBrush" : "FlashTextTertiaryBrush"),
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Bottom,
            });
        }
        var border = new Border
        {
            Width = FlashTokens.Calendar.MiniMonthCellSize,
            Height = FlashTokens.Calendar.MiniMonthCellSize,
            CornerRadius = new CornerRadius(FlashTokens.RichUi.HudRadius),
            HorizontalAlignment = HorizontalAlignment.Center,
            Background = isToday ? BrushOf("FlashAccentFillBrush") : null,
            BorderBrush = isAnchor && !isToday ? BrushOf("FlashCalendarMiniMonthAnchorRingBrush") : null,
            BorderThickness = new Thickness(isAnchor && !isToday ? FlashTokens.Launcher.DividerWidth : 0),
            Child = face,
        };
        var view = Focusable(border, cell.Date.ToString("D", _state.Culture));
        Refocus(view, $"month:{CalendarTime.Ymd(cell.Date)}", focused);
        return view;
    }
}
